use crate::ProcessIdentity;
use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, WAIT_TIMEOUT};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetProcessTimes, OpenProcess, TerminateProcess, WaitForSingleObject,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};

pub struct OwnedProcessHandle(HANDLE);

impl OwnedProcessHandle {
    pub fn open(pid: u32, access: u32) -> Option<Self> {
        if pid == 0 {
            return None;
        }
        let handle = unsafe { OpenProcess(access, 0, pid) };
        if handle.is_null() {
            None
        } else {
            Some(Self(handle))
        }
    }

    pub fn raw(&self) -> HANDLE {
        self.0
    }

    pub fn creation_time(&self) -> Option<u64> {
        creation_time_of(self.0)
    }

    pub fn is_running(&self) -> bool {
        unsafe { WaitForSingleObject(self.0, 0) == WAIT_TIMEOUT }
    }
}

impl Drop for OwnedProcessHandle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

fn filetime_to_u64(time: &FILETIME) -> u64 {
    ((time.dwHighDateTime as u64) << 32) | time.dwLowDateTime as u64
}

fn creation_time_of(handle: HANDLE) -> Option<u64> {
    let mut creation = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let mut exit = creation;
    let mut kernel = creation;
    let mut user = creation;
    let ok = unsafe { GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user) };
    if ok == 0 {
        None
    } else {
        Some(filetime_to_u64(&creation))
    }
}

pub fn current_process_identity() -> ProcessIdentity {
    let handle = unsafe { GetCurrentProcess() };
    ProcessIdentity {
        pid: std::process::id(),
        created_at: creation_time_of(handle).unwrap_or_default(),
    }
}

pub fn identity_of(pid: u32) -> Option<ProcessIdentity> {
    let handle = OwnedProcessHandle::open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
    Some(ProcessIdentity { pid, created_at: handle.creation_time()? })
}

pub fn open_verified(identity: &ProcessIdentity, extra_access: u32) -> Option<OwnedProcessHandle> {
    let handle = OwnedProcessHandle::open(
        identity.pid,
        PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | extra_access,
    )?;
    if handle.creation_time()? == identity.created_at && handle.is_running() {
        Some(handle)
    } else {
        None
    }
}

pub fn is_identity_alive(identity: &ProcessIdentity) -> bool {
    open_verified(identity, 0).is_some()
}

pub fn terminate_verified(identity: &ProcessIdentity) -> bool {
    match open_verified(identity, PROCESS_TERMINATE) {
        Some(handle) => unsafe { TerminateProcess(handle.raw(), 1) != 0 },
        None => false,
    }
}
