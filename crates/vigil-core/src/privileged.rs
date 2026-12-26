use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use windows::Wdk::System::SystemInformation::{NtQuerySystemInformation, SYSTEM_INFORMATION_CLASS};
use windows::Win32::Foundation::{ERROR_SUCCESS, LUID, STATUS_INFO_LENGTH_MISMATCH, WIN32_ERROR};
use windows::Win32::Security::{
    AdjustTokenPrivileges, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED,
    TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES,
};
use windows::Win32::System::Diagnostics::Etw::{
    CONTROLTRACE_HANDLE, CloseTrace, ControlTraceW, EVENT_CONTROL_CODE_ENABLE_PROVIDER,
    EVENT_RECORD, EVENT_TRACE_CONTROL_STOP, EVENT_TRACE_LOGFILEW, EVENT_TRACE_PROPERTIES,
    EVENT_TRACE_REAL_TIME_MODE, EnableTraceEx2, OpenTraceW, PROCESS_TRACE_MODE_EVENT_RECORD,
    PROCESS_TRACE_MODE_REAL_TIME, ProcessTrace, StartTraceW, WNODE_FLAG_TRACED_GUID,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::{GUID, HSTRING, PCWSTR, PWSTR};

use crate::handle::Handle;
use crate::identity::{Access, account_name};
use crate::processes::{ProcKey, RawProcess};

const FULL_PROCESS_INFORMATION: SYSTEM_INFORMATION_CLASS = SYSTEM_INFORMATION_CLASS(148);
const EXTENDED_THREAD_SIZE: usize = 136;
const KERNEL_NETWORK: GUID = GUID::from_u128(0x7dd42a49_5329_4832_8dfd_43d979153a88);
const SESSION: &str = "VigilNetwork";

pub fn enable_privilege(name: &str) -> windows::core::Result<()> {
    unsafe {
        let mut raw = Default::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES, &mut raw)?;
        let token = Handle(raw);
        let mut luid = LUID::default();
        LookupPrivilegeValueW(PCWSTR::null(), &HSTRING::from(name), &mut luid)?;
        let wanted = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            Privileges: [LUID_AND_ATTRIBUTES {
                Luid: luid,
                Attributes: SE_PRIVILEGE_ENABLED,
            }],
        };
        AdjustTokenPrivileges(token.0, false, Some(&wanted), 0, None, None)?;
        windows::Win32::Foundation::GetLastError().ok()
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcUse {
    pub pid: u32,
    pub created: i64,
    pub disk: u64,
    pub net: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcOwner {
    pub pid: u32,
    pub created: i64,
    pub user: Option<String>,
    pub protected: bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Extension {
    bytes_read: u64,
    bytes_written: u64,
    operations: [u64; 3],
    context_switches: u64,
    flags: u32,
    user_sid_offset: u32,
}

pub struct DiskReader {
    buffer: Vec<u64>,
}

impl Default for DiskReader {
    fn default() -> Self {
        Self {
            buffer: vec![0; 256 * 1024],
        }
    }
}

impl DiskReader {
    pub fn read(&mut self) -> windows::core::Result<Vec<(ProcKey, u64)>> {
        let used = loop {
            let mut needed = 0u32;
            let capacity = self.buffer.len() * 8;
            let status = unsafe {
                NtQuerySystemInformation(
                    FULL_PROCESS_INFORMATION,
                    self.buffer.as_mut_ptr().cast(),
                    capacity as u32,
                    &mut needed,
                )
            };
            if status == STATUS_INFO_LENGTH_MISMATCH {
                let wanted = (needed as usize).max(capacity) + 512 * 1024;
                self.buffer.resize(wanted.div_ceil(8), 0);
                continue;
            }
            status.ok()?;
            break needed as usize;
        };
        let base = self.buffer.as_ptr().cast::<u8>();
        let mut out = Vec::with_capacity(512);
        let mut offset = 0usize;
        while offset + size_of::<RawProcess>() <= used {
            let raw = unsafe { base.add(offset).cast::<RawProcess>().read() };
            let at =
                offset + size_of::<RawProcess>() + raw.thread_count as usize * EXTENDED_THREAD_SIZE;
            if raw.pid != 0 && at + size_of::<Extension>() <= used {
                let extension = unsafe { base.add(at).cast::<Extension>().read_unaligned() };
                out.push((
                    ProcKey {
                        pid: raw.pid as u32,
                        created: raw.create_time,
                    },
                    extension.bytes_read.saturating_add(extension.bytes_written),
                ));
            }
            if raw.next_entry_offset == 0 {
                break;
            }
            offset += raw.next_entry_offset as usize;
        }
        Ok(out)
    }
}

pub fn owner(key: ProcKey) -> ProcOwner {
    let access = Access::of(key.pid);
    ProcOwner {
        pid: key.pid,
        created: key.created,
        user: access.sid.as_deref().and_then(account_name),
        protected: access.protected,
    }
}

type Moved = Arc<Mutex<HashMap<u32, u64>>>;

#[repr(C)]
struct SessionProperties {
    properties: EVENT_TRACE_PROPERTIES,
    name: [u16; 64],
}

impl SessionProperties {
    fn new() -> Self {
        let mut out = Self {
            properties: EVENT_TRACE_PROPERTIES::default(),
            name: [0; 64],
        };
        out.properties.Wnode.BufferSize = size_of::<Self>() as u32;
        out.properties.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
        out.properties.Wnode.ClientContext = 1;
        out.properties.BufferSize = 64;
        out.properties.MinimumBuffers = 8;
        out.properties.MaximumBuffers = 64;
        out.properties.FlushTimer = 1;
        out.properties.LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
        out.properties.LoggerNameOffset = std::mem::offset_of!(Self, name) as u32;
        out
    }
}

pub fn stop_network_session() {
    let mut properties = SessionProperties::new();
    unsafe {
        _ = ControlTraceW(
            CONTROLTRACE_HANDLE::default(),
            &HSTRING::from(SESSION),
            &raw mut properties.properties,
            EVENT_TRACE_CONTROL_STOP,
        );
    }
}

pub struct NetworkTrace {
    moved: Moved,
    reader: Option<std::thread::JoinHandle<()>>,
}

fn check(code: WIN32_ERROR) -> windows::core::Result<()> {
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(code.into())
    }
}

impl NetworkTrace {
    pub fn start() -> windows::core::Result<Self> {
        stop_network_session();
        let mut session = CONTROLTRACE_HANDLE::default();
        let mut properties = SessionProperties::new();
        let name = HSTRING::from(SESSION);
        check(unsafe { StartTraceW(&mut session, &name, &raw mut properties.properties) })?;
        let moved = Moved::default();
        let mut trace = Self {
            moved: moved.clone(),
            reader: None,
        };
        check(unsafe {
            EnableTraceEx2(
                session,
                &KERNEL_NETWORK,
                EVENT_CONTROL_CODE_ENABLE_PROVIDER.0,
                4,
                0x30,
                0,
                0,
                None,
            )
        })?;
        trace.reader = Some(
            std::thread::Builder::new()
                .name("network-trace".into())
                .spawn(move || read_events(moved))
                .map_err(windows::core::Error::from)?,
        );
        Ok(trace)
    }

    pub fn moved(&self) -> HashMap<u32, u64> {
        self.moved.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn forget(&self, keep: impl Fn(u32) -> bool) {
        self.moved
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|pid, _| keep(*pid));
    }
}

impl Drop for NetworkTrace {
    fn drop(&mut self) {
        stop_network_session();
        if let Some(reader) = self.reader.take() {
            _ = reader.join();
        }
    }
}

fn read_events(moved: Moved) {
    let mut name: Vec<u16> = SESSION.encode_utf16().chain([0]).collect();
    let mut file = EVENT_TRACE_LOGFILEW {
        LoggerName: PWSTR(name.as_mut_ptr()),
        Context: Arc::as_ptr(&moved).cast_mut().cast(),
        ..Default::default()
    };
    file.Anonymous1.ProcessTraceMode =
        PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
    file.Anonymous2.EventRecordCallback = Some(on_event);
    unsafe {
        let trace = OpenTraceW(&mut file);
        if trace.Value == u64::MAX {
            return;
        }
        _ = ProcessTrace(&[trace], None, None);
        _ = CloseTrace(trace);
    }
}

unsafe extern "system" fn on_event(record: *mut EVENT_RECORD) {
    let record = unsafe { &*record };
    if record.EventHeader.ProviderId != KERNEL_NETWORK || record.UserData.is_null() {
        return;
    }
    let data = unsafe {
        std::slice::from_raw_parts(record.UserData.cast::<u8>(), record.UserDataLength as usize)
    };
    if let Some((pid, bytes)) = traffic(record.EventHeader.EventDescriptor.Id, data) {
        let moved = unsafe { &*record.UserContext.cast::<Mutex<HashMap<u32, u64>>>() };
        *moved
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(pid)
            .or_default() += bytes as u64;
    }
}

fn traffic(event: u16, data: &[u8]) -> Option<(u32, u32)> {
    let word = |at: usize| Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
    let local = match event {
        10 | 11 | 42 | 43 => data.get(8)? == &127,
        26 | 27 | 58 | 59 => {
            let address = data.get(8..24)?;
            address[..15].iter().all(|b| *b == 0) && address[15] == 1
        }
        _ => return None,
    };
    if local {
        None
    } else {
        Some((word(0)?, word(4)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_real_traffic_and_skips_loopback() {
        let event = |address: [u8; 4]| {
            let mut data = Vec::new();
            data.extend(42u32.to_le_bytes());
            data.extend(1500u32.to_le_bytes());
            data.extend(address);
            data.extend([0; 12]);
            data
        };
        assert_eq!(traffic(10, &event([1, 1, 1, 1])), Some((42, 1500)));
        assert_eq!(traffic(11, &event([127, 0, 0, 1])), None);
        assert_eq!(traffic(12, &event([1, 1, 1, 1])), None);
        assert_eq!(traffic(10, &[0; 6]), None);
        let mut six = event([0, 0, 0, 0]);
        six.extend([0; 16]);
        assert_eq!(traffic(26, &six), Some((42, 1500)));
        six[23] = 1;
        assert_eq!(traffic(26, &six), None);
    }
}
