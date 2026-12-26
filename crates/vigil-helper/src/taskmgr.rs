use vigil_core::guard::Refusal;
use vigil_core::wire::LAUNCHER_EXE;

use crate::registry;
use crate::service::home;

const KEY: &str =
    r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\taskmgr.exe";
const DEBUGGER: &str = "Debugger";
const PREVIOUS: &str = "VigilPrevious";

fn command() -> Option<String> {
    let launcher = home()?.join(LAUNCHER_EXE);
    launcher
        .is_file()
        .then(|| format!("\"{}\"", launcher.display()))
}

fn is_ours(value: &str) -> bool {
    value.to_ascii_lowercase().contains(LAUNCHER_EXE)
}

pub fn replaced() -> bool {
    registry::text(KEY, DEBUGGER).is_some_and(|v| is_ours(&v))
}

pub fn replace(on: bool) -> Result<(), Refusal> {
    let current = registry::text(KEY, DEBUGGER);
    if on {
        let command = command()
            .ok_or_else(|| Refusal::Failed("Part of Vigil is missing. Install it again.".into()))?;
        if let Some(other) = current.filter(|v| !is_ours(v)) {
            registry::set_text(KEY, PREVIOUS, &other)?;
        }
        registry::set_text(KEY, DEBUGGER, &command)?;
        return Ok(());
    }
    if !current.is_some_and(|v| is_ours(&v)) {
        return Ok(());
    }
    match registry::text(KEY, PREVIOUS) {
        Some(previous) => {
            registry::set_text(KEY, DEBUGGER, &previous)?;
            registry::remove(KEY, PREVIOUS)?;
        }
        None => registry::remove(KEY, DEBUGGER)?,
    }
    Ok(())
}
