use windows::Wdk::System::SystemInformation::{NtQuerySystemInformation, SYSTEM_INFORMATION_CLASS};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};
use windows::Win32::System::SystemInformation::{
    GetLogicalProcessorInformationEx, GetPhysicallyInstalledSystemMemory, GetTickCount64,
    RelationCache, SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX,
};
use windows::Win32::System::Threading::{
    ALL_PROCESSOR_GROUPS, GetActiveProcessorCount, GetSystemTimes, IsProcessorFeaturePresent,
    PF_VIRT_FIRMWARE_ENABLED,
};

use crate::registry;

const CPU_KEY: &str = "HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0";

#[derive(Clone, Copy, Default)]
pub struct CpuTimes {
    idle: u64,
    total: u64,
}

fn ticks(value: FILETIME) -> u64 {
    (value.dwHighDateTime as u64) << 32 | value.dwLowDateTime as u64
}

impl CpuTimes {
    pub fn read() -> Self {
        let (mut idle, mut kernel, mut user) = Default::default();
        if unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.is_err() {
            return Self::default();
        }
        Self {
            idle: ticks(idle),
            total: ticks(kernel) + ticks(user),
        }
    }

    pub fn total_since(self, before: Self) -> u64 {
        self.total.saturating_sub(before.total)
    }

    pub fn usage_since(self, before: Self) -> f32 {
        let total = self.total_since(before);
        if total == 0 {
            return 0.0;
        }
        let idle = self.idle.saturating_sub(before.idle).min(total);
        (total - idle) as f32 / total as f32 * 100.0
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RawCore {
    idle: i64,
    kernel: i64,
    user: i64,
    dpc: i64,
    interrupt: i64,
    interrupts: u32,
}

const PROCESSOR_PERFORMANCE: SYSTEM_INFORMATION_CLASS = SYSTEM_INFORMATION_CLASS(8);

pub fn cores() -> Vec<CpuTimes> {
    let mut raw = [RawCore::default(); 256];
    let mut used = 0u32;
    let status = unsafe {
        NtQuerySystemInformation(
            PROCESSOR_PERFORMANCE,
            raw.as_mut_ptr().cast(),
            size_of_val(&raw) as u32,
            &mut used,
        )
    };
    if status.is_err() {
        return Vec::new();
    }
    raw[..used as usize / size_of::<RawCore>()]
        .iter()
        .map(|core| CpuTimes {
            idle: core.idle as u64,
            total: (core.kernel + core.user) as u64,
        })
        .collect()
}

#[derive(Default, Clone, Copy)]
pub struct Memory {
    pub total: u64,
    pub used: u64,
    pub cached: u64,
    pub commit: u64,
    pub commit_limit: u64,
    pub kernel: u64,
    pub paged_pool: u64,
    pub non_paged_pool: u64,
    pub available: u64,
    pub handles: u32,
}

pub fn memory() -> Memory {
    let mut info = PERFORMANCE_INFORMATION::default();
    if unsafe { GetPerformanceInfo(&mut info, size_of::<PERFORMANCE_INFORMATION>() as u32) }
        .is_err()
    {
        return Memory::default();
    }
    let page = info.PageSize as u64;
    Memory {
        total: info.PhysicalTotal as u64 * page,
        used: (info.PhysicalTotal - info.PhysicalAvailable) as u64 * page,
        cached: info.SystemCache as u64 * page,
        commit: info.CommitTotal as u64 * page,
        commit_limit: info.CommitLimit as u64 * page,
        kernel: info.KernelTotal as u64 * page,
        paged_pool: info.KernelPaged as u64 * page,
        non_paged_pool: info.KernelNonpaged as u64 * page,
        available: info.PhysicalAvailable as u64 * page,
        handles: info.HandleCount,
    }
}

pub fn logical_cpus() -> u32 {
    unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) }.max(1)
}

pub fn uptime_s() -> u64 {
    unsafe { GetTickCount64() / 1000 }
}

pub fn cpu_name() -> String {
    registry::text(CPU_KEY, "ProcessorNameString").unwrap_or_else(|| "Processor".into())
}

pub fn base_mhz() -> u32 {
    registry::number(CPU_KEY, "~MHz").unwrap_or(0) as u32
}

pub fn installed_memory() -> u64 {
    let mut kilobytes = 0;
    _ = unsafe { GetPhysicallyInstalledSystemMemory(&mut kilobytes) };
    kilobytes * 1024
}

pub fn virtualization() -> bool {
    const HYPERVISOR_RUNNING: u32 = 1 << 31;
    unsafe { IsProcessorFeaturePresent(PF_VIRT_FIRMWARE_ENABLED) }.as_bool()
        || std::arch::x86_64::__cpuid(1).ecx & HYPERVISOR_RUNNING != 0
}

pub fn caches() -> [u64; 3] {
    let mut out = [0; 3];
    let mut size = 0u32;
    _ = unsafe { GetLogicalProcessorInformationEx(RelationCache, None, &mut size) };
    let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
    let start = buffer.as_mut_ptr().cast::<u8>();
    if unsafe { GetLogicalProcessorInformationEx(RelationCache, Some(start.cast()), &mut size) }
        .is_err()
    {
        return out;
    }
    let mut at = 0;
    while at < size as usize {
        let entry = unsafe {
            &*start
                .add(at)
                .cast::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX>()
        };
        let cache = unsafe { &entry.Anonymous.Cache };
        if let Some(total) = out.get_mut((cache.Level as usize).wrapping_sub(1)) {
            *total += cache.CacheSize as u64;
        }
        at += (entry.Size as usize).max(8);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usage_is_share_of_non_idle_time() {
        let before = CpuTimes {
            idle: 100,
            total: 200,
        };
        let after = CpuTimes {
            idle: 175,
            total: 300,
        };
        assert_eq!(after.usage_since(before), 25.0);
        assert_eq!(after.usage_since(after), 0.0);
    }
}
