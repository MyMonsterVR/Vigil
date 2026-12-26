use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crate::counters::{Counter, Query};
use crate::disks::DiskReader;
use crate::firmware;
use crate::gpu::{GpuReader, GpuSample};
use crate::helper::Extra;
use crate::identity::{Identity, Resolver, windows_by_pid};
use crate::model::{HISTORY_LEN, MachineInfo, ProcKind, ProcSample, Snapshot, Totals};
use crate::network::{self, Adapters};
use crate::processes::{ProcKey, ProcessReader, RawSample, group_roots};
use crate::services::{Service, Services};
use crate::system::{self, CpuTimes};

struct Tracked {
    identity: Identity,
    cpu_time: i64,
    io_bytes: u64,
    history: VecDeque<f32>,
}

struct SystemCounters {
    query: Query,
    performance: Option<Counter>,
    modified: Option<Counter>,
    free: Option<Counter>,
    disks: DiskReader,
    gpu: GpuReader,
}

impl SystemCounters {
    fn open() -> Option<Self> {
        let query = Query::open()?;
        let out = Self {
            performance: query.add("\\Processor Information(_Total)\\% Processor Performance"),
            modified: query.add("\\Memory\\Modified Page List Bytes"),
            free: query.add("\\Memory\\Free & Zero Page List Bytes"),
            disks: DiskReader::new(&query),
            gpu: GpuReader::new(&query),
            query,
        };
        out.query.collect();
        Some(out)
    }
}

pub struct Sampler {
    info: MachineInfo,
    base_mhz: u32,
    reader: ProcessReader,
    resolver: Resolver,
    counters: Option<SystemCounters>,
    opening: Option<Receiver<Option<SystemCounters>>>,
    tracked: HashMap<ProcKey, Tracked>,
    services: Services,
    cpu: CpuTimes,
    cores: Vec<CpuTimes>,
    net: Adapters,
    net_details: network::Details,
    at: Instant,
    ticks: u64,
    history: VecDeque<Totals>,
}

fn push<T>(ring: &mut VecDeque<T>, value: T) {
    if ring.len() == HISTORY_LEN {
        ring.pop_front();
    }
    ring.push_back(value);
}

impl Sampler {
    pub fn new() -> Self {
        let mut sampler = Self {
            info: MachineInfo {
                cpu_name: system::cpu_name(),
                logical_cpus: system::logical_cpus(),
                base_mhz: system::base_mhz(),
                hardware: firmware::read(),
                mem_installed: system::installed_memory(),
                virtualization: system::virtualization(),
                caches: system::caches(),
                mem_total: system::memory().total,
            },
            base_mhz: system::base_mhz(),
            reader: ProcessReader::default(),
            resolver: Resolver::new(),
            counters: None,
            opening: Some(open_counters()),
            tracked: HashMap::new(),
            services: Services::read(),
            cpu: CpuTimes::read(),
            cores: system::cores(),
            net: network::read(),
            net_details: network::Details::default(),
            at: Instant::now(),
            ticks: 0,
            history: VecDeque::with_capacity(HISTORY_LEN),
        };
        if let Ok(list) = sampler.reader.read() {
            sampler.track(&list);
        }
        sampler.rebase();
        sampler
    }

    fn rebase(&mut self) {
        for raw in self.reader.read().unwrap_or_default() {
            if let Some(tracked) = self.tracked.get_mut(&raw.key) {
                tracked.cpu_time = raw.cpu_time;
                tracked.io_bytes = raw.io_bytes;
            }
        }
        self.cpu = CpuTimes::read();
        self.cores = system::cores();
        self.net = network::read();
        self.at = Instant::now();
    }

    pub fn info(&self) -> &MachineInfo {
        &self.info
    }

    pub fn history(&self) -> impl Iterator<Item = &Totals> {
        self.history.iter()
    }

    pub fn process_history(&self, id: &str) -> Vec<f32> {
        self.tracked
            .iter()
            .find(|(key, _)| key.id() == id)
            .map(|(_, tracked)| tracked.history.iter().copied().collect())
            .unwrap_or_default()
    }

    fn track(&mut self, list: &[RawSample]) {
        for raw in list {
            self.tracked.entry(raw.key).or_insert_with(|| Tracked {
                identity: self.resolver.resolve(raw.key.pid, &raw.exe),
                cpu_time: raw.cpu_time,
                io_bytes: raw.io_bytes,
                history: VecDeque::new(),
            });
        }
    }

    pub fn sample(&mut self, extra: Option<&Extra>) -> windows::core::Result<Snapshot> {
        let list = self.reader.read()?;
        let cpu = CpuTimes::read();
        let cores = system::cores();
        let net = network::read();
        let now = Instant::now();
        let seconds = now.duration_since(self.at).as_secs_f64().max(0.001);
        let cpu_ticks = cpu.total_since(self.cpu).max(1) as f64;
        let mut nets = network::usage(&self.net, &net, seconds);
        self.net_details.fill(&mut nets, &net);

        let new_host = list
            .iter()
            .any(|r| !self.tracked.contains_key(&r.key) && is_service_host(&r.exe));
        if new_host || self.ticks.is_multiple_of(15) {
            self.services.refresh();
        }
        self.track(&list);

        match self.opening.as_ref().map(Receiver::try_recv) {
            Some(Ok(counters)) => {
                self.counters = counters;
                self.opening = None;
            }
            Some(Err(TryRecvError::Disconnected)) => self.opening = None,
            _ => {}
        }

        let mut gpu = GpuSample::default();
        let mut totals = Totals {
            time_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as u64),
            cpu: cpu.usage_since(self.cpu),
            cpu_temp: extra.and_then(|e| e.cpu_temp),
            cpu_watts: extra.and_then(|e| e.cpu_watts),
            cores: cores
                .iter()
                .zip(&self.cores)
                .map(|(now, before)| now.usage_since(*before))
                .collect(),
            net_down: nets.iter().map(|n| n.down).sum(),
            net_up: nets.iter().map(|n| n.up).sum(),
            processes: list.len() as u32,
            threads: list.iter().map(|r| r.threads).sum(),
            uptime_s: system::uptime_s(),
            nets,
            starting: self.opening.is_some(),
            ..Default::default()
        };
        if let Some(counters) = &mut self.counters {
            counters.query.collect();
            let speed = counters
                .performance
                .and_then(Counter::value)
                .unwrap_or(0.0)
                .max(0.0);
            totals.cpu_mhz = (self.base_mhz as f64 * speed / 100.0).round() as u32;
            let bytes = |counter: Option<Counter>| Some(counter?.value()? as u64);
            totals.mem_modified = bytes(counters.modified);
            totals.mem_free = bytes(counters.free);
            totals.disks = counters.disks.read();
            gpu = counters.gpu.read();
        }
        totals.disk_read = totals.disks.iter().map(|d| d.read).sum();
        totals.disk_write = totals.disks.iter().map(|d| d.write).sum();
        totals.disk_busy = totals.disks.iter().map(|d| d.busy).fold(0.0, f32::max);
        totals.gpu = gpu.adapters.iter().map(|a| a.usage).fold(0.0, f32::max);
        totals.gpus = gpu.adapters;
        let memory = system::memory();
        totals.mem_used = memory.used;
        totals.mem_cached = memory.cached;
        totals.mem_commit = memory.commit;
        totals.mem_commit_limit = memory.commit_limit;
        totals.mem_kernel = memory.kernel;
        totals.mem_paged_pool = memory.paged_pool;
        totals.mem_non_paged_pool = memory.non_paged_pool;
        totals.mem_available = memory.available;
        totals.mem_compressed = list
            .iter()
            .find(|r| r.exe == "MemCompression" || r.exe == "Memory Compression")
            .map_or(0, |r| r.mem);
        totals.handles = memory.handles;

        let windows = windows_by_pid();
        let roots = group_roots(&list, &windows.visible, |key| {
            let identity = &self.tracked.get(&key)?.identity;
            Some((identity.path.as_deref()?, identity.company.as_deref()?))
        });
        let mut procs = Vec::with_capacity(list.len());
        for raw in &list {
            let Some(tracked) = self.tracked.get_mut(&raw.key) else {
                continue;
            };
            let used = (raw.cpu_time - tracked.cpu_time).max(0) as f64;
            let moved = raw.io_bytes.saturating_sub(tracked.io_bytes) as f64;
            tracked.cpu_time = raw.cpu_time;
            tracked.io_bytes = raw.io_bytes;
            let cpu = (used / cpu_ticks * 100.0).min(100.0) as f32;
            push(&mut tracked.history, cpu);
            let identity = &tracked.identity;
            let helped = extra.and_then(|e| e.procs.get(&raw.key));
            let kind = if self.services.needed_by_windows(raw.key.pid) {
                ProcKind::Critical
            } else if helped.is_some_and(|h| h.protected) && identity.kind != ProcKind::Critical {
                ProcKind::Protected
            } else {
                identity.kind
            };
            procs.push(ProcSample {
                id: raw.key.id(),
                group: roots[&raw.key].id(),
                pid: raw.key.pid,
                name: match self.services.of(raw.key.pid) {
                    names if is_service_host(&raw.exe) => service_host_name(names),
                    _ => identity.name.clone(),
                },
                exe: raw.exe.clone(),
                path: identity.path.clone(),
                company: identity.company.clone(),
                user: identity
                    .user
                    .clone()
                    .or_else(|| helped.and_then(|h| h.user.clone())),
                kind,
                service: !self.services.of(raw.key.pid).is_empty(),
                cpu,
                gpu: gpu.by_pid.get(&raw.key.pid).copied().unwrap_or(0.0),
                mem: raw.mem,
                disk: extra.map_or((moved / seconds).round(), |_| {
                    helped.map_or(0.0, |h| h.disk)
                }),
                net: extra
                    .filter(|e| e.network)
                    .map(|_| helped.map_or(0.0, |h| h.net)),
                threads: raw.threads,
                started_ms: raw.started_ms(),
                has_window: windows.visible.contains(&raw.key.pid),
                hung: windows.hung.contains(&raw.key.pid),
                suspended: raw.suspended,
            });
        }
        self.tracked.retain(|key, _| roots.contains_key(key));
        self.cpu = cpu;
        self.cores = cores;
        self.net = net;
        self.at = now;
        self.ticks += 1;
        if self.history.back().is_some_and(|t| t.starting) {
            self.history.pop_back();
        }
        push(&mut self.history, totals.clone());
        Ok(Snapshot {
            totals,
            procs,
            helper: extra.is_some(),
        })
    }
}

fn open_counters() -> Receiver<Option<SystemCounters>> {
    let (send, receive) = mpsc::channel();
    _ = std::thread::Builder::new()
        .name("counters".into())
        .spawn(move || _ = send.send(SystemCounters::open()));
    receive
}

impl Default for Sampler {
    fn default() -> Self {
        Self::new()
    }
}

fn is_service_host(exe: &str) -> bool {
    exe.eq_ignore_ascii_case("svchost.exe")
}

fn service_host_name(names: &[Service]) -> String {
    match names {
        [] => "Service Host".into(),
        [one] => format!("Service Host: {}", one.display),
        [first, rest @ ..] => {
            format!("Service Host: {} and {} more", first.display, rest.len())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn busy_loop_shows_up_as_cpu() {
        let mut sampler = Sampler::new();
        let first = sampler.sample(None).unwrap();
        assert!(!first.procs.is_empty());
        while sampler.sample(None).unwrap().totals.starting {
            std::thread::sleep(Duration::from_millis(50));
        }
        let before = sampler.history().count();
        let start = Instant::now();
        let mut x = 0u64;
        while start.elapsed() < Duration::from_millis(700) {
            x = std::hint::black_box(x.wrapping_add(1));
        }
        let snapshot = sampler.sample(None).unwrap();
        let me = snapshot
            .procs
            .iter()
            .find(|p| p.pid == std::process::id())
            .unwrap();
        let one_core = 100.0 / sampler.info().logical_cpus as f32;
        assert!(me.cpu > one_core * 0.3, "{} of {one_core}", me.cpu);
        assert!(snapshot.totals.cpu >= me.cpu * 0.8);
        assert!(
            snapshot.totals.mem_used > 0 && snapshot.totals.mem_used < sampler.info().mem_total
        );
        assert!(!snapshot.totals.disks.is_empty());
        assert!(sampler.process_history(&me.id).len() > 2);
        assert_eq!(sampler.history().count(), before + 1);
        assert!(sampler.history().all(|t| !t.starting));
    }

    #[test]
    #[ignore = "prints what this PC reports"]
    fn prints_this_pc() {
        let mut sampler = Sampler::new();
        while sampler.sample(None).unwrap().totals.starting {
            std::thread::sleep(Duration::from_millis(50));
        }
        std::thread::sleep(Duration::from_secs(1));
        let mut totals = sampler.sample(None).unwrap().totals;
        totals.cores.clear();
        println!("{:#?}\n{totals:#?}", sampler.info());
    }

    #[test]
    fn service_hosts_name_what_they_run() {
        let names = |n: &[&str]| {
            n.iter()
                .map(|s| Service {
                    name: s.to_string(),
                    display: s.to_string(),
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(service_host_name(&names(&["DCOM"])), "Service Host: DCOM");
        assert_eq!(
            service_host_name(&names(&["A", "B", "C"])),
            "Service Host: A and 2 more"
        );
    }
}
