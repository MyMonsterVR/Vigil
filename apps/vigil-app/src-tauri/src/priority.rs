use std::collections::HashSet;
use std::time::Duration;

use vigil_core::ProcessReader;
use vigil_core::handle::Handle;
use windows::Win32::System::Threading::{
    GetCurrentProcess, HIGH_PRIORITY_CLASS, OpenProcess, PROCESS_SET_INFORMATION, SetPriorityClass,
};

const LOOKS: u32 = 60;
const PAUSE: Duration = Duration::from_millis(50);

fn raise_self() {
    unsafe { _ = SetPriorityClass(GetCurrentProcess(), HIGH_PRIORITY_CLASS) };
}

/// Like Task Manager, Vigil has to open while other programs use the whole processor. The window
/// is drawn by WebView2 processes, which do not inherit the priority.
pub fn raise() {
    raise_self();
    std::thread::spawn(|| {
        let mut reader = ProcessReader::default();
        let mut raised = HashSet::from([std::process::id()]);
        for _ in 0..LOOKS {
            raise_self();
            for process in reader.read().unwrap_or_default() {
                let pid = process.key.pid;
                if raised.contains(&process.parent_pid)
                    && process.exe.eq_ignore_ascii_case("msedgewebview2.exe")
                    && raised.insert(pid)
                {
                    unsafe {
                        if let Ok(target) = OpenProcess(PROCESS_SET_INFORMATION, false, pid) {
                            _ = SetPriorityClass(Handle(target).0, HIGH_PRIORITY_CLASS);
                        }
                    }
                }
            }
            std::thread::sleep(PAUSE);
        }
    });
}
