use serde::Serialize;

use crate::firmware::Hardware;

pub const HISTORY_LEN: usize = 120;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MachineInfo {
    pub cpu_name: String,
    pub logical_cpus: u32,
    pub mem_total: u64,
    pub base_mhz: u32,
    pub mem_installed: u64,
    pub virtualization: bool,
    /// Bytes of level 1, 2 and 3 cache.
    pub caches: [u64; 3],
    pub hardware: Hardware,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Totals {
    /// The disk, GPU and clock speed counters are still opening, so those values are missing.
    pub starting: bool,
    pub time_ms: u64,
    pub cpu: f32,
    pub cpu_mhz: u32,
    pub cpu_temp: Option<f32>,
    pub cpu_watts: Option<f32>,
    pub cores: Vec<f32>,
    pub gpu: f32,
    pub mem_used: u64,
    pub mem_cached: u64,
    pub mem_commit: u64,
    pub mem_commit_limit: u64,
    pub mem_kernel: u64,
    pub mem_paged_pool: u64,
    pub mem_non_paged_pool: u64,
    pub mem_available: u64,
    pub mem_modified: Option<u64>,
    pub mem_free: Option<u64>,
    pub mem_compressed: u64,
    pub handles: u32,
    pub disk_read: f64,
    pub disk_write: f64,
    pub disk_busy: f32,
    pub net_down: f64,
    pub net_up: f64,
    pub processes: u32,
    pub threads: u32,
    pub uptime_s: u64,
    pub gpus: Vec<GpuUse>,
    pub disks: Vec<DiskUse>,
    pub nets: Vec<NetUse>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineUse {
    pub name: String,
    pub usage: f32,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuUse {
    pub id: String,
    pub name: String,
    pub usage: f32,
    pub mem_used: u64,
    pub mem_total: u64,
    pub mem_reserved: u64,
    pub shared_used: u64,
    pub shared_total: u64,
    pub engines: Vec<EngineUse>,
    pub driver_version: Option<String>,
    pub driver_date: Option<String>,
    pub directx: Option<String>,
    pub location: Option<String>,
    pub temp: Option<f32>,
    pub hot_spot: Option<f32>,
    pub mem_temp: Option<f32>,
    pub watts: Option<f32>,
    pub fan_rpm: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskUse {
    pub id: String,
    pub name: String,
    pub letters: String,
    pub size: u64,
    pub read: f64,
    pub write: f64,
    pub busy: f32,
    pub response_ms: f64,
    pub temp: Option<f32>,
    pub kind: Option<String>,
    pub formatted: u64,
    pub free: u64,
    pub system: bool,
    pub page_file: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetUse {
    pub id: String,
    pub name: String,
    pub hardware: String,
    pub down: f64,
    pub up: f64,
    pub link_bps: u64,
    pub kind: Option<&'static str>,
    pub ipv4: Vec<String>,
    pub ipv6: Vec<String>,
    pub dns_name: Option<String>,
    pub wifi_name: Option<String>,
    pub wifi_bars: Option<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ProcKind {
    User,
    System,
    Protected,
    Critical,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcSample {
    pub id: String,
    pub group: String,
    pub pid: u32,
    pub name: String,
    pub exe: String,
    pub path: Option<String>,
    pub company: Option<String>,
    pub user: Option<String>,
    pub kind: ProcKind,
    pub service: bool,
    pub cpu: f32,
    pub gpu: f32,
    pub mem: u64,
    pub disk: f64,
    pub net: Option<f64>,
    pub threads: u32,
    pub started_ms: u64,
    pub has_window: bool,
    pub hung: bool,
    pub suspended: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub totals: Totals,
    pub procs: Vec<ProcSample>,
    pub helper: bool,
}
