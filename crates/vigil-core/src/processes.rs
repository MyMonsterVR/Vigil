use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use windows::Wdk::System::SystemInformation::{NtQuerySystemInformation, SYSTEM_INFORMATION_CLASS};
use windows::Win32::Foundation::{STATUS_INFO_LENGTH_MISMATCH, UNICODE_STRING};
use windows::core::PWSTR;

const SYSTEM_PROCESS_INFORMATION_CLASS: SYSTEM_INFORMATION_CLASS = SYSTEM_INFORMATION_CLASS(5);
const SYSTEM_PROCESS_ID_INFORMATION_CLASS: SYSTEM_INFORMATION_CLASS = SYSTEM_INFORMATION_CLASS(88);
const THREAD_WAITING: u32 = 5;
const WAIT_REASON_SUSPENDED: u32 = 5;
const FILETIME_UNIX_OFFSET: i64 = 116_444_736_000_000_000;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct RawProcess {
    pub next_entry_offset: u32,
    pub thread_count: u32,
    pub working_set_private: i64,
    pub hard_fault_count: u32,
    pub thread_high_watermark: u32,
    pub cycle_time: u64,
    pub create_time: i64,
    pub user_time: i64,
    pub kernel_time: i64,
    pub image_name: UNICODE_STRING,
    pub base_priority: i32,
    pub pid: usize,
    pub parent_pid: usize,
    pub handle_count: u32,
    pub session_id: u32,
    pub unique_process_key: usize,
    pub peak_virtual_size: usize,
    pub virtual_size: usize,
    pub page_fault_count: u32,
    pub peak_working_set: usize,
    pub working_set: usize,
    pub quota_peak_paged: usize,
    pub quota_paged: usize,
    pub quota_peak_non_paged: usize,
    pub quota_non_paged: usize,
    pub pagefile_usage: usize,
    pub peak_pagefile_usage: usize,
    pub private_page_count: usize,
    pub read_ops: i64,
    pub write_ops: i64,
    pub other_ops: i64,
    pub read_bytes: i64,
    pub write_bytes: i64,
    pub other_bytes: i64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RawThread {
    times: [i64; 3],
    wait_time: u32,
    start_address: usize,
    client_id: [usize; 2],
    priority: i32,
    base_priority: i32,
    context_switches: u32,
    state: u32,
    wait_reason: u32,
}

const _: () = assert!(size_of::<RawProcess>() == 256);
const _: () = assert!(size_of::<RawThread>() == 80);

#[repr(C)]
struct ProcessIdInformation {
    pid: usize,
    image_name: UNICODE_STRING,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ProcKey {
    pub pid: u32,
    pub created: i64,
}

impl ProcKey {
    pub fn id(self) -> String {
        format!("{}-{}", self.pid, self.created)
    }

    pub fn parse(id: &str) -> Option<Self> {
        let (pid, created) = id.split_once('-')?;
        Some(Self {
            pid: pid.parse().ok()?,
            created: created.parse().ok()?,
        })
    }
}

#[derive(Debug, Clone)]
pub struct RawSample {
    pub key: ProcKey,
    pub parent_pid: u32,
    pub exe: String,
    pub cpu_time: i64,
    pub mem: u64,
    pub io_bytes: u64,
    pub threads: u32,
    pub suspended: bool,
}

impl RawSample {
    pub fn started_ms(&self) -> u64 {
        ((self.key.created - FILETIME_UNIX_OFFSET) / 10_000).max(0) as u64
    }
}

#[derive(Default)]
pub struct ProcessReader {
    buffer: Vec<u64>,
}

impl ProcessReader {
    pub fn read(&mut self) -> windows::core::Result<Vec<RawSample>> {
        if self.buffer.is_empty() {
            self.buffer.resize(128 * 1024, 0);
        }
        let used = loop {
            let mut needed = 0u32;
            let capacity = self.buffer.len() * 8;
            let status = unsafe {
                NtQuerySystemInformation(
                    SYSTEM_PROCESS_INFORMATION_CLASS,
                    self.buffer.as_mut_ptr().cast(),
                    capacity as u32,
                    &mut needed,
                )
            };
            if status == STATUS_INFO_LENGTH_MISMATCH {
                let wanted = (needed as usize).max(capacity) + 256 * 1024;
                self.buffer.resize(wanted.div_ceil(8), 0);
                continue;
            }
            status.ok()?;
            break needed as usize;
        };
        Ok(self.parse(used))
    }

    fn parse(&self, used: usize) -> Vec<RawSample> {
        let base = self.buffer.as_ptr().cast::<u8>();
        let mut out = Vec::with_capacity(512);
        let mut offset = 0usize;
        while offset + size_of::<RawProcess>() <= used {
            let raw = unsafe { base.add(offset).cast::<RawProcess>().read() };
            let threads_at = offset + size_of::<RawProcess>();
            let fits = threads_at + raw.thread_count as usize * size_of::<RawThread>() <= used;
            let suspended = raw.thread_count > 0
                && fits
                && (0..raw.thread_count as usize).all(|i| {
                    let thread = unsafe { base.add(threads_at).cast::<RawThread>().add(i).read() };
                    thread.state == THREAD_WAITING && thread.wait_reason == WAIT_REASON_SUSPENDED
                });
            if raw.pid != 0 {
                out.push(RawSample {
                    key: ProcKey {
                        pid: raw.pid as u32,
                        created: raw.create_time,
                    },
                    parent_pid: raw.parent_pid as u32,
                    exe: if raw.pid == 4 {
                        "System".into()
                    } else {
                        unicode(&raw.image_name)
                    },
                    cpu_time: raw.user_time + raw.kernel_time,
                    mem: raw.working_set_private.max(0) as u64,
                    io_bytes: (raw.read_bytes + raw.write_bytes).max(0) as u64,
                    threads: raw.thread_count,
                    suspended,
                });
            }
            if raw.next_entry_offset == 0 {
                break;
            }
            offset += raw.next_entry_offset as usize;
        }
        out
    }
}

fn unicode(value: &UNICODE_STRING) -> String {
    if value.Buffer.is_null() || value.Length == 0 {
        return String::new();
    }
    let slice = unsafe { std::slice::from_raw_parts(value.Buffer.0, value.Length as usize / 2) };
    String::from_utf16_lossy(slice)
}

pub fn native_image_path(pid: u32) -> Option<String> {
    let mut chars = vec![0u16; 32 * 1024 - 1];
    let mut info = ProcessIdInformation {
        pid: pid as usize,
        image_name: UNICODE_STRING {
            Length: 0,
            MaximumLength: (chars.len() * 2) as u16,
            Buffer: PWSTR(chars.as_mut_ptr()),
        },
    };
    let status = unsafe {
        NtQuerySystemInformation(
            SYSTEM_PROCESS_ID_INFORMATION_CLASS,
            (&raw mut info).cast(),
            size_of::<ProcessIdInformation>() as u32,
            std::ptr::null_mut(),
        )
    };
    status.ok().ok()?;
    Some(unicode(&info.image_name)).filter(|path| !path.is_empty())
}

const LAUNCHERS: &[&str] = &[
    "explorer.exe",
    "services.exe",
    "svchost.exe",
    "sihost.exe",
    "strider.exe",
    crate::wire::APP_EXE,
    "wisp.exe",
];

fn parent<'a>(by_pid: &HashMap<u32, &'a RawSample>, child: &RawSample) -> Option<&'a RawSample> {
    by_pid
        .get(&child.parent_pid)
        .copied()
        .filter(|p| p.key != child.key && p.key.created <= child.key.created)
}

fn is_one_of(names: &[&str], exe: &str) -> bool {
    names.iter().any(|n| n.eq_ignore_ascii_case(exe))
}

fn ships_with((path, maker): (&str, &str), (parent_path, parent_maker): (&str, &str)) -> bool {
    let path = path.to_lowercase();
    let parent_path = parent_path.to_lowercase();
    let Some((folder, _)) = parent_path.rsplit_once('\\') else {
        return false;
    };
    maker == parent_maker
        && !parent_path.contains(":\\windows\\")
        && path
            .strip_prefix(folder)
            .is_some_and(|rest| rest.starts_with('\\') && !rest.contains("\\steamapps\\"))
}

pub fn group_roots<'a>(
    samples: &[RawSample],
    has_window: &HashSet<u32>,
    program: impl Fn(ProcKey) -> Option<(&'a str, &'a str)>,
) -> HashMap<ProcKey, ProcKey> {
    let by_pid: HashMap<u32, &RawSample> = samples.iter().map(|s| (s.key.pid, s)).collect();
    let part_of = |child: &RawSample, above: &RawSample| {
        !is_one_of(LAUNCHERS, &above.exe)
            && !(has_window.contains(&child.key.pid) && has_window.contains(&above.key.pid))
            && matches!((program(child.key), program(above.key)), (Some(c), Some(a)) if ships_with(c, a))
    };
    let same_program = |sample: &RawSample| {
        let mut root = by_pid[&sample.key.pid];
        for _ in 0..64 {
            match parent(&by_pid, root) {
                Some(above)
                    if above.exe.eq_ignore_ascii_case(&root.exe) || part_of(root, above) =>
                {
                    root = above
                }
                _ => break,
            }
        }
        root
    };
    let roots: HashMap<ProcKey, &RawSample> =
        samples.iter().map(|s| (s.key, same_program(s))).collect();
    let apps: HashSet<ProcKey> = samples
        .iter()
        .filter(|s| has_window.contains(&s.key.pid))
        .map(|s| roots[&s.key].key)
        .collect();
    let app_above = |start: &RawSample| {
        let mut root = start;
        for _ in 0..64 {
            if apps.contains(&root.key) {
                return Some(root.key);
            }
            let above = parent(&by_pid, root)?;
            let own_browser = root.exe.eq_ignore_ascii_case("msedgewebview2.exe");
            if is_one_of(LAUNCHERS, &above.exe) && !own_browser {
                return None;
            }
            root = roots[&above.key];
        }
        None
    };
    samples
        .iter()
        .map(|s| {
            let root = roots[&s.key];
            (s.key, app_above(root).unwrap_or(root.key))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(pid: u32, parent_pid: u32, created: i64, exe: &str) -> RawSample {
        RawSample {
            key: ProcKey { pid, created },
            parent_pid,
            exe: exe.into(),
            cpu_time: 0,
            mem: 0,
            io_bytes: 0,
            threads: 1,
            suspended: false,
        }
    }

    #[test]
    fn children_with_same_exe_join_their_root() {
        let samples = [
            sample(10, 1, 100, "brave.exe"),
            sample(11, 10, 110, "brave.exe"),
            sample(12, 11, 120, "BRAVE.exe"),
            sample(13, 10, 130, "other.exe"),
        ];
        let roots = group_roots(&samples, &HashSet::new(), |_| None);
        assert_eq!(roots[&samples[2].key], samples[0].key);
        assert_eq!(roots[&samples[3].key], samples[3].key);
    }

    #[test]
    fn helpers_belong_to_the_app_with_a_window() {
        let samples = [
            sample(1, 0, 1, "explorer.exe"),
            sample(10, 1, 100, "steam.exe"),
            sample(11, 10, 110, "webhelper.exe"),
            sample(12, 11, 120, "webhelper.exe"),
            sample(13, 10, 130, "game.exe"),
            sample(14, 1, 140, "agent.exe"),
            sample(15, 14, 150, "worker.exe"),
        ];
        let roots = group_roots(&samples, &HashSet::from([1, 10, 13]), |_| None);
        let root = |i: usize| roots[&samples[i].key].pid;
        assert_eq!([root(2), root(3), root(4)], [10, 10, 13]);
        assert_eq!([root(5), root(6)], [14, 15]);
    }

    #[test]
    fn a_window_drawn_by_a_bundled_helper_counts_for_its_program() {
        let samples = [
            sample(10, 1, 100, "steam.exe"),
            sample(11, 10, 110, "webhelper.exe"),
            sample(12, 10, 120, "cs2.exe"),
            sample(13, 10, 130, "other.exe"),
        ];
        let program = |key: ProcKey| {
            Some(match key.pid {
                10 => ("C:\\Steam\\steam.exe", "Valve"),
                11 => ("c:\\steam\\bin\\webhelper.exe", "Valve"),
                12 => ("C:\\Steam\\steamapps\\common\\cs2.exe", "Valve"),
                _ => ("C:\\Steam\\other.exe", "Someone"),
            })
        };
        let roots = group_roots(&samples, &HashSet::from([11, 12, 13]), program);
        assert_eq!(
            samples.each_ref().map(|s| roots[&s.key].pid),
            [10, 10, 12, 13]
        );
        assert!(!ships_with(
            ("C:\\Windows\\System32\\notepad.exe", "Microsoft"),
            ("C:\\Windows\\System32\\cmd.exe", "Microsoft")
        ));
    }

    #[test]
    fn reused_parent_pid_does_not_group() {
        let samples = [sample(10, 1, 500, "a.exe"), sample(11, 10, 100, "a.exe")];
        assert_eq!(
            group_roots(&samples, &HashSet::new(), |_| None)[&samples[1].key],
            samples[1].key
        );
    }

    #[test]
    fn parent_cycle_terminates() {
        let samples = [sample(10, 11, 100, "a.exe"), sample(11, 10, 100, "a.exe")];
        assert_eq!(group_roots(&samples, &HashSet::new(), |_| None).len(), 2);
    }

    #[test]
    fn reads_this_process() {
        let list = ProcessReader::default().read().unwrap();
        let me = list
            .iter()
            .find(|s| s.key.pid == std::process::id())
            .unwrap();
        assert!(me.mem > 0 && me.threads > 0 && !me.suspended);
        assert!(me.exe.ends_with(".exe"));
        assert!(list.iter().any(|s| s.key.pid == 4 && s.exe == "System"));
        assert!(
            native_image_path(std::process::id())
                .unwrap()
                .starts_with("\\Device\\")
        );
    }
}
