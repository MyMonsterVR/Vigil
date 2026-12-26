use std::collections::HashSet;
use std::ffi::c_void;
use std::time::{Duration, Instant};

use windows::Wdk::System::Threading::{NtQueryInformationProcess, PROCESSINFOCLASS};
use windows::Win32::Foundation::{HWND, LPARAM, UNICODE_STRING, WPARAM};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Threading::{
    CREATE_BREAKAWAY_FROM_JOB, CREATE_DEFAULT_ERROR_MODE, CREATE_NEW_CONSOLE, CreateProcessW,
    OpenProcess, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW, STARTUPINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GetWindow, GetWindowThreadProcessId, IsWindowVisible, PostMessageW,
    WM_CLOSE,
};
use windows::core::{BOOL, HSTRING, PCWSTR, PWSTR};

use crate::guard::{Refusal, created};
use crate::handle::Handle;
use crate::processes::{ProcKey, ProcessReader};

const COMMAND_LINE: PROCESSINFOCLASS = PROCESSINFOCLASS(60);

fn main_windows(pids: &HashSet<u32>) -> Vec<HWND> {
    struct Found<'a> {
        pids: &'a HashSet<u32>,
        windows: Vec<HWND>,
    }
    unsafe extern "system" fn visit(window: HWND, state: LPARAM) -> BOOL {
        let state = unsafe { &mut *(state.0 as *mut Found) };
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(window, Some(&mut pid));
            if state.pids.contains(&pid)
                && IsWindowVisible(window).as_bool()
                && GetWindow(window, GW_OWNER).is_err()
            {
                state.windows.push(window);
            }
        }
        true.into()
    }
    let mut found = Found {
        pids,
        windows: Vec::new(),
    };
    unsafe { _ = EnumWindows(Some(visit), LPARAM(&raw mut found as isize)) };
    found.windows
}

pub fn ask_to_close(pids: &HashSet<u32>) -> usize {
    main_windows(pids)
        .into_iter()
        .filter(|w| unsafe { PostMessageW(Some(*w), WM_CLOSE, WPARAM(0), LPARAM(0)) }.is_ok())
        .count()
}

pub fn alive(keys: &[ProcKey]) -> Vec<ProcKey> {
    let running: HashSet<ProcKey> = ProcessReader::default()
        .read()
        .unwrap_or_default()
        .into_iter()
        .map(|p| p.key)
        .collect();
    keys.iter()
        .copied()
        .filter(|k| running.contains(k))
        .collect()
}

pub fn wait_gone(keys: &[ProcKey], limit: Duration, cancelled: impl Fn() -> bool) -> Vec<ProcKey> {
    let start = Instant::now();
    loop {
        let left = alive(keys);
        if left.is_empty() || start.elapsed() >= limit || cancelled() {
            return left;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[derive(Debug, Clone)]
pub struct Launch {
    command: String,
    image: String,
    app_id: Option<String>,
}

impl Launch {
    pub fn of(key: ProcKey) -> Option<Self> {
        let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, key.pid) }.ok()?;
        let process = Handle(raw);
        if created(process.0) != Some(key.created) {
            return None;
        }
        let mut path = vec![0u16; 32_768];
        let mut length = path.len() as u32;
        unsafe {
            QueryFullProcessImageNameW(
                process.0,
                PROCESS_NAME_WIN32,
                PWSTR(path.as_mut_ptr()),
                &mut length,
            )
        }
        .ok()?;
        let mut buffer = vec![0u64; 8 * 1024 + 64];
        let mut used = 0u32;
        let command = unsafe {
            NtQueryInformationProcess(
                process.0,
                COMMAND_LINE,
                buffer.as_mut_ptr().cast::<c_void>(),
                (buffer.len() * 8) as u32,
                &mut used,
            )
        }
        .ok()
        .ok()
        .and_then(|()| {
            let text = unsafe { &*buffer.as_ptr().cast::<UNICODE_STRING>() };
            (!text.Buffer.is_null() && text.Length > 0).then(|| {
                String::from_utf16_lossy(unsafe {
                    std::slice::from_raw_parts(text.Buffer.0, text.Length as usize / 2)
                })
            })
        });
        let mut app = [0u16; 512];
        let mut app_length = app.len() as u32;
        let packaged = unsafe {
            GetApplicationUserModelId(process.0, &mut app_length, Some(PWSTR(app.as_mut_ptr())))
        }
        .is_ok();
        let image = String::from_utf16_lossy(&path[..length as usize]);
        Some(Self {
            command: command.unwrap_or_else(|| format!("\"{image}\"")),
            image,
            app_id: packaged
                .then(|| String::from_utf16_lossy(&app[..(app_length as usize).saturating_sub(1)])),
        })
    }

    pub fn start(&self) -> Result<(), Refusal> {
        if let Some(id) = &self.app_id {
            return open(&format!("shell:AppsFolder\\{id}"));
        }
        let folder = self.image.rsplit_once('\\').map(|(folder, _)| folder);
        let base = CREATE_DEFAULT_ERROR_MODE | CREATE_NEW_CONSOLE;
        let started = spawn(
            &self.image,
            &self.command,
            folder,
            base | CREATE_BREAKAWAY_FROM_JOB,
        )
        .or_else(|_| spawn(&self.image, &self.command, folder, base));
        match started {
            Err(e) if e.code().0 as u32 & 0xffff == 740 => open(&self.image),
            other => Ok(other?),
        }
    }
}

fn spawn(
    image: &str,
    command: &str,
    folder: Option<&str>,
    flags: PROCESS_CREATION_FLAGS,
) -> windows::core::Result<()> {
    let mut line: Vec<u16> = command.encode_utf16().chain([0]).collect();
    let folder = folder.map(|f| HSTRING::from(format!("{f}\\")));
    let startup = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut info = PROCESS_INFORMATION::default();
    unsafe {
        CreateProcessW(
            &HSTRING::from(image),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            false,
            flags,
            None,
            folder
                .as_ref()
                .map_or(PCWSTR::null(), |f| PCWSTR(f.as_ptr())),
            &startup,
            &mut info,
        )?;
    }
    drop((Handle(info.hProcess), Handle(info.hThread)));
    Ok(())
}

pub fn open(target: &str) -> Result<(), Refusal> {
    open_with(target, "")
}

pub fn open_with(target: &str, arguments: &str) -> Result<(), Refusal> {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let result = unsafe {
        ShellExecuteW(
            None,
            PCWSTR::null(),
            &HSTRING::from(target),
            &HSTRING::from(arguments),
            None,
            SW_SHOWNORMAL,
        )
    };
    match result.0 as usize {
        code if code > 32 => Ok(()),
        5 => Err(Refusal::AccessDenied),
        _ => Err(Refusal::Failed(format!("Windows could not open {target}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    #[test]
    #[allow(clippy::zombie_processes)]
    fn remembers_the_command_line_and_starts_it_again() {
        let marker = std::env::temp_dir().join(format!("vigil-again-{}", std::process::id()));
        _ = std::fs::remove_file(&marker);
        let mut child = Command::new("powershell.exe")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command"])
            .arg(format!(
                "if (Test-Path '{0}') {{ Set-Content '{0}' again }} else {{ Set-Content '{0}' first; Start-Sleep 60 }}",
                marker.display()
            ))
            .creation_flags(0x0800_0000)
            .spawn()
            .unwrap();
        let read = |expected: &str| {
            for _ in 0..300 {
                if std::fs::read_to_string(&marker).is_ok_and(|t| t.trim() == expected) {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            false
        };
        assert!(read("first"));
        let key = ProcessReader::default()
            .read()
            .unwrap()
            .into_iter()
            .find(|p| p.key.pid == child.id())
            .unwrap()
            .key;
        let launch = Launch::of(key).unwrap();
        assert!(launch.command.contains("Start-Sleep 60"));
        assert_eq!(alive(&[key]), [key]);
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(wait_gone(&[key], Duration::from_secs(5), || false).is_empty());
        launch.start().unwrap();
        assert!(read("again"));
        _ = std::fs::remove_file(&marker);
    }
}
