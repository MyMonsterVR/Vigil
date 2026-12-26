#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cpu;
mod registry;
mod server;
mod service;
mod taskmgr;
mod work;

use std::process::ExitCode;

fn main() -> ExitCode {
    let result = match std::env::args().nth(1).as_deref() {
        Some("install") => service::install(),
        Some("uninstall") => service::uninstall(),
        Some("stop") => service::stop(),
        Some("run") => service::run(),
        _ => Err("usage: vigil-helper install | uninstall | stop | run".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
