use std::error::Error;
use std::ffi::{OsStr, OsString};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use vigil_core::wire::SERVICE;
use windows_service::service::{
    ServiceAccess, ServiceAction, ServiceActionType, ServiceControl, ServiceControlAccept,
    ServiceErrorControl, ServiceExitCode, ServiceFailureActions, ServiceFailureResetPeriod,
    ServiceInfo, ServiceStartType, ServiceState, ServiceStatus, ServiceType,
};
use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};

use crate::{registry, server, taskmgr, work};

pub type Outcome = Result<(), Box<dyn Error>>;

windows_service::define_windows_service!(ffi_service_main, service_main);

pub fn home() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.to_path_buf())
}

fn in_program_files() -> bool {
    let Some(home) = home() else { return false };
    let home = home.to_string_lossy().to_ascii_lowercase();
    registry::text(
        r"SOFTWARE\Microsoft\Windows\CurrentVersion",
        "ProgramFilesDir",
    )
    .is_some_and(|root| home.starts_with(&format!("{}\\", root.to_ascii_lowercase())))
}

pub fn install() -> Outcome {
    if !in_program_files() {
        return Err("The helper runs as SYSTEM, so it only installs from Program Files.".into());
    }
    let manager = ServiceManager::local_computer(
        None::<&str>,
        ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE,
    )?;
    let info = ServiceInfo {
        name: SERVICE.into(),
        display_name: "Vigil admin helper".into(),
        service_type: ServiceType::OWN_PROCESS,
        start_type: ServiceStartType::AutoStart,
        error_control: ServiceErrorControl::Normal,
        executable_path: std::env::current_exe()?,
        launch_arguments: vec![OsString::from("run")],
        dependencies: vec![],
        account_name: None,
        account_password: None,
    };
    let access = ServiceAccess::CHANGE_CONFIG
        | ServiceAccess::START
        | ServiceAccess::STOP
        | ServiceAccess::QUERY_STATUS;
    let service = match manager.open_service(SERVICE, access) {
        Ok(service) => {
            service.change_config(&info)?;
            service
        }
        Err(_) => manager.create_service(&info, access)?,
    };
    service.set_description(
        "Lets Vigil end stuck programs and read disk and network use without a prompt each time.",
    )?;
    service.update_failure_actions(ServiceFailureActions {
        reset_period: ServiceFailureResetPeriod::After(Duration::from_secs(3600)),
        reboot_msg: None,
        command: None,
        actions: Some(vec![
            ServiceAction {
                action_type: ServiceActionType::Restart,
                delay: Duration::from_secs(2),
            };
            2
        ]),
    })?;
    wait_stopped(&service);
    service.start::<&OsStr>(&[])?;
    Ok(())
}

fn wait_stopped(service: &windows_service::service::Service) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(15) {
        match service.query_status() {
            Ok(status) if status.current_state == ServiceState::Stopped => return,
            Ok(status) if status.current_state == ServiceState::Running => _ = service.stop(),
            Ok(_) => {}
            Err(_) => return,
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

pub fn stop() -> Outcome {
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
    if let Ok(service) =
        manager.open_service(SERVICE, ServiceAccess::STOP | ServiceAccess::QUERY_STATUS)
    {
        wait_stopped(&service);
    }
    Ok(())
}

pub fn uninstall() -> Outcome {
    taskmgr::replace(false).map_err(|e| e.to_string())?;
    registry::remove_key(work::SETTINGS);
    stop()?;
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
    if let Ok(service) = manager.open_service(SERVICE, ServiceAccess::DELETE) {
        service.delete()?;
    }
    Ok(())
}

pub fn run() -> Outcome {
    windows_service::service_dispatcher::start(SERVICE, ffi_service_main)?;
    Ok(())
}

fn service_main(_: Vec<OsString>) {
    _ = serve();
}

fn serve() -> Outcome {
    let (stop, stopped) = mpsc::channel::<()>();
    let handle = service_control_handler::register(SERVICE, move |control| match control {
        ServiceControl::Stop | ServiceControl::Shutdown => {
            _ = stop.send(());
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
        _ => ServiceControlHandlerResult::NotImplemented,
    })?;
    let report = |state, accepted| {
        handle.set_service_status(ServiceStatus {
            service_type: ServiceType::OWN_PROCESS,
            current_state: state,
            controls_accepted: accepted,
            exit_code: ServiceExitCode::Win32(0),
            checkpoint: 0,
            wait_hint: Duration::from_secs(5),
            process_id: None,
        })
    };
    report(ServiceState::StartPending, ServiceControlAccept::empty())?;
    let work = work::Work::start();
    server::listen(work.clone())?;
    report(
        ServiceState::Running,
        ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN,
    )?;
    _ = stopped.recv();
    report(ServiceState::StopPending, ServiceControlAccept::empty())?;
    work.stop();
    report(ServiceState::Stopped, ServiceControlAccept::empty())?;
    Ok(())
}
