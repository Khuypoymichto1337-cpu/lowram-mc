//! Native Win32 Job Object & process memory polling (compiled only on Windows).

#![cfg(windows)]
#![allow(unsafe_code)]

use crate::job::JobObjectPolicy;
use lowram_core::MemorySample;
use std::io;
use std::mem::size_of;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_JOB_MEMORY,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
};
use windows_sys::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX,
};
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

/// RAII wrapper around a Win32 Job Object handle.
pub struct JobHandle(HANDLE);

impl JobHandle {
    /// Create a Job Object configured from `policy`.
    pub fn create(policy: &JobObjectPolicy) -> io::Result<Self> {
        let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }

        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        let mut flags = 0u32;
        if policy.kill_on_job_close {
            flags |= JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        }
        if let Some(limit_bytes) = policy.job_memory_limit_bytes {
            flags |= JOB_OBJECT_LIMIT_JOB_MEMORY;
            info.JobMemoryLimit = limit_bytes as usize;
        }
        info.BasicLimitInformation.LimitFlags = flags;

        let ok = unsafe {
            SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        if ok == 0 {
            let err = io::Error::last_os_error();
            unsafe { CloseHandle(handle) };
            return Err(err);
        }

        Ok(Self(handle))
    }

    /// Attach a running process by PID to this Job Object.
    pub fn assign_pid(&self, pid: u32) -> io::Result<()> {
        let proc_handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if proc_handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let ok = unsafe { AssignProcessToJobObject(self.0, proc_handle) };
        let err = if ok == 0 {
            Some(io::Error::last_os_error())
        } else {
            None
        };
        unsafe { CloseHandle(proc_handle) };
        match err {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    /// Query peak memory committed across all processes inside the Job Object (in MB).
    pub fn peak_job_memory_mb(&self) -> io::Result<u32> {
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        let mut ret_len = 0u32;
        let ok = unsafe {
            QueryInformationJobObject(
                self.0,
                JobObjectExtendedLimitInformation,
                &mut info as *mut _ as *mut _,
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                &mut ret_len,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok((info.PeakJobMemoryUsed / (1024 * 1024)) as u32)
    }
}

impl Drop for JobHandle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

/// Sample Working Set, Peak Working Set, and Private Commit (MB) for `pid` on Windows.
pub fn sample_process_memory(pid: u32) -> io::Result<MemorySample> {
    let proc_handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if proc_handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    let mut counters: PROCESS_MEMORY_COUNTERS_EX = unsafe { std::mem::zeroed() };
    counters.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    let ok = unsafe {
        GetProcessMemoryInfo(
            proc_handle,
            &mut counters as *mut _ as *mut _,
            size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        )
    };
    let err = if ok == 0 {
        Some(io::Error::last_os_error())
    } else {
        None
    };
    unsafe { CloseHandle(proc_handle) };
    if let Some(e) = err {
        return Err(e);
    }
    const MIB: usize = 1024 * 1024;
    Ok(MemorySample {
        working_set_mb: (counters.WorkingSetSize / MIB) as u32,
        peak_working_set_mb: (counters.PeakWorkingSetSize / MIB) as u32,
        private_commit_mb: (counters.PrivateUsage / MIB) as u32,
    })
}
