use serde::Serialize;
use spleef_supervisor_protocol::process::open_verified;
use spleef_supervisor_protocol::ProcessIdentity;
use std::path::Path;
use windows_sys::Win32::Foundation::{FILETIME, NO_ERROR};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, MIB_TCP6TABLE_OWNER_PID, MIB_TCPTABLE_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
};
use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};
use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::{
    GetProcessTimes, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryStatus {
    pub total_bytes: u64,
    pub available_bytes: u64,
}

pub fn memory_status() -> MemoryStatus {
    let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    if unsafe { GlobalMemoryStatusEx(&mut status) } == 0 {
        return MemoryStatus { total_bytes: 0, available_bytes: 0 };
    }
    MemoryStatus { total_bytes: status.ullTotalPhys, available_bytes: status.ullAvailPhys }
}

pub fn free_disk_space(path: &Path) -> Option<u64> {
    let mut probe = path.to_path_buf();
    while !probe.exists() {
        probe = probe.parent()?.to_path_buf();
    }
    let wide: Vec<u16> = probe.as_os_str().encode_wide_null();
    let mut available: u64 = 0;
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut available, std::ptr::null_mut(), std::ptr::null_mut()) };
    (ok != 0).then_some(available)
}

trait EncodeWideNull {
    fn encode_wide_null(&self) -> Vec<u16>;
}

impl EncodeWideNull for std::ffi::OsStr {
    fn encode_wide_null(&self) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        self.encode_wide().chain(std::iter::once(0)).collect()
    }
}

#[derive(Debug, Clone, Copy)]
pub struct CpuSample {
    pub process_time: u64,
    pub wall_time: std::time::Instant,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessUsage {
    pub working_set_bytes: u64,
    pub private_bytes: u64,
    pub cpu_percent: Option<f32>,
}

fn filetime(value: &FILETIME) -> u64 {
    ((value.dwHighDateTime as u64) << 32) | value.dwLowDateTime as u64
}

pub fn process_usage(identity: &ProcessIdentity, previous: &mut Option<CpuSample>) -> Option<ProcessUsage> {
    let handle = open_verified(identity, 0)?;
    let mut counters: PROCESS_MEMORY_COUNTERS_EX = unsafe { std::mem::zeroed() };
    counters.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    let memory_ok = unsafe {
        K32GetProcessMemoryInfo(handle.raw(), &mut counters as *mut _ as *mut _, counters.cb)
    };
    if memory_ok == 0 {
        return None;
    }
    let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut creation, mut exit, mut kernel, mut user) = (zero, zero, zero, zero);
    let times_ok = unsafe { GetProcessTimes(handle.raw(), &mut creation, &mut exit, &mut kernel, &mut user) };
    let now = std::time::Instant::now();
    let cpu_percent = if times_ok != 0 {
        let process_time = filetime(&kernel) + filetime(&user);
        let sample = CpuSample { process_time, wall_time: now };
        let percent = previous.and_then(|prior| {
            let wall = now.duration_since(prior.wall_time).as_nanos() as f64 / 100.0;
            if wall <= 0.0 {
                return None;
            }
            let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f64;
            let used = process_time.saturating_sub(prior.process_time) as f64;
            Some(((used / wall / cores) * 100.0).clamp(0.0, 100.0) as f32)
        });
        *previous = Some(sample);
        percent
    } else {
        None
    };
    Some(ProcessUsage {
        working_set_bytes: counters.WorkingSetSize as u64,
        private_bytes: counters.PrivateUsage as u64,
        cpu_percent,
    })
}

pub fn process_image_name(pid: u32) -> Option<String> {
    let handle = spleef_supervisor_protocol::process::OwnedProcessHandle::open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
    let mut buffer = vec![0u16; 1024];
    let mut length = buffer.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(handle.raw(), PROCESS_NAME_WIN32, buffer.as_mut_ptr(), &mut length) };
    if ok == 0 {
        return None;
    }
    let full = String::from_utf16_lossy(&buffer[..length as usize]);
    Some(full.rsplit('\\').next().unwrap_or(&full).to_owned())
}

pub fn tcp_listener_pid(port: u16) -> Option<u32> {
    listener_pid_ipv4(port).or_else(|| listener_pid_ipv6(port))
}

fn fetch_table(family: u32) -> Option<Vec<u8>> {
    let mut size: u32 = 0;
    unsafe {
        GetExtendedTcpTable(std::ptr::null_mut(), &mut size, 0, family, TCP_TABLE_OWNER_PID_LISTENER, 0);
    }
    for _ in 0..4 {
        let mut buffer = vec![0u8; size as usize + 1024];
        let mut length = buffer.len() as u32;
        let result = unsafe {
            GetExtendedTcpTable(buffer.as_mut_ptr() as *mut _, &mut length, 0, family, TCP_TABLE_OWNER_PID_LISTENER, 0)
        };
        if result == NO_ERROR {
            return Some(buffer);
        }
        size = length;
    }
    None
}

fn listener_pid_ipv4(port: u16) -> Option<u32> {
    let buffer = fetch_table(AF_INET as u32)?;
    let table = buffer.as_ptr() as *const MIB_TCPTABLE_OWNER_PID;
    let count = unsafe { (*table).dwNumEntries } as usize;
    let rows = unsafe { std::slice::from_raw_parts((*table).table.as_ptr(), count) };
    rows.iter()
        .find(|row| u16::from_be((row.dwLocalPort & 0xFFFF) as u16) == port)
        .map(|row| row.dwOwningPid)
}

fn listener_pid_ipv6(port: u16) -> Option<u32> {
    let buffer = fetch_table(AF_INET6 as u32)?;
    let table = buffer.as_ptr() as *const MIB_TCP6TABLE_OWNER_PID;
    let count = unsafe { (*table).dwNumEntries } as usize;
    let rows = unsafe { std::slice::from_raw_parts((*table).table.as_ptr(), count) };
    rows.iter()
        .find(|row| u16::from_be((row.dwLocalPort & 0xFFFF) as u16) == port)
        .map(|row| row.dwOwningPid)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PortOccupant {
    pub pid: Option<u32>,
    pub process_name: Option<String>,
}

pub fn port_occupant(port: u16) -> Option<PortOccupant> {
    if let Some(pid) = tcp_listener_pid(port) {
        return Some(PortOccupant { pid: Some(pid), process_name: process_image_name(pid) });
    }
    match std::net::TcpListener::bind(("0.0.0.0", port)) {
        Ok(listener) => {
            drop(listener);
            None
        }
        Err(_) => Some(PortOccupant { pid: None, process_name: None }),
    }
}

pub fn directory_size(path: &Path) -> u64 {
    let mut total = 0;
    let mut stack = vec![path.to_path_buf()];
    while let Some(directory) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&directory) else { continue };
        for entry in entries.flatten() {
            let Ok(metadata) = entry.metadata() else { continue };
            if metadata.is_dir() {
                stack.push(entry.path());
            } else {
                total += metadata.len();
            }
        }
    }
    total
}
