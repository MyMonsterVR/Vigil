use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use vigil_core::ProcKey;
use vigil_core::guard::{Action, Refusal, Target};
use vigil_core::privileged::{
    DiskReader, NetworkTrace, ProcUse, enable_privilege, owner, stop_network_session,
};
use vigil_core::services::{self, Services};
use vigil_core::startup::{self, Entry, Impact};
use vigil_core::wire::{Request, Response, Stats, Status, VERSION};
use windows::Win32::Foundation::NTSTATUS;

use crate::cpu::CpuReader;
use crate::{registry, taskmgr};

pub const SETTINGS: &str = r"SOFTWARE\Vigil";
const CPU_SWITCH: &str = "CpuTemperature";
const MEMORY_LIST: u32 = 80;
const PURGE_STANDBY_LIST: u32 = 4;
const IDLE: Duration = Duration::from_secs(15);

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtSetSystemInformation(class: u32, data: *const u32, size: u32) -> NTSTATUS;
}

#[derive(Default)]
struct Live {
    trace: Option<NetworkTrace>,
    trace_failed: bool,
    cpu: CpuReader,
    asked: Option<Instant>,
}

pub struct Work {
    live: Mutex<Live>,
}

impl Work {
    pub fn start() -> Arc<Self> {
        for privilege in ["SeDebugPrivilege", "SeProfileSingleProcessPrivilege"] {
            _ = enable_privilege(privilege);
        }
        stop_network_session();
        let work = Arc::new(Self {
            live: Mutex::default(),
        });
        work.live
            .lock()
            .cpu
            .set(registry::number(SETTINGS, CPU_SWITCH) == Some(1));
        let watched = Arc::downgrade(&work);
        _ = std::thread::Builder::new()
            .name("idle".into())
            .spawn(move || {
                while let Some(work) = watched.upgrade() {
                    {
                        let mut live = work.live.lock();
                        if live.asked.is_some_and(|at| at.elapsed() > IDLE) {
                            live.asked = None;
                            live.trace = None;
                            live.trace_failed = false;
                        }
                    }
                    drop(work);
                    std::thread::sleep(Duration::from_secs(5));
                }
            });
        work
    }

    pub fn stop(&self) {
        self.live.lock().trace = None;
        stop_network_session();
    }

    fn status(&self) -> Status {
        Status {
            replaces_task_manager: taskmgr::replaced(),
            cpu_sensor: self.live.lock().cpu.state(),
        }
    }
}

pub struct Session {
    work: Arc<Work>,
    disks: DiskReader,
    known: HashSet<ProcKey>,
}

impl Session {
    pub fn new(work: Arc<Work>) -> Self {
        Self {
            work,
            disks: DiskReader::default(),
            known: HashSet::new(),
        }
    }

    pub fn answer(&mut self, request: Request) -> Response {
        let done = match request {
            Request::Hello { .. } => {
                return Response::Hello {
                    version: VERSION,
                    status: self.work.status(),
                };
            }
            Request::Stats => {
                return match self.stats() {
                    Ok(stats) => Response::Stats(Box::new(stats)),
                    Err(e) => Response::Refused(e.into()),
                };
            }
            Request::ReplaceTaskManager(on) => {
                return self.changed(taskmgr::replace(on));
            }
            Request::CpuTemperature(on) => {
                let saved = registry::set_number(SETTINGS, CPU_SWITCH, on as u32);
                self.work.live.lock().cpu.set(on);
                return self.changed(saved.map_err(Refusal::from));
            }
            Request::End(key) => Target::check(key, Action::End).and_then(|t| t.end(5000)),
            Request::Suspend(key) => Target::check(key, Action::Suspend).and_then(|t| t.suspend()),
            Request::Resume(key) => Target::check(key, Action::Resume).and_then(|t| t.resume()),
            Request::RestartServices(key) => restart_services(key),
            Request::ClearCache => clear_cache(),
            Request::SwitchStartup { entry, on } => switch_startup(&entry, on),
            Request::StartupImpact => return Response::Impact(startup_impact()),
        };
        done.map_or_else(Response::Refused, |()| Response::Done)
    }

    fn changed(&self, result: Result<(), Refusal>) -> Response {
        result.map_or_else(Response::Refused, |()| Response::Status(self.work.status()))
    }

    fn stats(&mut self) -> windows::core::Result<Stats> {
        let list = self.disks.read()?;
        let running: HashSet<ProcKey> = list.iter().map(|(key, _)| *key).collect();
        self.known.retain(|key| running.contains(key));
        let owners = running
            .iter()
            .filter(|key| self.known.insert(**key))
            .map(|key| owner(*key))
            .collect();
        let mut live = self.work.live.lock();
        live.asked = Some(Instant::now());
        if live.trace.is_none() && !live.trace_failed {
            live.trace = NetworkTrace::start().ok();
            live.trace_failed = live.trace.is_none();
        }
        let moved = live.trace.as_ref().map(|trace| {
            trace.forget(|pid| running.iter().any(|key| key.pid == pid));
            trace.moved()
        });
        let (cpu_temp, cpu_watts) = live.cpu.read();
        let cpu_sensor = live.cpu.state();
        drop(live);
        Ok(Stats {
            at_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as u64),
            network: moved.is_some(),
            uses: list
                .into_iter()
                .map(|(key, disk)| ProcUse {
                    pid: key.pid,
                    created: key.created,
                    disk,
                    net: moved
                        .as_ref()
                        .and_then(|m| m.get(&key.pid).copied())
                        .unwrap_or(0),
                })
                .collect(),
            owners,
            cpu_temp,
            cpu_watts,
            status: Status {
                replaces_task_manager: taskmgr::replaced(),
                cpu_sensor,
            },
        })
    }
}

fn restart_services(key: ProcKey) -> Result<(), Refusal> {
    let target = Target::check(key, Action::End)?;
    let names: Vec<String> = Services::read()
        .of(key.pid)
        .iter()
        .map(|s| s.name.clone())
        .collect();
    if names.is_empty() {
        return Err(Refusal::Failed("It does not run any services".into()));
    }
    target.end(5000)?;
    for name in names {
        let begun = Instant::now();
        while services::process_of(&name).is_none() {
            let started = services::start(&name);
            if started.is_err() && begun.elapsed() > Duration::from_secs(8) {
                started?;
            }
            std::thread::sleep(Duration::from_millis(250));
            if begun.elapsed() > Duration::from_secs(15) {
                return Err(Refusal::Failed(format!("{name} did not start again")));
            }
        }
    }
    Ok(())
}

fn clear_cache() -> Result<(), Refusal> {
    let status = unsafe {
        NtSetSystemInformation(MEMORY_LIST, &PURGE_STANDBY_LIST, size_of::<u32>() as u32)
    };
    Ok(status.ok()?)
}

fn switch_startup(entry: &Entry, on: bool) -> Result<(), Refusal> {
    if !entry.place.needs_helper() || !startup::exists(entry) {
        return Err(Refusal::Failed(
            "That startup entry no longer exists".into(),
        ));
    }
    Ok(startup::switch(entry, on)?)
}

fn startup_impact() -> Vec<Impact> {
    let folder = std::env::var("SystemRoot")
        .map(|root| format!(r"{root}\System32\wdi\LogFiles\StartupInfo"))
        .unwrap_or_default();
    let newest = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|f| {
            f.path()
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("xml"))
        })
        .max_by_key(|f| f.metadata().and_then(|m| m.modified()).ok());
    let Some(bytes) = newest.and_then(|f| std::fs::read(f.path()).ok()) else {
        return Vec::new();
    };
    let text = if bytes.starts_with(&[0xff, 0xfe]) {
        let wide: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| u16::from_le_bytes(*b))
            .collect();
        String::from_utf16_lossy(&wide)
    } else {
        String::from_utf8_lossy(&bytes).into_owned()
    };
    startup::impacts(&text)
}
