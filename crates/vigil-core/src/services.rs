use std::collections::HashMap;

use serde::Serialize;
use windows::Win32::Foundation::{ERROR_MORE_DATA, WIN32_ERROR};
use windows::Win32::System::Services::{
    CloseServiceHandle, ENUM_SERVICE_STATUS_PROCESSW, EnumServicesStatusExW, OpenSCManagerW,
    OpenServiceW, QueryServiceConfig2W, QueryServiceStatusEx, SC_ACTION_REBOOT,
    SC_ENUM_PROCESS_INFO, SC_HANDLE, SC_MANAGER_CONNECT, SC_MANAGER_ENUMERATE_SERVICE,
    SC_STATUS_PROCESS_INFO, SERVICE_ACTIVE, SERVICE_CONFIG_FAILURE_ACTIONS,
    SERVICE_FAILURE_ACTIONSW, SERVICE_QUERY_CONFIG, SERVICE_QUERY_STATUS, SERVICE_RUNNING,
    SERVICE_START, SERVICE_STATUS_PROCESS, SERVICE_WIN32, StartServiceW,
};
use windows::core::HSTRING;

const REBOOTS_WINDOWS: &[&str] = &[
    "RpcSs",
    "RpcEptMapper",
    "DcomLaunch",
    "LSM",
    "PlugPlay",
    "Power",
    "BrokerInfrastructure",
    "SystemEventsBroker",
];

struct Scm(SC_HANDLE);

impl Drop for Scm {
    fn drop(&mut self) {
        unsafe { _ = CloseServiceHandle(self.0) };
    }
}

fn manager(access: u32) -> Option<Scm> {
    unsafe { OpenSCManagerW(None, None, access) }.ok().map(Scm)
}

#[derive(Debug, Clone)]
pub struct Service {
    pub name: String,
    pub display: String,
}

#[derive(Default)]
pub struct Services {
    by_pid: HashMap<u32, Vec<Service>>,
    reboots: HashMap<String, bool>,
}

impl Services {
    pub fn read() -> Self {
        let mut services = Self::default();
        services.refresh();
        services
    }

    pub fn refresh(&mut self) {
        self.by_pid = running();
    }

    pub fn of(&self, pid: u32) -> &[Service] {
        self.by_pid.get(&pid).map_or(&[], Vec::as_slice)
    }

    pub fn needed_by_windows(&mut self, pid: u32) -> bool {
        let Some(list) = self.by_pid.get(&pid) else {
            return false;
        };
        list.iter().any(|service| {
            *self
                .reboots
                .entry(service.name.clone())
                .or_insert_with(|| reboots_windows(&service.name))
        })
    }
}

fn reboots_windows(name: &str) -> bool {
    if REBOOTS_WINDOWS.iter().any(|n| n.eq_ignore_ascii_case(name)) {
        return true;
    }
    let Some(scm) = manager(SC_MANAGER_CONNECT) else {
        return false;
    };
    let Ok(service) =
        (unsafe { OpenServiceW(scm.0, &HSTRING::from(name), SERVICE_QUERY_CONFIG) }).map(Scm)
    else {
        return false;
    };
    let mut buffer = vec![0u64; 1024];
    let mut needed = 0u32;
    let bytes = unsafe {
        std::slice::from_raw_parts_mut(buffer.as_mut_ptr().cast::<u8>(), buffer.len() * 8)
    };
    unsafe {
        if QueryServiceConfig2W(
            service.0,
            SERVICE_CONFIG_FAILURE_ACTIONS,
            Some(bytes),
            &mut needed,
        )
        .is_err()
        {
            return false;
        }
        let actions = &*buffer.as_ptr().cast::<SERVICE_FAILURE_ACTIONSW>();
        if actions.lpsaActions.is_null() {
            return false;
        }
        std::slice::from_raw_parts(actions.lpsaActions, actions.cActions as usize)
            .first()
            .is_some_and(|a| a.Type == SC_ACTION_REBOOT)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ServiceState {
    Missing,
    Stopped,
    Running,
}

pub fn process_of(name: &str) -> Option<u32> {
    status_of(name).and_then(|(running, pid)| running.then_some(pid))
}

pub fn state_of(name: &str) -> ServiceState {
    match status_of(name) {
        None => ServiceState::Missing,
        Some((true, _)) => ServiceState::Running,
        Some((false, _)) => ServiceState::Stopped,
    }
}

fn status_of(name: &str) -> Option<(bool, u32)> {
    let scm = manager(SC_MANAGER_CONNECT)?;
    let mut buffer = [0u8; size_of::<SERVICE_STATUS_PROCESS>()];
    let mut needed = 0u32;
    unsafe {
        let service = Scm(OpenServiceW(scm.0, &HSTRING::from(name), SERVICE_QUERY_STATUS).ok()?);
        QueryServiceStatusEx(
            service.0,
            SC_STATUS_PROCESS_INFO,
            Some(&mut buffer),
            &mut needed,
        )
        .ok()?;
        let status = buffer
            .as_ptr()
            .cast::<SERVICE_STATUS_PROCESS>()
            .read_unaligned();
        Some((status.dwCurrentState == SERVICE_RUNNING, status.dwProcessId))
    }
}

pub fn start(name: &str) -> windows::core::Result<()> {
    unsafe {
        let scm = Scm(OpenSCManagerW(None, None, SC_MANAGER_CONNECT)?);
        let service = Scm(OpenServiceW(scm.0, &HSTRING::from(name), SERVICE_START)?);
        StartServiceW(service.0, None)
    }
}

fn running() -> HashMap<u32, Vec<Service>> {
    let mut out: HashMap<u32, Vec<Service>> = HashMap::new();
    let Some(scm) = manager(SC_MANAGER_ENUMERATE_SERVICE) else {
        return out;
    };
    let mut buffer = vec![0u64; 32 * 1024];
    let mut resume = 0u32;
    loop {
        let (mut needed, mut count) = (0u32, 0u32);
        let bytes = unsafe {
            std::slice::from_raw_parts_mut(buffer.as_mut_ptr().cast::<u8>(), buffer.len() * 8)
        };
        let result = unsafe {
            EnumServicesStatusExW(
                scm.0,
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32,
                SERVICE_ACTIVE,
                Some(bytes),
                &mut needed,
                &mut count,
                Some(&mut resume),
                None,
            )
        };
        let more = matches!(&result, Err(e) if WIN32_ERROR::from_error(e) == Some(ERROR_MORE_DATA));
        if result.is_err() && !more {
            break;
        }
        let items = unsafe {
            std::slice::from_raw_parts(
                buffer.as_ptr().cast::<ENUM_SERVICE_STATUS_PROCESSW>(),
                count as usize,
            )
        };
        for item in items {
            let (Ok(name), Ok(display)) = (unsafe {
                (
                    item.lpServiceName.to_string(),
                    item.lpDisplayName.to_string(),
                )
            }) else {
                continue;
            };
            out.entry(item.ServiceStatusProcess.dwProcessId)
                .or_default()
                .push(Service { name, display });
        }
        if !more || count == 0 {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rpc_host_is_needed_by_windows() {
        let mut services = Services::read();
        let pid = |services: &Services, name: &str| {
            *services
                .by_pid
                .iter()
                .find(|(_, list)| list.iter().any(|s| s.name == name))
                .unwrap()
                .0
        };
        let rpc = pid(&services, "RpcSs");
        assert!(services.needed_by_windows(rpc));
        let sound = pid(&services, "Audiosrv");
        assert!(!services.needed_by_windows(sound));
        assert!(!services.needed_by_windows(std::process::id()));
    }
}
