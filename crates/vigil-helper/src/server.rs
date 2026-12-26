use std::ffi::c_void;
use std::fs::File;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use vigil_core::handle::Handle;
use vigil_core::wire::{APP_EXE, PIPE, PIPE_ACCESS, Request, receive, send};
use windows::Win32::Foundation::{ERROR_PIPE_CONNECTED, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    EqualSid, GetTokenInformation, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES, TOKEN_GROUPS,
    TOKEN_QUERY, TokenGroups,
};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAGS_AND_ATTRIBUTES, PIPE_ACCESS_DUPLEX,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows::Win32::System::Threading::{
    OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::core::{Error, HSTRING, PWSTR, Result};

use crate::service::home;
use crate::work::{Session, Work};

const MAX_CLIENTS: usize = 16;

struct Security(PSECURITY_DESCRIPTOR);

unsafe impl Send for Security {}

impl Security {
    fn new() -> Result<Self> {
        let text = format!("D:P(A;;0x{PIPE_ACCESS:x};;;IU)(A;;GA;;;SY)(A;;GA;;;BA)");
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                &HSTRING::from(text),
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )?;
        }
        Ok(Self(descriptor))
    }

    fn pipe(&self, first: bool) -> Result<HANDLE> {
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.0.0,
            bInheritHandle: false.into(),
        };
        let extra = if first {
            FILE_FLAG_FIRST_PIPE_INSTANCE
        } else {
            FILE_FLAGS_AND_ATTRIBUTES(0)
        };
        let pipe = unsafe {
            CreateNamedPipeW(
                &HSTRING::from(PIPE),
                PIPE_ACCESS_DUPLEX | extra,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                256 * 1024,
                64 * 1024,
                0,
                Some(&attributes),
            )
        };
        if pipe.is_invalid() {
            return Err(Error::from_thread());
        }
        Ok(pipe)
    }
}

impl Drop for Security {
    fn drop(&mut self) {
        unsafe { _ = LocalFree(Some(HLOCAL(self.0.0))) };
    }
}

pub fn listen(work: Arc<Work>) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let security = Security::new()?;
    let first = security.pipe(true)?;
    let mut pipe = unsafe { File::from_raw_handle(first.0) };
    let clients = Arc::new(AtomicUsize::new(0));
    std::thread::Builder::new()
        .name("pipe".into())
        .spawn(move || {
            loop {
                let connected = match unsafe { ConnectNamedPipe(raw(&pipe), None) } {
                    Ok(()) => true,
                    Err(e) => e.code() == ERROR_PIPE_CONNECTED.to_hresult(),
                };
                let next = loop {
                    match security.pipe(false) {
                        Ok(next) => break unsafe { File::from_raw_handle(next.0) },
                        Err(_) => std::thread::sleep(std::time::Duration::from_secs(1)),
                    }
                };
                let client = std::mem::replace(&mut pipe, next);
                if !connected || clients.load(Ordering::Relaxed) >= MAX_CLIENTS {
                    continue;
                }
                clients.fetch_add(1, Ordering::Relaxed);
                let (work, count) = (work.clone(), clients.clone());
                let spawned = std::thread::Builder::new().spawn(move || {
                    if trusted(raw(&client)) {
                        talk(client, &work);
                    }
                    count.fetch_sub(1, Ordering::Relaxed);
                });
                if spawned.is_err() {
                    clients.fetch_sub(1, Ordering::Relaxed);
                }
            }
        })?;
    Ok(())
}

fn raw(pipe: &File) -> HANDLE {
    HANDLE(pipe.as_raw_handle())
}

fn talk(mut pipe: File, work: &Arc<Work>) {
    let mut session = Session::new(work.clone());
    while let Ok(request) = receive::<Request>(&mut pipe) {
        if send(&mut pipe, &session.answer(request)).is_err() {
            return;
        }
    }
}

fn trusted(pipe: HANDLE) -> bool {
    let mut pid = 0u32;
    if unsafe { GetNamedPipeClientProcessId(pipe, &mut pid) }.is_err() {
        return false;
    }
    let Ok(process) =
        (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }).map(Handle)
    else {
        return false;
    };
    is_our_app(process.0) && is_administrator(process.0).unwrap_or(false)
}

fn is_our_app(process: HANDLE) -> bool {
    let mut path = [0u16; 1024];
    let mut length = path.len() as u32;
    let read = unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut length,
        )
    };
    let Some(home) = home() else { return false };
    read.is_ok()
        && String::from_utf16_lossy(&path[..length as usize])
            .eq_ignore_ascii_case(&home.join(APP_EXE).to_string_lossy())
}

fn is_administrator(process: HANDLE) -> Result<bool> {
    let mut administrators: [u32; 4] = [0; 4];
    let sid = administrators.as_mut_ptr().cast::<u8>();
    unsafe {
        sid.copy_from_nonoverlapping([1, 2, 0, 0, 0, 0, 0, 5].as_ptr(), 8);
    }
    administrators[2] = 32;
    administrators[3] = 544;
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(process, TOKEN_QUERY, &mut token)?;
        let token = Handle(token);
        let mut size = 0u32;
        _ = GetTokenInformation(token.0, TokenGroups, None, 0, &mut size);
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        GetTokenInformation(
            token.0,
            TokenGroups,
            Some(buffer.as_mut_ptr().cast::<c_void>()),
            size,
            &mut size,
        )?;
        let groups = &*buffer.as_ptr().cast::<TOKEN_GROUPS>();
        let list = std::slice::from_raw_parts(groups.Groups.as_ptr(), groups.GroupCount as usize);
        let wanted = PSID(administrators.as_mut_ptr().cast());
        Ok(list.iter().any(|g| EqualSid(g.Sid, wanted).is_ok()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Threading::GetCurrentProcess;

    #[test]
    fn a_process_outside_the_install_folder_is_not_our_app() {
        assert!(!is_our_app(unsafe { GetCurrentProcess() }));
    }

    #[test]
    fn reads_group_membership() {
        assert!(is_administrator(unsafe { GetCurrentProcess() }).is_ok());
        assert!(Security::new().is_ok());
    }
}
