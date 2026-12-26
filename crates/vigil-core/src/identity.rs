use std::collections::{HashMap, HashSet};
use std::ffi::c_void;

use windows::Win32::Foundation::{HANDLE, HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{DWM_CLOAKED_APP, DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Security::{
    GetTokenInformation, LookupAccountSidW, SID_NAME_USE, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, GetLogicalDrives, QueryDosDeviceW, VerQueryValueW,
};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetProcessInformation, IsProcessCritical, OpenProcess, OpenProcessToken,
    PROCESS_PROTECTION_LEVEL_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION, PROTECTION_LEVEL_NONE,
    ProcessProtectionLevelInfo,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, GW_OWNER, GWL_EXSTYLE, GetClassNameW, GetWindow, GetWindowLongPtrW,
    GetWindowTextLengthW, GetWindowThreadProcessId, IsHungAppWindow, IsWindowVisible,
    WINDOW_EX_STYLE, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};
use windows::core::{BOOL, HSTRING, PCWSTR, PWSTR, w};

use crate::handle::Handle;
use crate::model::ProcKind;
use crate::processes::native_image_path;

const CRITICAL: &[&str] = &[
    "csrss.exe",
    "smss.exe",
    "wininit.exe",
    "services.exe",
    "lsass.exe",
    "winlogon.exe",
];
const KERNEL: &[&str] = &[
    "System",
    "Registry",
    "Secure System",
    "Memory Compression",
    "MemCompression",
];

#[derive(Debug, Clone)]
pub struct Identity {
    pub name: String,
    pub path: Option<String>,
    pub company: Option<String>,
    pub user: Option<String>,
    pub kind: ProcKind,
}

#[derive(Clone, Default)]
pub struct FileInfo {
    pub description: Option<String>,
    pub company: Option<String>,
}

pub struct Resolver {
    drives: Vec<(String, String)>,
    files: HashMap<String, FileInfo>,
    current_sid: Option<Vec<u8>>,
}

impl Resolver {
    pub fn new() -> Self {
        Self {
            drives: drive_map(),
            files: HashMap::new(),
            current_sid: token_sid(unsafe { GetCurrentProcess() }),
        }
    }

    pub fn resolve(&mut self, pid: u32, exe: &str) -> Identity {
        let native = native_image_path(pid);
        if is_kernel(pid, exe, native.as_deref()) {
            return Identity {
                name: exe.into(),
                path: None,
                company: Some("Microsoft Corporation".into()),
                user: Some("SYSTEM".into()),
                kind: ProcKind::Protected,
            };
        }
        let path = native.map(|native| to_dos(&self.drives, &native));
        let file = path
            .as_deref()
            .map(|p| self.file_info(p))
            .unwrap_or_default();
        let access = Access::of(pid);
        let own = access.sid.is_some() && access.sid == self.current_sid;
        let known_critical = is_windows_core(exe, path.as_deref());
        let kind = if access.critical || known_critical {
            ProcKind::Critical
        } else if access.protected {
            ProcKind::Protected
        } else if own {
            ProcKind::User
        } else {
            ProcKind::System
        };
        Identity {
            name: file.description.unwrap_or_else(|| strip_exe(exe).into()),
            path,
            company: file.company,
            user: access.sid.as_deref().and_then(account_name),
            kind,
        }
    }

    fn file_info(&mut self, path: &str) -> FileInfo {
        if let Some(info) = self.files.get(path) {
            return info.clone();
        }
        let info = read_file_info(path);
        self.files.insert(path.into(), info.clone());
        info
    }
}

/// Processes that live inside the Windows kernel have no file, only a name. Any program can use
/// the same name, but it always has a full path.
pub fn is_kernel(pid: u32, exe: &str, native: Option<&str>) -> bool {
    KERNEL.contains(&exe) && (pid <= 4 || native.is_none_or(|p| !p.contains('\\')))
}

pub fn is_windows_core(exe: &str, path: Option<&str>) -> bool {
    CRITICAL.iter().any(|c| c.eq_ignore_ascii_case(exe)) && path.is_none_or(in_system_folder)
}

fn in_system_folder(path: &str) -> bool {
    let mut buffer = [0u16; 260];
    let length = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    let Some(system) = buffer.get(..length).filter(|s| !s.is_empty()) else {
        return true;
    };
    let path = if path.starts_with("\\Device\\") {
        to_dos(&drive_map(), path)
    } else {
        path.into()
    };
    path.rsplit_once('\\')
        .is_some_and(|(folder, _)| folder.eq_ignore_ascii_case(&String::from_utf16_lossy(system)))
}

fn strip_exe(exe: &str) -> &str {
    match exe.len().checked_sub(4) {
        Some(at)
            if at > 0 && exe.is_char_boundary(at) && exe[at..].eq_ignore_ascii_case(".exe") =>
        {
            &exe[..at]
        }
        _ => exe,
    }
}

#[derive(Default)]
pub struct Access {
    pub sid: Option<Vec<u8>>,
    pub critical: bool,
    pub protected: bool,
}

impl Access {
    pub fn of(pid: u32) -> Self {
        let Ok(raw) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
        else {
            return Self::default();
        };
        let handle = Handle(raw);
        Self::of_handle(handle.0)
    }

    pub fn of_handle(process: HANDLE) -> Self {
        let mut critical = BOOL(0);
        let mut level = PROCESS_PROTECTION_LEVEL_INFORMATION::default();
        let has_level = unsafe {
            _ = IsProcessCritical(process, &mut critical);
            GetProcessInformation(
                process,
                ProcessProtectionLevelInfo,
                (&raw mut level).cast(),
                size_of::<PROCESS_PROTECTION_LEVEL_INFORMATION>() as u32,
            )
        }
        .is_ok();
        Self {
            sid: token_sid(process),
            critical: critical.as_bool(),
            protected: has_level && level.ProtectionLevel != PROTECTION_LEVEL_NONE,
        }
    }
}

fn token_sid(process: HANDLE) -> Option<Vec<u8>> {
    let mut raw = HANDLE::default();
    unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut raw) }.ok()?;
    let token = Handle(raw);
    let mut buffer = [0u64; 32];
    let mut size = 0u32;
    unsafe {
        GetTokenInformation(
            token.0,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            size_of_val(&buffer) as u32,
            &mut size,
        )
    }
    .ok()?;
    let user = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() };
    let sid = user.User.Sid.0.cast::<u8>();
    let length = 8 + 4 * unsafe { *sid.add(1) } as usize;
    Some(unsafe { std::slice::from_raw_parts(sid, length) }.to_vec())
}

pub fn account_name(sid: &[u8]) -> Option<String> {
    let mut name = [0u16; 256];
    let mut domain = [0u16; 256];
    let (mut name_len, mut domain_len) = (256u32, 256u32);
    let mut usage = SID_NAME_USE::default();
    unsafe {
        LookupAccountSidW(
            PCWSTR::null(),
            windows::Win32::Security::PSID(sid.as_ptr() as *mut c_void),
            Some(PWSTR(name.as_mut_ptr())),
            &mut name_len,
            Some(PWSTR(domain.as_mut_ptr())),
            &mut domain_len,
            &mut usage,
        )
    }
    .ok()?;
    Some(String::from_utf16_lossy(&name[..name_len as usize]))
}

fn drive_map() -> Vec<(String, String)> {
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|bit| mask & (1 << bit) != 0)
        .filter_map(|bit| {
            let letter = format!("{}:", (b'A' + bit) as char);
            let mut target = [0u16; 512];
            let written = unsafe { QueryDosDeviceW(&HSTRING::from(&letter), Some(&mut target)) };
            (written > 0).then(|| {
                let end = target.iter().position(|c| *c == 0).unwrap_or(target.len());
                (String::from_utf16_lossy(&target[..end]), letter)
            })
        })
        .collect()
}

fn to_dos(drives: &[(String, String)], native: &str) -> String {
    drives
        .iter()
        .find_map(|(device, letter)| {
            let rest = native.strip_prefix(device.as_str())?;
            rest.starts_with('\\').then(|| format!("{letter}{rest}"))
        })
        .unwrap_or_else(|| native.into())
}

pub fn read_file_info(path: &str) -> FileInfo {
    let wide = HSTRING::from(path);
    let size = unsafe { GetFileVersionInfoSizeW(&wide, None) };
    if size == 0 {
        return FileInfo::default();
    }
    let mut block = vec![0u32; (size as usize).div_ceil(4)];
    if unsafe { GetFileVersionInfoW(&wide, None, size, block.as_mut_ptr().cast()) }.is_err() {
        return FileInfo::default();
    }
    let mut languages: Vec<(u16, u16)> = Vec::new();
    let mut pointer: *mut c_void = std::ptr::null_mut();
    let mut length = 0u32;
    let translation = HSTRING::from("\\VarFileInfo\\Translation");
    if unsafe {
        VerQueryValueW(
            block.as_ptr().cast(),
            &translation,
            &mut pointer,
            &mut length,
        )
    }
    .as_bool()
        && !pointer.is_null()
    {
        let pairs =
            unsafe { std::slice::from_raw_parts(pointer.cast::<[u16; 2]>(), length as usize / 4) };
        languages.extend(pairs.iter().map(|p| (p[0], p[1])));
    }
    languages.extend([(0x0409, 0x04B0), (0x0409, 0x04E4), (0, 0x04B0)]);
    let field = |key: &str| {
        languages.iter().find_map(|(language, page)| {
            let query = HSTRING::from(format!("\\StringFileInfo\\{language:04x}{page:04x}\\{key}"));
            let mut pointer: *mut c_void = std::ptr::null_mut();
            let mut length = 0u32;
            let found =
                unsafe { VerQueryValueW(block.as_ptr().cast(), &query, &mut pointer, &mut length) }
                    .as_bool();
            if !found || pointer.is_null() || length == 0 {
                return None;
            }
            let chars =
                unsafe { std::slice::from_raw_parts(pointer.cast::<u16>(), length as usize) };
            let end = chars.iter().position(|c| *c == 0).unwrap_or(chars.len());
            let text = String::from_utf16_lossy(&chars[..end]).trim().to_string();
            (!text.is_empty()).then_some(text)
        })
    };
    FileInfo {
        description: field("FileDescription"),
        company: field("CompanyName"),
    }
}

#[derive(Default, Debug)]
pub struct WindowState {
    pub visible: HashSet<u32>,
    pub hung: HashSet<u32>,
}

fn class_of(window: HWND) -> String {
    let mut name = [0u16; 128];
    let length = unsafe { GetClassNameW(window, &mut name) }.max(0) as usize;
    String::from_utf16_lossy(&name[..length])
}

fn app_of(window: HWND, pid: u32) -> Option<u32> {
    unsafe {
        if GetWindowTextLengthW(window) == 0 || GetWindow(window, GW_OWNER).is_ok() {
            return None;
        }
        let style = WINDOW_EX_STYLE(GetWindowLongPtrW(window, GWL_EXSTYLE) as u32);
        if !style.contains(WS_EX_APPWINDOW)
            && (style.contains(WS_EX_TOOLWINDOW) || style.contains(WS_EX_NOACTIVATE))
        {
            return None;
        }
        let mut cloaked = 0u32;
        _ = DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        );
        if cloaked & DWM_CLOAKED_APP != 0 {
            return None;
        }
        match class_of(window).as_str() {
            "Progman" => None,
            "Windows.UI.Core.CoreWindow" => None,
            "ApplicationFrameWindow" if cloaked != 0 => None,
            "ApplicationFrameWindow" => {
                let inner =
                    FindWindowExW(Some(window), None, w!("Windows.UI.Core.CoreWindow"), None)
                        .ok()?;
                let mut app = 0u32;
                GetWindowThreadProcessId(inner, Some(&mut app));
                Some(app)
            }
            _ => Some(pid),
        }
    }
}

pub fn windows_by_pid() -> WindowState {
    unsafe extern "system" fn visit(window: HWND, state: LPARAM) -> BOOL {
        let state = unsafe { &mut *(state.0 as *mut WindowState) };
        unsafe {
            if !IsWindowVisible(window).as_bool() {
                return true.into();
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(window, Some(&mut pid));
            if IsHungAppWindow(window).as_bool() {
                state.hung.insert(pid);
            }
            if let Some(app) = app_of(window, pid) {
                state.visible.insert(app);
            }
        }
        true.into()
    }
    let mut state = WindowState::default();
    unsafe { _ = EnumWindows(Some(visit), LPARAM(&raw mut state as isize)) };
    state
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_device_paths_without_prefix_mixups() {
        let drives = [
            ("\\Device\\HarddiskVolume1".to_string(), "D:".to_string()),
            ("\\Device\\HarddiskVolume12".to_string(), "C:".to_string()),
        ];
        assert_eq!(
            to_dos(&drives, "\\Device\\HarddiskVolume12\\a.exe"),
            "C:\\a.exe"
        );
        assert_eq!(
            to_dos(&drives, "\\Device\\Mup\\a.exe"),
            "\\Device\\Mup\\a.exe"
        );
    }

    #[test]
    fn strips_only_exe_suffix() {
        assert_eq!(strip_exe("a.EXE"), "a");
        assert_eq!(strip_exe("næ"), "næ");
        assert_eq!(strip_exe("vmmem"), "vmmem");
    }

    #[test]
    fn resolves_this_process_as_own() {
        let identity = Resolver::new().resolve(std::process::id(), "test.exe");
        assert_eq!(identity.kind, ProcKind::User);
        assert!(identity.path.unwrap().as_bytes()[1] == b':');
        assert!(identity.user.is_some());
    }

    #[test]
    fn never_offers_critical_processes_as_normal() {
        assert_eq!(
            Resolver::new().resolve(0, "csrss.exe").kind,
            ProcKind::Critical
        );
        assert!(!is_windows_core(
            "csrss.exe",
            Some("C:\\Users\\me\\csrss.exe")
        ));
        for path in [
            "C:\\Users\\me\\Windows\\System32\\csrss.exe",
            "\\Device\\Elsewhere\\Windows\\System32\\csrss.exe",
        ] {
            assert!(!is_windows_core("csrss.exe", Some(path)), "{path}");
        }
        assert!(is_windows_core(
            "csrss.exe",
            Some("C:\\Windows\\System32\\csrss.exe")
        ));
        assert!(is_kernel(200, "Registry", Some("Registry")));
        assert!(!is_kernel(200, "Registry", Some("\\Device\\X\\Registry")));
        assert_eq!(
            Resolver::new().resolve(4, "System").kind,
            ProcKind::Protected
        );
    }
}
