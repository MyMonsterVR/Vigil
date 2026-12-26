use std::collections::{HashMap, HashSet, VecDeque};

use serde::{Deserialize, Serialize};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_CPU_RATE_CONTROL,
    JOB_OBJECT_CPU_RATE_CONTROL_ENABLE, JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP,
    JOBOBJECT_CPU_RATE_CONTROL_INFORMATION, JobObjectCpuRateControlInformation,
    SetInformationJobObject,
};
use windows::Win32::System::Threading::{PROCESS_SET_QUOTA, PROCESS_TERMINATE};
use windows::Win32::UI::Shell::{
    QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
};
use windows::core::PCWSTR;

use crate::guard::{Action, Target};
use crate::handle::Handle;
use crate::model::{ProcKind, Snapshot, Totals};
use crate::processes::ProcKey;

const LEAK_POINTS: usize = 61;
const LEAK_STEP_MS: u64 = 60_000;
const LEAK_GROWTH: f64 = 500.0 * 1024.0 * 1024.0;
const LEAK_QUIET_MS: u64 = 6 * 3_600_000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum When {
    Always,
    FullScreen,
    Running { exe: String, name: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Metric {
    Cpu,
    CpuTemp,
    Memory,
    Gpu,
    GpuTemp,
    DiskBusy,
    DiskTemp,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum Kind {
    Cap {
        exe: String,
        name: String,
        percent: u32,
        when: When,
    },
    Alert {
        metric: Metric,
        device: Option<String>,
        above: f32,
        seconds: u32,
    },
    Leak,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub id: String,
    pub on: bool,
    #[serde(flatten)]
    pub kind: Kind,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    pub rule: String,
    pub time_ms: u64,
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleState {
    pub active: bool,
    pub problem: Option<String>,
}

struct Reading {
    device: Option<String>,
    label: String,
    value: f32,
}

impl Metric {
    fn unit(self) -> &'static str {
        match self {
            Self::CpuTemp | Self::GpuTemp | Self::DiskTemp => " °C",
            _ => "%",
        }
    }

    fn read(self, t: &Totals, mem_total: u64) -> Vec<Reading> {
        let one = |label: &str, value: Option<f32>| {
            value
                .map(|value| Reading {
                    device: None,
                    label: label.into(),
                    value,
                })
                .into_iter()
                .collect()
        };
        let disks = |value: fn(&crate::model::DiskUse) -> Option<f32>, what: &str| {
            t.disks
                .iter()
                .filter_map(|d| {
                    let name = if d.letters.is_empty() {
                        &d.name
                    } else {
                        &d.letters
                    };
                    Some(Reading {
                        device: Some(d.id.clone()),
                        label: format!("{name} {what}"),
                        value: value(d)?,
                    })
                })
                .collect()
        };
        let gpus = |value: fn(&crate::model::GpuUse) -> Option<f32>, what: &str| {
            t.gpus
                .iter()
                .filter_map(|g| {
                    Some(Reading {
                        device: Some(g.name.clone()),
                        label: format!("{} {what}", g.name),
                        value: value(g)?,
                    })
                })
                .collect()
        };
        match self {
            Self::Cpu => one("CPU", Some(t.cpu)),
            Self::CpuTemp => one("CPU temperature", t.cpu_temp),
            Self::Memory => one(
                "Memory",
                Some((t.mem_used as f64 / mem_total.max(1) as f64 * 100.0) as f32),
            ),
            Self::Gpu => gpus(|g| Some(g.usage), "usage"),
            Self::GpuTemp => gpus(|g| g.temp, "temperature"),
            Self::DiskBusy => disks(|d| Some(d.busy), "active time"),
            Self::DiskTemp => disks(|d| d.temp, "temperature"),
        }
    }
}

struct Cap {
    job: Handle,
    percent: u32,
    applied: bool,
    members: HashSet<ProcKey>,
    refused: HashMap<ProcKey, String>,
}

impl Cap {
    fn new() -> Option<Self> {
        let job = unsafe { CreateJobObjectW(None, PCWSTR::null()) }.ok()?;
        Some(Self {
            job: Handle(job),
            percent: 0,
            applied: false,
            members: HashSet::new(),
            refused: HashMap::new(),
        })
    }

    fn set(&mut self, percent: Option<u32>) -> windows::core::Result<()> {
        let wanted = percent.unwrap_or(self.percent).clamp(1, 100);
        let on = percent.is_some();
        if self.applied == on && self.percent == wanted {
            return Ok(());
        }
        let mut info = JOBOBJECT_CPU_RATE_CONTROL_INFORMATION::default();
        if on {
            info.ControlFlags =
                JOB_OBJECT_CPU_RATE_CONTROL_ENABLE | JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP;
            info.Anonymous.CpuRate = wanted * 100;
        } else {
            info.ControlFlags = JOB_OBJECT_CPU_RATE_CONTROL(0);
        }
        unsafe {
            SetInformationJobObject(
                self.job.0,
                JobObjectCpuRateControlInformation,
                (&raw const info).cast(),
                size_of_val(&info) as u32,
            )
        }?;
        self.percent = wanted;
        self.applied = on;
        Ok(())
    }

    fn include(&mut self, keys: &[ProcKey]) {
        self.members.retain(|k| keys.contains(k));
        self.refused.retain(|k, _| keys.contains(k));
        for key in keys {
            if self.members.contains(key) || self.refused.contains_key(key) {
                continue;
            }
            let added = Target::check(*key, Action::Limit).and_then(|target| {
                let process = target.open(PROCESS_SET_QUOTA | PROCESS_TERMINATE)?;
                unsafe { AssignProcessToJobObject(self.job.0, process.0) }?;
                Ok(())
            });
            match added {
                Ok(()) => _ = self.members.insert(*key),
                Err(e) => _ = self.refused.insert(*key, e.to_string()),
            }
        }
    }
}

impl Drop for Cap {
    fn drop(&mut self) {
        _ = self.set(None);
    }
}

#[derive(Default)]
struct Watch {
    since: Option<u64>,
    calm: Option<u64>,
    told: bool,
}

impl Watch {
    fn step(&mut self, now: u64, value: f32, above: f32, seconds: u32) -> bool {
        if value > above {
            self.calm = None;
            let since = *self.since.get_or_insert(now);
            if !self.told && now.saturating_sub(since) >= seconds as u64 * 1000 {
                self.told = true;
                return true;
            }
            return false;
        }
        self.since = None;
        let calm = *self.calm.get_or_insert(now);
        if now.saturating_sub(calm) >= 10_000 {
            self.told = false;
        }
        false
    }
}

#[derive(Default)]
struct Growth {
    points: VecDeque<f64>,
    told_ms: Option<u64>,
}

impl Growth {
    fn step(&mut self, now: u64, bytes: f64) -> Option<f64> {
        if self.points.len() == LEAK_POINTS {
            self.points.pop_front();
        }
        self.points.push_back(bytes);
        let first = *self.points.front()?;
        let quiet = self
            .told_ms
            .is_some_and(|at| now.saturating_sub(at) < LEAK_QUIET_MS);
        if self.points.len() < LEAK_POINTS || quiet {
            return None;
        }
        let rising = self
            .points
            .iter()
            .zip(self.points.iter().skip(1))
            .filter(|(a, b)| *b >= *a)
            .count();
        let grown = bytes - first;
        if grown > LEAK_GROWTH && bytes > first * 1.5 && rising * 10 >= (LEAK_POINTS - 1) * 8 {
            self.told_ms = Some(now);
            return Some(grown);
        }
        None
    }
}

pub fn full_screen() -> bool {
    unsafe { SHQueryUserNotificationState() }.is_ok_and(|state| {
        state == QUNS_RUNNING_D3D_FULL_SCREEN
            || state == QUNS_BUSY
            || state == QUNS_PRESENTATION_MODE
    })
}

#[derive(Default)]
pub struct Engine {
    rules: Vec<Rule>,
    caps: HashMap<String, Cap>,
    watches: HashMap<(String, Option<String>), Watch>,
    growth: HashMap<String, Growth>,
    growth_ms: u64,
    states: HashMap<String, RuleState>,
}

impl Engine {
    pub fn set(&mut self, rules: Vec<Rule>) {
        self.caps.retain(|id, _| {
            rules
                .iter()
                .any(|new| &new.id == id && self.rules.iter().any(|old| old.kind == new.kind))
        });
        self.watches
            .retain(|(id, _), _| rules.iter().any(|r| &r.id == id && r.on));
        self.states
            .retain(|id, _| rules.iter().any(|r| &r.id == id));
        self.rules = rules;
    }

    pub fn states(&self) -> &HashMap<String, RuleState> {
        &self.states
    }

    pub fn step(&mut self, snapshot: &Snapshot, mem_total: u64) -> Vec<Notice> {
        let now = snapshot.totals.time_ms;
        let mut notices = Vec::new();
        for rule in self.rules.clone() {
            let state = match &rule.kind {
                Kind::Cap {
                    exe, percent, when, ..
                } => self.cap(&rule, exe, *percent, when, snapshot),
                Kind::Alert {
                    metric,
                    device,
                    above,
                    seconds,
                } => {
                    let mut state = RuleState::default();
                    let readings = metric.read(&snapshot.totals, mem_total);
                    let mut seen = false;
                    for reading in readings
                        .into_iter()
                        .filter(|r| device.is_none() || &r.device == device)
                    {
                        seen = true;
                        if !rule.on {
                            break;
                        }
                        let watch = self
                            .watches
                            .entry((rule.id.clone(), reading.device.clone()))
                            .or_default();
                        if watch.step(now, reading.value, *above, *seconds) {
                            notices
                                .push(alert_notice(&rule, snapshot, *metric, &reading, *seconds));
                        }
                        state.active |= watch.told;
                    }
                    if !seen {
                        state.problem = Some(match metric {
                            Metric::CpuTemp => "Waiting for the CPU temperature reading".into(),
                            _ => "This reading is not available right now".into(),
                        });
                    }
                    state
                }
                Kind::Leak => RuleState::default(),
            };
            self.states.insert(rule.id, state);
        }
        self.leaks(snapshot, now, &mut notices);
        notices
    }

    fn cap(
        &mut self,
        rule: &Rule,
        exe: &str,
        percent: u32,
        when: &When,
        snapshot: &Snapshot,
    ) -> RuleState {
        let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
        let due = rule.on
            && match when {
                When::Always => true,
                When::FullScreen => full_screen(),
                When::Running { exe: other, .. } => {
                    snapshot.procs.iter().any(|p| same(&p.exe, other))
                }
            };
        let keys: Vec<ProcKey> = snapshot
            .procs
            .iter()
            .filter(|p| p.kind == ProcKind::User && same(&p.exe, exe))
            .filter_map(|p| ProcKey::parse(&p.id))
            .collect();
        if !due && !self.caps.contains_key(&rule.id) {
            return RuleState::default();
        }
        if !self.caps.contains_key(&rule.id) {
            let Some(cap) = Cap::new() else {
                return RuleState::default();
            };
            self.caps.insert(rule.id.clone(), cap);
        }
        let Some(cap) = self.caps.get_mut(&rule.id) else {
            return RuleState::default();
        };
        if due {
            cap.include(&keys);
        }
        let set = cap.set(due.then_some(percent));
        RuleState {
            active: due && !cap.members.is_empty() && set.is_ok(),
            problem: set
                .err()
                .map(|e| e.message())
                .or_else(|| cap.refused.values().next().cloned())
                .filter(|_| due),
        }
    }

    fn leaks(&mut self, snapshot: &Snapshot, now: u64, notices: &mut Vec<Notice>) {
        let Some(rule) = self
            .rules
            .iter()
            .find(|r| r.on && r.kind == Kind::Leak)
            .map(|r| r.id.clone())
        else {
            self.growth.clear();
            return;
        };
        if now.saturating_sub(self.growth_ms) < LEAK_STEP_MS {
            return;
        }
        if now.saturating_sub(self.growth_ms) > LEAK_STEP_MS * 3 {
            self.growth.clear();
        }
        self.growth_ms = now;
        let mut groups: HashMap<&str, (f64, &str)> = HashMap::new();
        for p in &snapshot.procs {
            let entry = groups.entry(&p.group).or_insert((0.0, &p.name));
            entry.0 += p.mem as f64;
            if p.id == p.group {
                entry.1 = &p.name;
            }
        }
        self.growth.retain(|id, _| groups.contains_key(id.as_str()));
        for (id, (bytes, name)) in groups {
            if let Some(grown) = self.growth.entry(id.into()).or_default().step(now, bytes) {
                notices.push(Notice {
                    rule: rule.clone(),
                    time_ms: now,
                    title: format!("{name} keeps using more memory"),
                    body: format!(
                        "It grew by {:.1} GB in the last hour and now uses {:.1} GB. Restarting it gives the memory back.",
                        grown / 1_073_741_824.0,
                        bytes / 1_073_741_824.0
                    ),
                });
            }
        }
    }
}

fn alert_notice(
    rule: &Rule,
    snapshot: &Snapshot,
    metric: Metric,
    reading: &Reading,
    seconds: u32,
) -> Notice {
    let mut apps: HashMap<&str, f64> = HashMap::new();
    for p in &snapshot.procs {
        *apps.entry(&p.name).or_default() += match metric {
            Metric::Cpu | Metric::CpuTemp => p.cpu as f64,
            Metric::Memory => p.mem as f64,
            Metric::Gpu | Metric::GpuTemp => p.gpu as f64,
            Metric::DiskBusy | Metric::DiskTemp => p.disk,
        };
    }
    let top = apps
        .into_iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .filter(|(_, used)| *used > 0.0)
        .map(|(name, _)| format!(" {name} is using the most."))
        .unwrap_or_default();
    Notice {
        rule: rule.id.clone(),
        time_ms: snapshot.totals.time_ms,
        title: format!(
            "{} is at {:.0}{}",
            reading.label,
            reading.value,
            metric.unit()
        ),
        body: format!("It has been high for {seconds} seconds.{top}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::DiskUse;
    use crate::sampler::Sampler;
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    use std::time::Duration;

    #[test]
    fn alerts_once_until_it_calms_down() {
        let mut watch = Watch::default();
        let mut told = |second: u64, value: f32| watch.step(second * 1000, value, 90.0, 30);
        assert!(!told(0, 95.0));
        assert!(!told(29, 95.0));
        assert!(told(30, 95.0));
        assert!(!told(60, 99.0));
        assert!(!told(61, 80.0));
        assert!(!told(63, 95.0));
        assert!(!told(100, 95.0));
        assert!(!told(101, 80.0));
        assert!(!told(112, 80.0));
        assert!(!told(113, 95.0));
        assert!(told(143, 95.0));
    }

    #[test]
    fn steady_growth_is_a_leak_and_a_jump_is_not() {
        let gb = 1_073_741_824.0;
        let run = |bytes: &dyn Fn(usize) -> f64| {
            let mut growth = Growth::default();
            (0..100)
                .filter_map(|i| growth.step(i as u64 * 60_000, bytes(i)))
                .count()
        };
        assert_eq!(run(&|i| gb + i as f64 * 0.02 * gb), 1);
        assert_eq!(run(&|_| gb), 0);
        assert_eq!(run(&|i| if i % 2 == 0 { 3.0 * gb } else { gb }), 0);
    }

    #[test]
    fn a_disk_rule_watches_each_disk_or_just_one() {
        let disk = |id: &str, busy| DiskUse {
            id: id.into(),
            name: "SSD".into(),
            letters: format!("{id}:"),
            size: 1,
            read: 0.0,
            write: 0.0,
            busy,
            ..Default::default()
        };
        let snapshot = Snapshot {
            totals: Totals {
                time_ms: 1000,
                disks: vec![disk("C", 99.0), disk("D", 98.0), disk("E", 1.0)],
                ..Default::default()
            },
            procs: vec![],
            helper: false,
        };
        let count = |device: Option<&str>| {
            let mut engine = Engine::default();
            engine.set(vec![Rule {
                id: "r".into(),
                on: true,
                kind: Kind::Alert {
                    metric: Metric::DiskBusy,
                    device: device.map(Into::into),
                    above: 90.0,
                    seconds: 0,
                },
            }]);
            engine.step(&snapshot, 1).len()
        };
        assert_eq!(count(None), 2);
        assert_eq!(count(Some("D")), 1);
        assert_eq!(count(Some("E")), 0);
    }

    #[test]
    fn rules_keep_their_saved_shape() {
        let text = r#"{"id":"a","on":true,"type":"cap","exe":"x.exe","name":"X","percent":10,"when":{"type":"running","exe":"g.exe","name":"G"}}"#;
        let rule: Rule = serde_json::from_str(text).unwrap();
        assert_eq!(serde_json::to_string(&rule).unwrap(), text);
    }

    #[test]
    fn a_cap_slows_a_busy_process_and_lets_go_again() {
        let folder = std::env::temp_dir().join(format!("vigil-cap-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let exe = folder.join("vigilcaptest.exe");
        std::fs::copy(r"C:\Windows\System32\cmd.exe", &exe).unwrap();
        let mut child = Command::new(&exe)
            .args(["/c", "for /L %i in (1,0,2) do @rem"])
            .creation_flags(0x0800_0000)
            .spawn()
            .unwrap();
        let mut sampler = Sampler::new();
        let mut engine = Engine::default();
        let mut measure = |engine: &mut Engine| {
            let mut cpu = 0.0;
            for i in 0..5 {
                std::thread::sleep(Duration::from_millis(400));
                let snapshot = sampler.sample(None).unwrap();
                engine.step(&snapshot, 1);
                if i > 1 {
                    cpu += snapshot
                        .procs
                        .iter()
                        .find(|p| p.pid == child.id())
                        .map_or(0.0, |p| p.cpu);
                }
            }
            cpu / 3.0
        };
        let rule = |on| Rule {
            id: "cap".into(),
            on,
            kind: Kind::Cap {
                exe: "vigilcaptest.exe".into(),
                name: "Test".into(),
                percent: 1,
                when: When::Always,
            },
        };
        let free = measure(&mut engine);
        engine.set(vec![rule(true)]);
        let capped = measure(&mut engine);
        let state = engine.states()["cap"].clone();
        engine.set(vec![rule(false)]);
        let again = measure(&mut engine);
        child.kill().unwrap();
        child.wait().unwrap();
        _ = std::fs::remove_dir_all(&folder);
        assert!(state.active, "{state:?}");
        assert!(capped < 1.5, "free {free} capped {capped} again {again}");
        assert!(
            free > 2.0 && again > 2.0,
            "free {free} capped {capped} again {again}"
        );
    }
}
