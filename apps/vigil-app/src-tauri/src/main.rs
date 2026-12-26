#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod desk;
mod priority;
mod quit;
mod sensors;
mod settings;
mod virustotal;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::Serialize;
use tauri::menu::{MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WindowEvent};
use tauri_plugin_notification::NotificationExt;
use vigil_core::handle::Handle;
use vigil_core::helper::Feed;
use vigil_core::history::History;
use vigil_core::rules::Engine;
use vigil_core::signature::Signature;
use vigil_core::{MachineInfo, Sampler, Snapshot, Totals, taskmgr};
use windows::Win32::System::Threading::{CreateMutexW, INFINITE, SetEvent, WaitForSingleObject};
use windows::core::w;

const INTERVAL: Duration = Duration::from_secs(1);
const FIRST: Duration = Duration::from_millis(150);
const STARTING: Duration = Duration::from_millis(300);

pub struct Live {
    pub sampler: Sampler,
    pub last: Option<Snapshot>,
}

pub type Shared = Arc<OnceLock<Mutex<Live>>>;

pub struct App {
    pub settings: Mutex<settings::Store>,
    pub history: Mutex<Option<History>>,
    pub rules: Mutex<Engine>,
    pub signatures: Mutex<HashMap<String, (desk::FileStamp, Signature)>>,
    pub icons: Mutex<HashMap<String, Option<String>>>,
    pub sensors: Mutex<Vec<sensors::Sensor>>,
    in_tray: AtomicBool,
    leaving: AtomicBool,
    shown: Option<Handle>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Bootstrap {
    info: MachineInfo,
    history: Vec<Totals>,
    snapshot: Option<Snapshot>,
}

#[tauri::command(async)]
fn bootstrap(live: State<'_, Shared>) -> Bootstrap {
    let live = live.wait().lock();
    Bootstrap {
        info: live.sampler.info().clone(),
        history: live.sampler.history().cloned().collect(),
        snapshot: live.last.clone(),
    }
}

#[tauri::command(async)]
fn process_history(live: State<'_, Shared>, id: String) -> Vec<f32> {
    live.wait().lock().sampler.process_history(&id)
}

#[tauri::command]
fn ready(handle: AppHandle, app: State<'_, App>) {
    if !app.in_tray.load(Ordering::Relaxed) {
        focus(&handle);
    }
}

fn first_reading() -> Live {
    let mut sampler = Sampler::new();
    std::thread::sleep(FIRST);
    let last = sampler.sample(None).ok();
    Live { sampler, last }
}

fn run_sampler(handle: AppHandle, live: Shared, first: JoinHandle<Live>) {
    let feed = Feed::start();
    let live = live.get_or_init(|| Mutex::new(first.join().unwrap_or_else(|_| first_reading())));
    let mut next = Instant::now() + STARTING;
    let mut starting = true;
    loop {
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
        let extra = feed.latest();
        let (result, info) = {
            let mut live = live.lock();
            let result = live.sampler.sample(extra.as_deref());
            if let Ok(snapshot) = &result {
                live.last = Some(snapshot.clone());
            }
            (result, live.sampler.info().clone())
        };
        match result {
            Ok(snapshot) => {
                starting = snapshot.totals.starting;
                if !starting {
                    work_through(&handle, &snapshot, &info);
                }
                if watching(&handle) {
                    _ = handle.emit("snapshot", snapshot);
                }
            }
            Err(error) => eprintln!("sample failed: {error}"),
        }
        next = (next + if starting { STARTING } else { INTERVAL }).max(Instant::now());
    }
}

fn work_through(handle: &AppHandle, snapshot: &Snapshot, info: &MachineInfo) {
    let mem_total = info.mem_total;
    let app = handle.state::<App>();
    sensors::update(
        &mut app.sensors.lock(),
        &snapshot.totals,
        info.cpu_name.trim(),
    );
    let notices = app.rules.lock().step(snapshot, mem_total);
    for notice in notices {
        _ = handle
            .notification()
            .builder()
            .title(&notice.title)
            .body(&notice.body)
            .show();
    }
    let keep = app.settings.lock().now.history;
    if let Some(history) = app.history.lock().as_mut().filter(|_| keep)
        && let Err(error) = history.add(snapshot)
    {
        eprintln!("history failed: {error}");
    }
    if let Some(tray) = handle.tray_by_id("main") {
        let used = snapshot.totals.mem_used as f64 / mem_total.max(1) as f64 * 100.0;
        _ = tray.set_tooltip(Some(format!(
            "Vigil\nCPU {:.0}%, memory {used:.0}%",
            snapshot.totals.cpu
        )));
    }
}

fn watching(handle: &AppHandle) -> bool {
    handle
        .get_webview_window("main")
        .is_some_and(|w| w.is_visible().unwrap_or(true) && !w.is_minimized().unwrap_or(false))
}

fn focus(handle: &AppHandle) {
    let app = handle.state::<App>();
    app.in_tray.store(false, Ordering::Relaxed);
    let was_watching = watching(handle);
    if let Some(window) = handle.get_webview_window("main") {
        _ = window.show();
        _ = window.unminimize();
        _ = window.set_focus();
        if let Some(shown) = &app.shown {
            unsafe { _ = SetEvent(shown.0) };
        }
    }
    if !was_watching {
        catch_up(handle.clone());
    }
}

fn catch_up(handle: AppHandle) {
    std::thread::spawn(move || {
        let live = handle.state::<Shared>().inner().clone();
        let last = live.get().and_then(|live| live.lock().last.clone());
        if let Some(last) = last {
            _ = handle.emit("snapshot", last);
        }
    });
}

fn listen_for_launcher(handle: AppHandle) {
    let Ok(show) = taskmgr::event(taskmgr::SHOW) else {
        return;
    };
    unsafe {
        if let Ok(running) = CreateMutexW(None, false, w!("Local\\VigilRunning")) {
            std::mem::forget(Handle(running));
        }
    }
    _ = std::thread::Builder::new()
        .name("launcher".into())
        .spawn(move || {
            let show = show;
            while unsafe { WaitForSingleObject(show.0, INFINITE) }.0 == 0 {
                let target = handle.clone();
                _ = handle.run_on_main_thread(move || focus(&target));
            }
        });
}

fn build_tray(handle: &AppHandle) -> tauri::Result<()> {
    let open = MenuItemBuilder::with_id("open", "Open Vigil").build(handle)?;
    let real = MenuItemBuilder::with_id("real", "Open Windows Task Manager").build(handle)?;
    let leave = MenuItemBuilder::with_id("leave", "Quit Vigil").build(handle)?;
    let menu = MenuBuilder::new(handle)
        .items(&[&open, &real])
        .separator()
        .item(&leave)
        .build()?;
    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip("Vigil")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|handle, event| match event.id().as_ref() {
            "open" => focus(handle),
            "real" => _ = desk::open_task_manager(),
            "leave" => {
                handle.state::<App>().leaving.store(true, Ordering::Relaxed);
                handle.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                focus(tray.app_handle());
            }
        });
    if let Some(icon) = handle.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(handle)?;
    Ok(())
}

fn setup(handle: &AppHandle, first: JoinHandle<Live>) -> Result<(), Box<dyn std::error::Error>> {
    let folder = desk::data_folder(handle)?;
    let settings = settings::Store::open(&folder);
    let mut history = History::open(&folder.join("history.db"))
        .inspect_err(|e| eprintln!("history is unavailable: {e}"))
        .ok();
    if let Some(history) = &mut history {
        history.keep(settings.now.history_days);
    }
    let mut rules = Engine::default();
    rules.set(settings.now.rules.clone());
    handle.manage(App {
        settings: Mutex::new(settings),
        history: Mutex::new(history),
        rules: Mutex::new(rules),
        signatures: Mutex::default(),
        icons: Mutex::default(),
        sensors: Mutex::default(),
        in_tray: AtomicBool::new(std::env::args().any(|a| a == "--tray")),
        leaving: AtomicBool::new(false),
        shown: taskmgr::event(taskmgr::SHOWN).ok(),
    });
    handle.manage(quit::Quits::default());
    let live: Shared = Shared::default();
    handle.manage(live.clone());
    build_tray(handle)?;
    listen_for_launcher(handle.clone());
    let sampler = handle.clone();
    std::thread::Builder::new()
        .name("sampler".into())
        .spawn(move || run_sampler(sampler, live, first))?;
    Ok(())
}

/// The helper trusts the installed Vigil, so other programs must not be able to steer its window
/// through WebView2's debugging and browser settings.
fn ignore_webview_overrides() {
    let installed =
        std::env::current_exe().is_ok_and(|exe| exe.with_file_name("vigil-helper.exe").exists());
    if !installed {
        return;
    }
    for (name, _) in std::env::vars_os() {
        if name
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("WEBVIEW2_")
        {
            unsafe { std::env::remove_var(name) };
        }
    }
}

fn main() {
    ignore_webview_overrides();
    priority::raise();
    let first = std::thread::spawn(first_reading);
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| focus(app)))
        .plugin(tauri_plugin_notification::init())
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(
                    tauri_plugin_window_state::StateFlags::all()
                        & !tauri_plugin_window_state::StateFlags::VISIBLE,
                )
                .build(),
        )
        .setup(|app| setup(app.handle(), first))
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let app = window.state::<App>();
                if app.settings.lock().now.keep_running && !app.leaving.load(Ordering::Relaxed) {
                    api.prevent_close();
                    _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            bootstrap,
            process_history,
            ready,
            quit::quit_process,
            quit::cancel_quit,
            quit::open_again,
            quit::suspend_process,
            quit::restart_services,
            desk::helper_state,
            desk::install_helper,
            desk::replace_task_manager,
            desk::cpu_temperature,
            desk::open_task_manager,
            desk::clear_cache,
            desk::stop_linux,
            desk::show_file,
            desk::icon,
            desk::signature_of,
            desk::virus_check,
            desk::open_link,
            desk::sensors,
            desk::history_range,
            desk::history_at,
            desk::clear_history,
            desk::rules,
            desk::save_rules,
            desk::startup_items,
            desk::startup_impact,
            desk::switch_startup,
            desk::settings,
            desk::change_setting,
        ])
        .build(tauri::generate_context!())
        .expect("failed to start Vigil")
        .run(|handle, event| {
            if let RunEvent::Exit = event {
                let app = handle.state::<App>();
                app.rules.lock().set(Vec::new());
                if let Some(history) = app.history.lock().as_mut() {
                    _ = history.flush();
                }
            }
        });
}
