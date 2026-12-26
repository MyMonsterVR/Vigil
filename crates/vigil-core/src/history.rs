use std::collections::HashMap;
use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::model::{ProcSample, Snapshot, Totals};

const SAMPLES: usize = 5;
const TOP: usize = 8;
const FLUSH: usize = 6;
const NEAREST_MS: u64 = 30_000;
const GAP_MS: u64 = 15_000;

pub type Result<T> = rusqlite::Result<T>;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Device {
    name: u32,
    values: [f32; 2],
    temp: Option<f32>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
struct App {
    name: u32,
    count: u16,
    cpu: f32,
    gpu: f32,
    mem: f32,
    disk: f32,
    net: Option<f32>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Record {
    cpu: f32,
    cpu_temp: Option<f32>,
    mem: f32,
    gpus: Vec<Device>,
    disks: Vec<Device>,
    nets: Vec<Device>,
    apps: Vec<App>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Lane {
    pub id: String,
    pub kind: &'static str,
    pub device: Option<String>,
    pub values: Vec<Option<f32>>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Range {
    pub from: u64,
    pub to: u64,
    pub oldest: Option<u64>,
    pub lanes: Vec<Lane>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUse {
    pub name: String,
    pub count: u16,
    pub cpu: f32,
    pub gpu: f32,
    pub mem: f32,
    pub disk: f32,
    pub net: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Moment {
    pub time_ms: u64,
    pub cpu: f32,
    pub mem: f32,
    pub apps: Vec<AppUse>,
}

#[derive(Default)]
struct Names {
    ids: HashMap<String, u32>,
    names: HashMap<u32, String>,
}

impl Names {
    fn load(db: &Connection) -> Result<Self> {
        let mut out = Self::default();
        let mut query = db.prepare("SELECT id, name FROM names")?;
        let rows = query.query_map([], |r| Ok((r.get::<_, u32>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (id, name) = row?;
            out.ids.insert(name.clone(), id);
            out.names.insert(id, name);
        }
        Ok(out)
    }

    fn id(&mut self, db: &Connection, name: &str) -> Result<u32> {
        if let Some(id) = self.ids.get(name) {
            return Ok(*id);
        }
        db.execute("INSERT INTO names (name) VALUES (?1)", [name])?;
        let id = db.last_insert_rowid() as u32;
        self.ids.insert(name.into(), id);
        self.names.insert(id, name.into());
        Ok(id)
    }

    fn name(&self, id: u32) -> String {
        self.names.get(&id).cloned().unwrap_or_default()
    }
}

pub struct History {
    db: Connection,
    names: Names,
    window: Vec<(Totals, HashMap<String, AppUse>)>,
    pending: Vec<(u64, Record)>,
    keep_days: u32,
    pruned_ms: u64,
}

fn apps_of(procs: &[ProcSample]) -> HashMap<String, AppUse> {
    let roots: HashMap<&str, &str> = procs
        .iter()
        .filter(|p| p.id == p.group)
        .map(|p| (p.id.as_str(), p.name.as_str()))
        .collect();
    let mut out: HashMap<String, AppUse> = HashMap::new();
    for p in procs {
        let name = roots.get(p.group.as_str()).copied().unwrap_or(&p.name);
        let app = out.entry(name.into()).or_insert_with(|| AppUse {
            name: name.into(),
            count: 0,
            cpu: 0.0,
            gpu: 0.0,
            mem: 0.0,
            disk: 0.0,
            net: None,
        });
        app.count = app.count.saturating_add(1);
        app.cpu += p.cpu;
        app.gpu += p.gpu;
        app.mem += p.mem as f32;
        app.disk += p.disk as f32;
        if let Some(net) = p.net {
            *app.net.get_or_insert(0.0) += net as f32;
        }
    }
    out
}

fn average(window: &[(Totals, HashMap<String, AppUse>)]) -> Vec<AppUse> {
    let share = 1.0 / window.len() as f32;
    let mut out: HashMap<&str, AppUse> = HashMap::new();
    for (_, apps) in window {
        for (name, app) in apps {
            let sum = out.entry(name).or_insert_with(|| AppUse {
                cpu: 0.0,
                gpu: 0.0,
                mem: 0.0,
                disk: 0.0,
                net: None,
                ..app.clone()
            });
            sum.count = sum.count.max(app.count);
            sum.cpu += app.cpu * share;
            sum.gpu += app.gpu * share;
            sum.mem += app.mem * share;
            sum.disk += app.disk * share;
            if let Some(net) = app.net {
                *sum.net.get_or_insert(0.0) += net * share;
            }
        }
    }
    out.into_values().collect()
}

type Reading = fn(&AppUse) -> f32;

fn busiest(mut apps: Vec<AppUse>) -> Vec<AppUse> {
    let metrics: [(Reading, f32); 5] = [
        (|a| a.cpu, 0.05),
        (|a| a.gpu, 0.5),
        (|a| a.mem, 1e6),
        (|a| a.disk, 1e3),
        (|a| a.net.unwrap_or(0.0), 1e3),
    ];
    let mut keep: Vec<String> = Vec::new();
    for (metric, least) in metrics {
        apps.sort_by(|a, b| metric(b).total_cmp(&metric(a)));
        for app in apps.iter().take(TOP).filter(|a| metric(a) >= least) {
            if !keep.contains(&app.name) {
                keep.push(app.name.clone());
            }
        }
    }
    apps.retain(|a| keep.contains(&a.name));
    apps
}

fn numbered(names: impl Iterator<Item = String>) -> Vec<String> {
    let mut seen: HashMap<String, u32> = HashMap::new();
    names
        .map(|name| {
            let count = seen.entry(name.clone()).or_default();
            *count += 1;
            match *count {
                1 => name,
                n => format!("{name} {n}"),
            }
        })
        .collect()
}

impl History {
    pub fn open(path: &Path) -> Result<Self> {
        Self::with(Connection::open(path)?)
    }

    fn with(db: Connection) -> Result<Self> {
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA auto_vacuum = INCREMENTAL;
             CREATE TABLE IF NOT EXISTS names (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE);
             CREATE TABLE IF NOT EXISTS samples (t INTEGER PRIMARY KEY, v INTEGER NOT NULL, data BLOB NOT NULL);",
        )?;
        Ok(Self {
            names: Names::load(&db)?,
            db,
            window: Vec::with_capacity(SAMPLES),
            pending: Vec::new(),
            keep_days: 7,
            pruned_ms: 0,
        })
    }

    pub fn keep(&mut self, days: u32) {
        self.keep_days = days.clamp(1, 90);
        self.pruned_ms = 0;
    }

    pub fn clear(&mut self) -> Result<()> {
        self.pending.clear();
        self.window.clear();
        self.names = Names::default();
        self.db
            .execute_batch("DELETE FROM samples; DELETE FROM names; VACUUM;")
    }

    pub fn add(&mut self, snapshot: &Snapshot) -> Result<()> {
        if self
            .window
            .last()
            .is_some_and(|(t, _)| snapshot.totals.time_ms.saturating_sub(t.time_ms) > GAP_MS)
        {
            self.window.clear();
        }
        self.window
            .push((snapshot.totals.clone(), apps_of(&snapshot.procs)));
        if self.window.len() < SAMPLES {
            return Ok(());
        }
        let window = std::mem::take(&mut self.window);
        let record = self.record(&window)?;
        self.pending.push((snapshot.totals.time_ms, record));
        if self.pending.len() >= FLUSH {
            self.flush()?;
        }
        Ok(())
    }

    fn record(&mut self, window: &[(Totals, HashMap<String, AppUse>)]) -> Result<Record> {
        let share = 1.0 / window.len() as f32;
        let mean = |f: &dyn Fn(&Totals) -> f32| window.iter().map(|(t, _)| f(t) * share).sum();
        let last = &window[window.len() - 1].0;
        let (db, names) = (&self.db, &mut self.names);
        let gpu_names = numbered(last.gpus.iter().map(|g| g.name.clone()));
        let mut gpus = Vec::new();
        for (gpu, name) in last.gpus.iter().zip(gpu_names) {
            let find = |t: &Totals| {
                t.gpus
                    .iter()
                    .find(|g| g.id == gpu.id)
                    .map_or(0.0, |g| g.usage)
            };
            gpus.push(Device {
                name: names.id(db, &name)?,
                values: [mean(&find), gpu.mem_used as f32],
                temp: gpu.temp,
            });
        }
        let disk_names = numbered(last.disks.iter().map(|d| {
            if d.letters.is_empty() {
                d.name.clone()
            } else {
                d.letters.clone()
            }
        }));
        let mut disks = Vec::new();
        for (disk, name) in last.disks.iter().zip(disk_names) {
            let find = |t: &Totals| t.disks.iter().find(|d| d.id == disk.id).cloned();
            disks.push(Device {
                name: names.id(db, &name)?,
                values: [
                    mean(&|t| find(t).map_or(0.0, |d| d.read as f32)),
                    mean(&|t| find(t).map_or(0.0, |d| d.write as f32)),
                ],
                temp: disk.temp,
            });
        }
        let net_names = numbered(last.nets.iter().map(|n| n.name.clone()));
        let mut nets = Vec::new();
        for (net, name) in last.nets.iter().zip(net_names) {
            let find = |t: &Totals| t.nets.iter().find(|n| n.id == net.id).cloned();
            nets.push(Device {
                name: names.id(db, &name)?,
                values: [
                    mean(&|t| find(t).map_or(0.0, |n| n.down as f32)),
                    mean(&|t| find(t).map_or(0.0, |n| n.up as f32)),
                ],
                temp: None,
            });
        }
        let mut apps = Vec::new();
        for app in busiest(average(window)) {
            apps.push(App {
                name: names.id(db, &app.name)?,
                count: app.count,
                cpu: app.cpu,
                gpu: app.gpu,
                mem: app.mem,
                disk: app.disk,
                net: app.net,
            });
        }
        Ok(Record {
            cpu: mean(&|t| t.cpu),
            cpu_temp: last.cpu_temp,
            mem: mean(&|t| t.mem_used as f32),
            gpus,
            disks,
            nets,
            apps,
        })
    }

    pub fn flush(&mut self) -> Result<()> {
        let Some(&(now, _)) = self.pending.last() else {
            return Ok(());
        };
        let write = self.db.transaction()?;
        for (time, record) in &self.pending {
            let data = postcard::to_stdvec(record).unwrap_or_default();
            write.execute(
                "INSERT OR REPLACE INTO samples (t, v, data) VALUES (?1, 1, ?2)",
                params![*time as i64, data],
            )?;
        }
        write.commit()?;
        self.pending.clear();
        if now.saturating_sub(self.pruned_ms) > 3_600_000 {
            self.pruned_ms = now;
            let oldest = now.saturating_sub(self.keep_days as u64 * 86_400_000);
            self.db
                .execute("DELETE FROM samples WHERE t < ?1", [oldest as i64])?;
            self.db.execute_batch("PRAGMA incremental_vacuum;")?;
        }
        Ok(())
    }

    fn between(&self, from: u64, to: u64) -> Result<Vec<(u64, Record)>> {
        let mut query = self.db.prepare(
            "SELECT t, data FROM samples WHERE t BETWEEN ?1 AND ?2 AND v = 1 ORDER BY t",
        )?;
        let rows = query.query_map([from as i64, to as i64], |r| {
            Ok((r.get::<_, i64>(0)? as u64, r.get::<_, Vec<u8>>(1)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (time, data) = row?;
            if let Ok(record) = postcard::from_bytes(&data) {
                out.push((time, record));
            }
        }
        out.extend(
            self.pending
                .iter()
                .filter(|(t, _)| (from..=to).contains(t))
                .cloned(),
        );
        Ok(out)
    }

    pub fn range(&self, from: u64, to: u64, points: usize) -> Result<Range> {
        let points = points.clamp(2, 2000);
        let to = to.max(from + 1);
        let records = self.between(from, to)?;
        let mut lanes: Vec<Lane> = Vec::new();
        for (time, record) in &records {
            let slot =
                ((time - from) as f64 / (to - from) as f64 * (points - 1) as f64).round() as usize;
            let mut put = |kind: &'static str, device: Option<u32>, value: Option<f32>| {
                let Some(value) = value else { return };
                let id = device.map_or(kind.to_string(), |d| format!("{kind}-{d}"));
                let lane = match lanes.iter().position(|l| l.id == id) {
                    Some(found) => &mut lanes[found],
                    None => {
                        lanes.push(Lane {
                            id,
                            kind,
                            device: device.map(|d| self.names.name(d)),
                            values: vec![None; points],
                        });
                        lanes.last_mut().unwrap()
                    }
                };
                let peak = lane.values[slot].map_or(value, |old| old.max(value));
                lane.values[slot] = Some(peak);
            };
            put("cpu", None, Some(record.cpu));
            put("cpuTemp", None, record.cpu_temp);
            put("mem", None, Some(record.mem));
            for gpu in &record.gpus {
                put("gpu", Some(gpu.name), Some(gpu.values[0]));
                put("gpuTemp", Some(gpu.name), gpu.temp);
            }
            for disk in &record.disks {
                put(
                    "disk",
                    Some(disk.name),
                    Some(disk.values[0] + disk.values[1]),
                );
                put("diskTemp", Some(disk.name), disk.temp);
            }
            for net in &record.nets {
                put("net", Some(net.name), Some(net.values[0] + net.values[1]));
            }
        }
        for lane in &mut lanes {
            bridge(&mut lane.values, from, to);
        }
        let saved: Option<i64> = self
            .db
            .query_row("SELECT min(t) FROM samples", [], |r| r.get(0))
            .optional()?
            .flatten();
        Ok(Range {
            from,
            to,
            oldest: saved
                .map(|t| t as u64)
                .or(self.pending.first().map(|p| p.0)),
            lanes,
        })
    }

    pub fn at(&self, time: u64) -> Result<Option<Moment>> {
        let near = self.between(time.saturating_sub(NEAREST_MS), time + NEAREST_MS)?;
        Ok(near
            .into_iter()
            .min_by_key(|(t, _)| t.abs_diff(time))
            .map(|(time_ms, record)| Moment {
                time_ms,
                cpu: record.cpu,
                mem: record.mem,
                apps: record
                    .apps
                    .iter()
                    .map(|a| AppUse {
                        name: self.names.name(a.name),
                        count: a.count,
                        cpu: a.cpu,
                        gpu: a.gpu,
                        mem: a.mem,
                        disk: a.disk,
                        net: a.net,
                    })
                    .collect(),
            }))
    }
}

fn bridge(values: &mut [Option<f32>], from: u64, to: u64) {
    let step = (to - from) as f64 / (values.len() - 1) as f64;
    let reach = (GAP_MS as f64 / step).floor() as usize;
    let mut last: Option<(usize, f32)> = None;
    for i in 0..values.len() {
        let Some(value) = values[i] else { continue };
        if let Some((at, old)) = last
            && i - at > 1
            && i - at <= reach
        {
            for (k, slot) in values.iter_mut().enumerate().take(i).skip(at + 1) {
                let part = (k - at) as f32 / (i - at) as f32;
                *slot = Some(old + (value - old) * part);
            }
        }
        last = Some((i, value));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{DiskUse, ProcKind};

    fn proc(id: &str, group: &str, name: &str, cpu: f32) -> ProcSample {
        ProcSample {
            id: id.into(),
            group: group.into(),
            pid: 1,
            name: name.into(),
            exe: String::new(),
            path: None,
            company: None,
            user: None,
            kind: ProcKind::User,
            service: false,
            cpu,
            gpu: 0.0,
            mem: 5_000_000,
            disk: 0.0,
            net: None,
            threads: 1,
            started_ms: 0,
            has_window: false,
            hung: false,
            suspended: false,
        }
    }

    fn disk(id: &str, letters: &str, read: f64) -> DiskUse {
        DiskUse {
            id: id.into(),
            name: "SSD".into(),
            letters: letters.into(),
            size: 1,
            read,
            write: 0.0,
            busy: 0.0,
            temp: Some(40.0),
            ..Default::default()
        }
    }

    fn snapshot(time_ms: u64, cpu: f32) -> Snapshot {
        Snapshot {
            totals: Totals {
                time_ms,
                cpu,
                mem_used: 1000,
                disks: vec![
                    disk("0", "C:", 10.0),
                    disk("1", "", 20.0),
                    disk("2", "", 30.0),
                ],
                ..Default::default()
            },
            procs: vec![
                proc("1", "1", "Game", cpu * 0.5),
                proc("2", "1", "Helper", cpu * 0.25),
                proc("3", "3", "Idle", 0.0),
            ],
            helper: false,
        }
    }

    fn filled(seconds: u64) -> History {
        let mut history = History::with(Connection::open_in_memory().unwrap()).unwrap();
        for s in 0..seconds {
            history
                .add(&snapshot(
                    1_000_000 + s * 1000,
                    if s < 60 { 20.0 } else { 80.0 },
                ))
                .unwrap();
        }
        history
    }

    #[test]
    fn saved_and_pending_samples_answer_the_same_way() {
        let mut history = filled(120);
        let before = history.at(1_030_000).unwrap().unwrap();
        history.flush().unwrap();
        assert_eq!(history.at(1_030_000).unwrap().unwrap(), before);
        assert_eq!(before.cpu.round(), 20.0);
        let game = before.apps.iter().find(|a| a.name == "Game").unwrap();
        assert_eq!((game.count, game.cpu.round()), (2, 15.0));
        let late = history.at(1_110_000).unwrap().unwrap();
        assert_eq!(late.cpu.round(), 80.0);
        assert!(history.at(9_000_000).unwrap().is_none());
    }

    #[test]
    fn every_disk_gets_its_own_lane() {
        let range = filled(60).range(1_000_000, 1_060_000, 61).unwrap();
        let disks: Vec<_> = range
            .lanes
            .iter()
            .filter(|l| l.kind == "disk")
            .map(|l| (l.device.clone().unwrap(), l.values[4].unwrap().round()))
            .collect();
        assert_eq!(
            disks,
            [
                ("C:".into(), 10.0),
                ("SSD".into(), 20.0),
                ("SSD 2".into(), 30.0)
            ]
        );
    }

    #[test]
    fn short_gaps_are_joined_and_long_ones_stay_empty() {
        let mut history = filled(30);
        for s in 0..30 {
            history.add(&snapshot(1_600_000 + s * 1000, 50.0)).unwrap();
        }
        let range = history.range(1_000_000, 1_640_000, 641).unwrap();
        let cpu = &range.lanes[0].values;
        assert!(cpu[5..=29].iter().all(Option::is_some));
        assert!(cpu[31..600].iter().all(Option::is_none));
        assert!(cpu[604..=629].iter().all(Option::is_some));
    }

    #[test]
    fn old_samples_are_removed() {
        let mut history = filled(60);
        history.flush().unwrap();
        history.keep(1);
        for s in 0..60 {
            history
                .add(&snapshot(100_000_000 + s * 1000, 50.0))
                .unwrap();
        }
        assert!(history.at(1_030_000).unwrap().is_none());
        assert!(history.at(100_030_000).unwrap().is_some());
    }
}
