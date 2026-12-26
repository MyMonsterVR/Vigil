use std::os::windows::fs::MetadataExt;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;

use base64::prelude::{BASE64_STANDARD, Engine};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use vigil_core::actions::open_with;
use vigil_core::guard::Refusal;
use vigil_core::history::{Moment, Range};
use vigil_core::rules::{Rule, RuleState};
use vigil_core::services::{ServiceState, state_of};
use vigil_core::signature::{self, Signature};
use vigil_core::startup::{self, Entry, Impact, Item};
use vigil_core::wire::{self, Request, Response, SERVICE, Status};

use crate::sensors::Sensor;
use crate::settings::Settings;
use crate::virustotal::{self, Verdict};
use crate::{App, Shared};

const NO_WINDOW: u32 = 0x0800_0000;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HelperState {
    service: ServiceState,
    connected: bool,
    status: Option<Status>,
}

fn helper_now() -> HelperState {
    let client = wire::Client::connect().ok();
    HelperState {
        service: state_of(SERVICE),
        connected: client.is_some(),
        status: client.map(|c| c.status),
    }
}

#[tauri::command(async)]
pub fn helper_state() -> HelperState {
    helper_now()
}

#[tauri::command(async)]
pub fn install_helper() -> Result<HelperState, String> {
    let exe = beside("vigil-helper.exe")?;
    let code = elevated(&exe, "install")?;
    let state = helper_now();
    if code != 0 || state.service != ServiceState::Running {
        return Err(
            "Windows did not start the admin helper. Install Vigil again with its installer."
                .into(),
        );
    }
    Ok(state)
}

fn beside(name: &str) -> Result<PathBuf, String> {
    std::env::current_exe()
        .ok()
        .and_then(|me| Some(me.parent()?.join(name)))
        .filter(|p| p.is_file())
        .ok_or_else(|| "Part of Vigil is missing. Install it again.".to_string())
}

fn elevated(exe: &std::path::Path, arguments: &str) -> Result<u32, String> {
    use vigil_core::handle::Handle;
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
    use windows::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
    use windows::core::{HSTRING, PCWSTR, w};
    let file = HSTRING::from(exe);
    let arguments = HSTRING::from(arguments);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(arguments.as_ptr()),
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info) }
        .map_err(|_| "The admin prompt was cancelled.".to_string())?;
    let process = Handle(info.hProcess);
    let mut code = 1u32;
    unsafe {
        if WaitForSingleObject(process.0, 60_000).0 != 0 {
            return Err("The admin helper took too long to start.".into());
        }
        _ = GetExitCodeProcess(process.0, &mut code);
    }
    Ok(code)
}

fn status(request: &Request) -> Result<Status, Refusal> {
    match wire::ask(request)? {
        Response::Status(status) => Ok(status),
        _ => Err(Refusal::Failed(
            "The admin helper gave an odd answer".into(),
        )),
    }
}

#[tauri::command(async)]
pub fn replace_task_manager(on: bool) -> Result<Status, Refusal> {
    status(&Request::ReplaceTaskManager(on))
}

#[tauri::command(async)]
pub fn cpu_temperature(on: bool) -> Result<Status, Refusal> {
    status(&Request::CpuTemperature(on))
}

#[tauri::command(async)]
pub fn open_task_manager() -> Result<(), String> {
    let opened = vigil_core::taskmgr::open_real("").map_err(|e| e.message())?;
    std::thread::spawn(|| opened.hold());
    Ok(())
}

#[tauri::command(async)]
pub fn clear_cache() -> Result<(), Refusal> {
    wire::ask(&Request::ClearCache).map(|_| ())
}

#[tauri::command(async)]
pub fn stop_linux() -> Result<(), String> {
    let done = Command::new("wsl.exe")
        .arg("--shutdown")
        .creation_flags(NO_WINDOW)
        .status()
        .map_err(|e| e.to_string())?;
    done.success()
        .then_some(())
        .ok_or_else(|| "Windows could not shut Linux down.".into())
}

fn path_of(live: &Shared, id: &str) -> Option<String> {
    let live = live.wait().lock();
    live.last
        .as_ref()?
        .procs
        .iter()
        .find(|p| p.id == id)?
        .path
        .clone()
}

#[tauri::command(async)]
pub fn show_file(live: State<'_, Shared>, id: String) -> Result<(), String> {
    let path = path_of(&live, &id).ok_or("Vigil doesn't know where this file is.")?;
    if !std::path::Path::new(&path).is_file() {
        return Err("The file is no longer there.".into());
    }
    open_with("explorer.exe", &format!("/select,\"{path}\"")).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn icon(app: State<'_, App>, live: State<'_, Shared>, path: String) -> Option<String> {
    if let Some(known) = app.icons.lock().get(&path) {
        return known.clone();
    }
    let pid = {
        let live = live.wait().lock();
        live.last.as_ref().and_then(|s| {
            s.procs
                .iter()
                .find(|p| p.path.as_deref() == Some(path.as_str()))
                .map(|p| p.pid)
        })
    };
    let found = vigil_core::icons::of(&path, pid)
        .map(|png| format!("data:image/png;base64,{}", BASE64_STANDARD.encode(png)));
    app.icons.lock().insert(path, found.clone());
    found
}

pub type FileStamp = (u64, u64, u64);

fn file_stamp(path: &str) -> Option<FileStamp> {
    let data = std::fs::metadata(path).ok()?;
    Some((data.len(), data.creation_time(), data.last_write_time()))
}

#[tauri::command(async)]
pub fn signature_of(app: State<'_, App>, live: State<'_, Shared>, id: String) -> Signature {
    let Some(path) = path_of(&live, &id) else {
        return Signature::Unknown;
    };
    let Some(stamp) = file_stamp(&path) else {
        return signature::of(&path);
    };
    if let Some((known, found)) = app.signatures.lock().get(&path)
        && *known == stamp
    {
        return found.clone();
    }
    let found = signature::of(&path);
    app.signatures.lock().insert(path, (stamp, found.clone()));
    found
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase", tag = "how")]
pub enum Checked {
    Verdict { verdict: Verdict },
    NoKey { hash: String },
}

#[tauri::command(async)]
pub fn virus_check(
    app: State<'_, App>,
    live: State<'_, Shared>,
    id: String,
) -> Result<Checked, String> {
    let path = path_of(&live, &id).ok_or("Vigil can't find the file behind this process.")?;
    let hash = virustotal::fingerprint(&path)?;
    let key = app
        .settings
        .lock()
        .now
        .virus_total_key
        .as_deref()
        .and_then(virustotal::unseal);
    match key {
        None => Ok(Checked::NoKey { hash }),
        Some(key) => virustotal::look_up(&hash, &key).map(|verdict| Checked::Verdict { verdict }),
    }
}

#[tauri::command(async)]
pub fn open_link(link: String) -> Result<(), String> {
    let known = match link.as_str() {
        "pawnio" => "https://pawnio.eu/".to_string(),
        "virustotal-key" => "https://www.virustotal.com/gui/my-apikey".to_string(),
        hash if hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) => {
            virustotal::page(hash)
        }
        _ => return Err("Unknown link".into()),
    };
    vigil_core::actions::open(&known).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn sensors(app: State<'_, App>) -> Vec<Sensor> {
    app.sensors.lock().clone()
}

#[tauri::command(async)]
pub fn history_range(
    app: State<'_, App>,
    from: u64,
    to: u64,
    points: usize,
) -> Result<Option<Range>, String> {
    let history = app.history.lock();
    history
        .as_ref()
        .map(|h| h.range(from, to, points))
        .transpose()
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn history_at(app: State<'_, App>, time: u64) -> Result<Option<Moment>, String> {
    let history = app.history.lock();
    history
        .as_ref()
        .map_or(Ok(None), |h| h.at(time))
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn clear_history(app: State<'_, App>) -> Result<(), String> {
    match app.history.lock().as_mut() {
        Some(history) => history.clear().map_err(|e| e.to_string()),
        None => Ok(()),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleView {
    rule: Rule,
    state: RuleState,
}

fn rules_now(app: &App) -> Vec<RuleView> {
    let engine = app.rules.lock();
    app.settings
        .lock()
        .now
        .rules
        .iter()
        .map(|rule| RuleView {
            state: engine.states().get(&rule.id).cloned().unwrap_or_default(),
            rule: rule.clone(),
        })
        .collect()
}

#[tauri::command(async)]
pub fn rules(app: State<'_, App>) -> Vec<RuleView> {
    rules_now(&app)
}

#[tauri::command(async)]
pub fn save_rules(app: State<'_, App>, rules: Vec<Rule>) -> Result<Vec<RuleView>, String> {
    app.settings.lock().change(|s| s.rules = rules.clone())?;
    app.rules.lock().set(rules);
    Ok(rules_now(&app))
}

#[tauri::command(async)]
pub fn startup_items() -> Vec<Item> {
    startup::list()
}

#[tauri::command(async)]
pub fn startup_impact() -> Vec<Impact> {
    match wire::ask(&Request::StartupImpact) {
        Ok(Response::Impact(list)) => list,
        _ => Vec::new(),
    }
}

#[tauri::command(async)]
pub fn switch_startup(entry: Entry, on: bool) -> Result<(), Refusal> {
    if entry.place.needs_helper() {
        return wire::ask(&Request::SwitchStartup { entry, on }).map(|_| ());
    }
    if !startup::exists(&entry) {
        return Err(Refusal::Failed(
            "That startup entry no longer exists".into(),
        ));
    }
    Ok(startup::switch(&entry, on)?)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    keep_running: bool,
    start_with_windows: bool,
    history: bool,
    history_days: u32,
    virus_total_key: bool,
    version: String,
}

fn settings_now(handle: &AppHandle, app: &App) -> SettingsView {
    let Settings {
        keep_running,
        history,
        history_days,
        virus_total_key,
        ..
    } = app.settings.lock().now.clone();
    SettingsView {
        keep_running,
        start_with_windows: startup::starts_with_windows(),
        history,
        history_days,
        virus_total_key: virus_total_key.is_some(),
        version: handle.package_info().version.to_string(),
    }
}

#[tauri::command(async)]
pub fn settings(handle: AppHandle, app: State<'_, App>) -> SettingsView {
    settings_now(&handle, &app)
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", tag = "what", content = "value")]
pub enum Change {
    KeepRunning(bool),
    StartWithWindows(bool),
    History(bool),
    HistoryDays(u32),
    VirusTotalKey(String),
}

#[tauri::command(async)]
pub fn change_setting(
    handle: AppHandle,
    app: State<'_, App>,
    change: Change,
) -> Result<SettingsView, String> {
    match change {
        Change::KeepRunning(on) => app.settings.lock().change(|s| s.keep_running = on)?,
        Change::StartWithWindows(on) => {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            startup::start_with_windows(&exe, on).map_err(|e| e.message())?;
        }
        Change::History(on) => app.settings.lock().change(|s| s.history = on)?,
        Change::HistoryDays(days) => {
            let days = days.clamp(1, 90);
            app.settings.lock().change(|s| s.history_days = days)?;
            if let Some(history) = app.history.lock().as_mut() {
                history.keep(days);
            }
        }
        Change::VirusTotalKey(key) => {
            let key = key.trim();
            let sealed = if key.is_empty() {
                None
            } else if key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit()) {
                Some(virustotal::seal(key).ok_or("Windows could not protect the key.")?)
            } else {
                return Err("A VirusTotal key is 64 letters and digits.".into());
            };
            app.settings.lock().change(|s| s.virus_total_key = sealed)?;
        }
    }
    Ok(settings_now(&handle, &app))
}

pub fn data_folder(handle: &AppHandle) -> tauri::Result<PathBuf> {
    let folder = handle.path().app_local_data_dir()?;
    std::fs::create_dir_all(&folder)?;
    Ok(folder)
}
