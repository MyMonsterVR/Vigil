use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use parking_lot::Mutex;
use serde::Serialize;
use tauri::State;
use tauri::ipc::Channel;
use vigil_core::actions::{self, Launch};
use vigil_core::guard::{Action, Refusal, Target};
use vigil_core::wire::{self, Request, Response};
use vigil_core::{ProcKey, ProcessReader};

const ASK_LIMIT: Duration = Duration::from_secs(4);

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Step {
    Ask,
    End,
    Admin,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Progress {
    Working,
    Done,
    NoAnswer,
    Denied,
    Failed,
    NoHelper,
}

#[derive(Debug, Clone, Serialize)]
pub struct Update {
    step: Step,
    progress: Progress,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase", tag = "result")]
pub enum Outcome {
    Closed { again: Option<String> },
    Cancelled,
    NeedsHelper,
    Refused { why: Refusal },
}

#[derive(Default)]
pub struct Quits {
    cancelled: Mutex<HashMap<String, Arc<AtomicBool>>>,
    closed: Mutex<Vec<(String, Launch)>>,
}

fn keys(ids: &[String]) -> Vec<ProcKey> {
    ids.iter().filter_map(|id| ProcKey::parse(id)).collect()
}

fn is_part_of(me: u32, key: ProcKey, parent: &HashMap<u32, (u32, bool)>) -> bool {
    let mut pid = key.pid;
    for _ in 0..16 {
        if pid == me {
            return true;
        }
        match parent.get(&pid) {
            Some((above, true)) => pid = *above,
            _ => return false,
        }
    }
    false
}

fn belongs_to_vigil(keys: &[ProcKey]) -> bool {
    let parents: HashMap<u32, (u32, bool)> = ProcessReader::default()
        .read()
        .unwrap_or_default()
        .iter()
        .map(|p| {
            let web = p.exe.eq_ignore_ascii_case("msedgewebview2.exe");
            (p.key.pid, (p.parent_pid, web))
        })
        .collect();
    let me = std::process::id();
    keys.iter().any(|key| is_part_of(me, *key, &parents))
}

fn blocked(keys: &[ProcKey], action: Action) -> Option<Refusal> {
    if belongs_to_vigil(keys) {
        return Some(Refusal::Own);
    }
    keys.iter()
        .filter_map(|key| Target::check(*key, action).err())
        .find(|why| {
            matches!(
                why,
                Refusal::Critical | Refusal::Protected | Refusal::WouldFreeze | Refusal::Own
            )
        })
}

fn quit(
    all: &[ProcKey],
    ask: bool,
    tell: &dyn Fn(Step, Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<(), Outcome> {
    if let Some(why) = blocked(all, Action::End) {
        return Err(Outcome::Refused { why });
    }
    let pids: HashSet<u32> = all.iter().map(|k| k.pid).collect();
    let mut left = actions::alive(all);
    if ask && actions::ask_to_close(&pids) > 0 {
        tell(Step::Ask, Progress::Working);
        left = actions::wait_gone(&left, ASK_LIMIT, cancelled);
        if cancelled() && !left.is_empty() {
            return Err(Outcome::Cancelled);
        }
        if left.is_empty() {
            tell(Step::Ask, Progress::Done);
            return Ok(());
        }
        tell(Step::Ask, Progress::NoAnswer);
    }
    tell(Step::End, Progress::Working);
    let mut failure = None;
    let mut denied = Vec::new();
    for key in left {
        match Target::check(key, Action::End).and_then(|t| t.end(2000)) {
            Ok(()) | Err(Refusal::Gone) => {}
            Err(Refusal::AccessDenied) => denied.push(key),
            Err(why) => failure = Some(why),
        }
    }
    denied = actions::alive(&denied);
    if denied.is_empty() {
        return match failure {
            None => {
                tell(Step::End, Progress::Done);
                Ok(())
            }
            Some(why) => {
                tell(Step::End, Progress::Failed);
                Err(Outcome::Refused { why })
            }
        };
    }
    tell(Step::End, Progress::Denied);
    if cancelled() {
        return Err(Outcome::Cancelled);
    }
    tell(Step::Admin, Progress::Working);
    if wire::Client::connect().is_err() {
        tell(Step::Admin, Progress::NoHelper);
        return Err(Outcome::NeedsHelper);
    }
    for key in denied {
        match wire::ask(&Request::End(key)) {
            Ok(_) | Err(Refusal::Gone) => {}
            Err(why) => failure = Some(why),
        }
    }
    match failure {
        None => {
            tell(Step::Admin, Progress::Done);
            Ok(())
        }
        Some(why) => {
            tell(Step::Admin, Progress::Failed);
            Err(Outcome::Refused { why })
        }
    }
}

#[tauri::command(async)]
pub fn quit_process(
    quits: State<'_, Quits>,
    ids: Vec<String>,
    ask: bool,
    updates: Channel<Update>,
) -> Outcome {
    let all = keys(&ids);
    let Some(job) = ids.first().cloned() else {
        return Outcome::Refused { why: Refusal::Gone };
    };
    let stop = Arc::new(AtomicBool::new(false));
    quits.cancelled.lock().insert(job.clone(), stop.clone());
    let launch = Launch::of(all[0]);
    let result = quit(
        &all,
        ask,
        &|step, progress| _ = updates.send(Update { step, progress }),
        &|| stop.load(Ordering::Relaxed),
    );
    quits.cancelled.lock().remove(&job);
    match result {
        Err(outcome) => outcome,
        Ok(()) => {
            let again = launch.map(|launch| {
                let mut closed = quits.closed.lock();
                if closed.len() >= 20 {
                    closed.remove(0);
                }
                closed.push((job.clone(), launch));
                job
            });
            Outcome::Closed { again }
        }
    }
}

#[tauri::command]
pub fn cancel_quit(quits: State<'_, Quits>, id: String) {
    if let Some(stop) = quits.cancelled.lock().get(&id) {
        stop.store(true, Ordering::Relaxed);
    }
}

#[tauri::command(async)]
pub fn open_again(quits: State<'_, Quits>, id: String) -> Result<(), Refusal> {
    let launch = {
        let mut closed = quits.closed.lock();
        let at = closed
            .iter()
            .position(|(key, _)| *key == id)
            .ok_or_else(|| Refusal::Failed("Vigil no longer knows how to start it".into()))?;
        closed.remove(at).1
    };
    launch.start()
}

#[tauri::command(async)]
pub fn suspend_process(ids: Vec<String>, on: bool) -> Result<(), Refusal> {
    let keys = keys(&ids);
    let action = if on { Action::Suspend } else { Action::Resume };
    if let Some(why) = blocked(&keys, action) {
        return Err(why);
    }
    for key in keys {
        let own =
            Target::check(key, action).and_then(|t| if on { t.suspend() } else { t.resume() });
        match own {
            Ok(()) | Err(Refusal::Gone) => {}
            Err(Refusal::AccessDenied) => {
                wire::ask(&if on {
                    Request::Suspend(key)
                } else {
                    Request::Resume(key)
                })?;
            }
            Err(why) => return Err(why),
        }
    }
    Ok(())
}

#[tauri::command(async)]
pub fn restart_services(id: String) -> Result<(), Refusal> {
    let key = ProcKey::parse(&id).ok_or(Refusal::Gone)?;
    match wire::ask(&Request::RestartServices(key))? {
        Response::Done => Ok(()),
        _ => Err(Refusal::Failed(
            "The admin helper gave an odd answer".into(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    fn key(pid: u32) -> ProcKey {
        ProcessReader::default()
            .read()
            .unwrap()
            .into_iter()
            .find(|p| p.key.pid == pid)
            .unwrap()
            .key
    }

    #[test]
    fn only_vigil_and_its_own_browser_are_off_limits() {
        let mut start = Command::new("ping.exe");
        start
            .args(["-n", "30", "127.0.0.1"])
            .creation_flags(0x0800_0000)
            .stdout(std::process::Stdio::null());
        let mut child = start.spawn().unwrap();
        assert!(quit(&[key(child.id())], false, &|_, _| {}, &|| false).is_ok());
        child.wait().unwrap();

        let me = key(std::process::id());
        assert!(matches!(
            quit(&[me], true, &|_, _| panic!("no steps"), &|| false),
            Err(Outcome::Refused { why: Refusal::Own })
        ));
        let at = |pid| ProcKey { pid, ..me };
        let tree = HashMap::from([(2, (1, true)), (3, (2, true)), (4, (1, false))]);
        assert!(is_part_of(1, at(3), &tree));
        assert!(!is_part_of(1, at(4), &tree));
    }

    #[test]
    fn a_critical_process_is_refused_before_anything_happens() {
        let list = ProcessReader::default().read().unwrap();
        let critical = list.iter().find(|p| p.exe == "csrss.exe").unwrap().key;
        let result = quit(&[critical], true, &|_, _| panic!("no steps"), &|| false);
        assert!(matches!(
            result,
            Err(Outcome::Refused {
                why: Refusal::Critical
            })
        ));
    }
}
