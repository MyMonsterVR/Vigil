#![windows_subsystem = "windows"]

use std::path::Path;
use std::time::{Duration, Instant};

use vigil_core::handle::Handle;
use vigil_core::taskmgr::{SHOW, SHOWN, event, open_real, real_wanted};
use vigil_core::wire::APP_EXE;
use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::Security::{
    DuplicateTokenEx, GetTokenInformation, SecurityImpersonation, TOKEN_ALL_ACCESS,
    TOKEN_DUPLICATE, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation, TokenPrimary,
};
use windows::Win32::System::Threading::{
    CREATE_PROCESS_LOGON_FLAGS, CreateProcessW, CreateProcessWithTokenW, GetCurrentProcess,
    OpenMutexW, OpenProcess, OpenProcessToken, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION,
    PROCESS_QUERY_LIMITED_INFORMATION, STARTUPINFOW, SYNCHRONIZATION_SYNCHRONIZE, SetEvent,
    WaitForMultipleObjects, WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, GetShellWindow, GetWindowThreadProcessId,
};
use windows::core::{HSTRING, PCWSTR, PWSTR, Result, w};

const RUNNING_ANSWER: u32 = 3000;
const START_LIMIT: u32 = 15_000;

fn main() {
    let arguments = std::env::args().skip(2).collect::<Vec<_>>().join(" ");
    if (real_wanted() || !show_vigil())
        && let Ok(opened) = open_real(&arguments)
        && !elevated()
    {
        opened.hold();
    }
}

fn show_vigil() -> bool {
    let (Ok(show), Ok(shown)) = (event(SHOW), event(SHOWN)) else {
        return false;
    };
    unsafe {
        _ = AllowSetForegroundWindow(ASFW_ANY);
        _ = WaitForSingleObject(shown.0, 0);
        if OpenMutexW(
            SYNCHRONIZATION_SYNCHRONIZE,
            false,
            w!("Local\\VigilRunning"),
        )
        .map(Handle)
        .is_ok()
        {
            _ = SetEvent(show.0);
            return WaitForSingleObject(shown.0, RUNNING_ANSWER) == WAIT_OBJECT_0;
        }
    }
    let Some(app) = std::env::current_exe()
        .ok()
        .and_then(|me| Some(me.parent()?.join(APP_EXE)))
        .filter(|app| app.is_file())
    else {
        return false;
    };
    let Ok(process) = start(&app) else {
        return false;
    };
    let begun = Instant::now();
    let waited = unsafe { WaitForMultipleObjects(&[shown.0, process.0], false, START_LIMIT) };
    if waited == WAIT_OBJECT_0 {
        return true;
    }
    let handed_over = waited.0 == 1 && begun.elapsed() < Duration::from_millis(START_LIMIT as u64);
    handed_over && unsafe { WaitForSingleObject(shown.0, RUNNING_ANSWER) } == WAIT_OBJECT_0
}

fn elevated() -> bool {
    let mut elevation = TOKEN_ELEVATION::default();
    let mut size = 0u32;
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return true;
        }
        let token = Handle(token);
        let known = GetTokenInformation(
            token.0,
            TokenElevation,
            Some((&raw mut elevation).cast()),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut size,
        )
        .is_ok();
        !known || elevation.TokenIsElevated != 0
    }
}

fn desktop_token() -> Result<Handle> {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(GetShellWindow(), Some(&mut pid));
        let process = Handle(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)?);
        let mut token = HANDLE::default();
        OpenProcessToken(process.0, TOKEN_DUPLICATE, &mut token)?;
        let token = Handle(token);
        let mut primary = HANDLE::default();
        DuplicateTokenEx(
            token.0,
            TOKEN_ALL_ACCESS,
            None,
            SecurityImpersonation,
            TokenPrimary,
            &mut primary,
        )?;
        Ok(Handle(primary))
    }
}

fn start(app: &Path) -> Result<Handle> {
    let image = HSTRING::from(app);
    let mut line: Vec<u16> = format!("\"{}\"", app.display())
        .encode_utf16()
        .chain([0])
        .collect();
    let startup = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut info = PROCESS_INFORMATION::default();
    unsafe {
        if elevated() {
            CreateProcessWithTokenW(
                desktop_token()?.0,
                CREATE_PROCESS_LOGON_FLAGS(0),
                &image,
                Some(PWSTR(line.as_mut_ptr())),
                PROCESS_CREATION_FLAGS(0),
                None,
                PCWSTR::null(),
                &startup,
                &mut info,
            )?;
        } else {
            CreateProcessW(
                &image,
                Some(PWSTR(line.as_mut_ptr())),
                None,
                None,
                false,
                PROCESS_CREATION_FLAGS(0),
                None,
                PCWSTR::null(),
                &startup,
                &mut info,
            )?;
        }
    }
    drop(Handle(info.hThread));
    Ok(Handle(info.hProcess))
}
