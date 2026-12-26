use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::time::Duration;

use windows::Win32::Foundation::{HLOCAL, LocalFree, WAIT_OBJECT_0};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::System::Diagnostics::Debug::{
    DebugActiveProcessStop, DebugSetProcessKillOnExit,
};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows::Win32::System::Threading::{
    CREATE_UNICODE_ENVIRONMENT, CreateEventW, CreateProcessW, DEBUG_ONLY_THIS_PROCESS,
    PROCESS_INFORMATION, STARTUPINFOW, SetEvent, WaitForSingleObject,
};
use windows::core::{HSTRING, PWSTR, Result, w};

use crate::handle::Handle;

pub const SHOW: &str = "Local\\VigilShow";
pub const SHOWN: &str = "Local\\VigilShown";
const REAL: &str = "Local\\VigilOpensTaskManager";
const RELAUNCH_LIMIT: u32 = 30_000;
const GRACE: Duration = Duration::from_secs(2);

/// Started without admin rights, Task Manager starts itself again as admin, which lands in the
/// launcher. While this is held, the launcher knows to let the real one through.
pub struct Opened {
    process: Handle,
    _real: Handle,
}

impl Opened {
    pub fn hold(self) {
        unsafe { WaitForSingleObject(self.process.0, RELAUNCH_LIMIT) };
        std::thread::sleep(GRACE);
    }
}

pub fn real_wanted() -> bool {
    event(REAL).is_ok_and(|real| unsafe { WaitForSingleObject(real.0, 0) } == WAIT_OBJECT_0)
}

pub fn event(name: &str) -> Result<Handle> {
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            w!("D:(A;;0x1f0003;;;IU)(A;;0x1f0003;;;SY)(A;;0x1f0003;;;BA)S:(ML;;NW;;;ME)"),
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )?;
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };
        let event = CreateEventW(Some(&attributes), false, false, &HSTRING::from(name));
        _ = LocalFree(Some(HLOCAL(descriptor.0)));
        event.map(Handle)
    }
}

fn system_folder() -> String {
    let mut path = [0u16; 260];
    let length = unsafe { GetSystemDirectoryW(Some(&mut path)) } as usize;
    OsString::from_wide(&path[..length])
        .to_string_lossy()
        .into_owned()
}

pub fn open_real(arguments: &str) -> Result<Opened> {
    let real = event(REAL)?;
    let image = format!("{}\\taskmgr.exe", system_folder());
    let mut line: Vec<u16> = format!("\"{image}\" {arguments}")
        .trim_end()
        .encode_utf16()
        .chain([0])
        .collect();
    let mut environment: Vec<u16> = Vec::new();
    for (key, value) in std::env::vars() {
        if !key.eq_ignore_ascii_case("__COMPAT_LAYER") {
            environment.extend(format!("{key}={value}").encode_utf16().chain([0]));
        }
    }
    environment.extend("__COMPAT_LAYER=RunAsInvoker".encode_utf16().chain([0, 0]));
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
            DEBUG_ONLY_THIS_PROCESS | CREATE_UNICODE_ENVIRONMENT,
            Some(environment.as_ptr().cast()),
            None,
            &startup,
            &mut info,
        )?;
        drop(Handle(info.hThread));
        let process = Handle(info.hProcess);
        _ = SetEvent(real.0);
        _ = DebugSetProcessKillOnExit(false);
        DebugActiveProcessStop(info.dwProcessId)?;
        Ok(Opened {
            process,
            _real: real,
        })
    }
}
