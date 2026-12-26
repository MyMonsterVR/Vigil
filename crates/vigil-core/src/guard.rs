use std::fmt;

use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{E_ACCESSDENIED, FILETIME, HANDLE, STILL_ACTIVE};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_ACCESS_RIGHTS,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SUSPEND_RESUME, PROCESS_SYNCHRONIZE,
    PROCESS_TERMINATE, TerminateProcess, WaitForSingleObject,
};

use crate::handle::Handle;
use crate::identity::{Access, is_kernel, is_windows_core};
use crate::processes::{ProcKey, native_image_path};
use crate::services::{Services, process_of};
use crate::wire::SERVICE;

const FREEZES_THE_SCREEN: &[&str] = &["dwm.exe", "logonui.exe", "fontdrvhost.exe", "sihost.exe"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "reason", content = "message")]
pub enum Refusal {
    Gone,
    Protected,
    Critical,
    WouldFreeze,
    Own,
    AccessDenied,
    Failed(String),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Gone => "It has already closed",
            Self::Protected => "Windows protects it",
            Self::Critical => "Ending it would crash Windows",
            Self::WouldFreeze => "Pausing it would freeze the screen",
            Self::Own => "It is part of Vigil",
            Self::AccessDenied => "Access denied",
            Self::Failed(message) => message,
        })
    }
}

impl From<windows::core::Error> for Refusal {
    fn from(error: windows::core::Error) -> Self {
        if error.code() == E_ACCESSDENIED {
            Self::AccessDenied
        } else {
            Self::Failed(error.message())
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    End,
    Suspend,
    Resume,
    Limit,
}

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtSuspendProcess(process: HANDLE) -> i32;
    fn NtResumeProcess(process: HANDLE) -> i32;
}

pub struct Target {
    key: ProcKey,
    _identity: Handle,
}

pub fn created(process: HANDLE) -> Option<i64> {
    let mut times = [FILETIME::default(); 4];
    let [created, exited, kernel, user] = &mut times;
    unsafe { GetProcessTimes(process, created, exited, kernel, user) }.ok()?;
    Some((times[0].dwHighDateTime as i64) << 32 | times[0].dwLowDateTime as i64)
}

fn exited(process: HANDLE) -> bool {
    let mut code = 0u32;
    unsafe { GetExitCodeProcess(process, &mut code) }.is_ok() && code != STILL_ACTIVE.0 as u32
}

fn file_name(path: &str) -> &str {
    path.rsplit('\\').next().unwrap_or(path)
}

impl Target {
    pub fn check(key: ProcKey, action: Action) -> Result<Self, Refusal> {
        if key.pid <= 4 {
            return Err(Refusal::Protected);
        }
        let path = native_image_path(key.pid);
        let exe = path.as_deref().map(file_name).unwrap_or_default();
        if is_kernel(key.pid, exe, path.as_deref()) {
            return Err(Refusal::Protected);
        }
        let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, key.pid) }
            .map_err(|e| match Refusal::from(e) {
                Refusal::AccessDenied if is_windows_core(exe, path.as_deref()) => Refusal::Critical,
                Refusal::AccessDenied => Refusal::AccessDenied,
                _ => Refusal::Gone,
            })?;
        let identity = Handle(raw);
        if created(identity.0) != Some(key.created) || exited(identity.0) {
            return Err(Refusal::Gone);
        }
        let access = Access::of_handle(identity.0);
        if access.critical
            || is_windows_core(exe, path.as_deref())
            || Services::read().needed_by_windows(key.pid)
        {
            return Err(Refusal::Critical);
        }
        if access.protected {
            return Err(Refusal::Protected);
        }
        if key.pid == std::process::id() || process_of(SERVICE) == Some(key.pid) {
            return Err(Refusal::Own);
        }
        if action == Action::Suspend
            && FREEZES_THE_SCREEN
                .iter()
                .any(|f| f.eq_ignore_ascii_case(exe))
        {
            return Err(Refusal::WouldFreeze);
        }
        Ok(Self {
            key,
            _identity: identity,
        })
    }

    pub fn open(&self, access: PROCESS_ACCESS_RIGHTS) -> Result<Handle, Refusal> {
        Ok(Handle(unsafe { OpenProcess(access, false, self.key.pid) }?))
    }

    pub fn end(&self, wait_ms: u32) -> Result<(), Refusal> {
        let process = self.open(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE)?;
        unsafe {
            TerminateProcess(process.0, 1)?;
            if WaitForSingleObject(process.0, wait_ms).0 != 0 {
                return Err(Refusal::Failed(
                    "Windows accepted it, but the process has not closed yet".into(),
                ));
            }
        }
        Ok(())
    }

    pub fn suspend(&self) -> Result<(), Refusal> {
        let process = self.open(PROCESS_SUSPEND_RESUME)?;
        nt(unsafe { NtSuspendProcess(process.0) })
    }

    pub fn resume(&self) -> Result<(), Refusal> {
        let process = self.open(PROCESS_SUSPEND_RESUME)?;
        nt(unsafe { NtResumeProcess(process.0) })
    }
}

fn nt(status: i32) -> Result<(), Refusal> {
    Ok(windows::Win32::Foundation::NTSTATUS(status).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::processes::ProcessReader;
    use std::os::windows::process::CommandExt;
    use std::process::{Child, Command};

    fn sleeper() -> Child {
        Command::new("ping.exe")
            .args(["-n", "60", "127.0.0.1"])
            .creation_flags(0x0800_0000)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap()
    }

    fn key(pid: u32) -> ProcKey {
        ProcessReader::default()
            .read()
            .unwrap()
            .into_iter()
            .find(|p| p.key.pid == pid)
            .unwrap()
            .key
    }

    fn refusal(name: &str, action: Action) -> Refusal {
        let list = ProcessReader::default().read().unwrap();
        let found = list
            .iter()
            .find(|p| p.exe.eq_ignore_ascii_case(name))
            .unwrap();
        Target::check(found.key, action).err().unwrap()
    }

    #[test]
    fn refuses_what_windows_needs() {
        for name in [
            "csrss.exe",
            "wininit.exe",
            "services.exe",
            "lsass.exe",
            "smss.exe",
        ] {
            assert_eq!(refusal(name, Action::End), Refusal::Critical, "{name}");
        }
        for name in ["System", "Registry"] {
            assert_eq!(refusal(name, Action::End), Refusal::Protected, "{name}");
        }
    }

    #[test]
    fn refuses_itself_and_reused_pids() {
        let me = key(std::process::id());
        assert_eq!(Target::check(me, Action::End).err(), Some(Refusal::Own));
        let stale = ProcKey {
            created: me.created - 1,
            ..me
        };
        assert_eq!(Target::check(stale, Action::End).err(), Some(Refusal::Gone));
    }

    #[test]
    fn suspends_resumes_and_ends_a_process() {
        let mut child = sleeper();
        let key = key(child.id());
        let suspended = || {
            ProcessReader::default()
                .read()
                .unwrap()
                .iter()
                .find(|p| p.key == key)
                .is_some_and(|p| p.suspended)
        };
        let target = Target::check(key, Action::Suspend).unwrap();
        target.suspend().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(suspended());
        target.resume().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(!suspended());
        target.end(3000).unwrap();
        assert!(child.try_wait().unwrap().is_some());
        drop(target);
        assert_eq!(Target::check(key, Action::End).err(), Some(Refusal::Gone));
    }
}
