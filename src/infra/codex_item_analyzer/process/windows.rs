use std::ffi::OsStr;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectBasicAccountingInformation, JobObjectExtendedLimitInformation,
    QueryInformationJobObject, SetInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::Threading::{
    CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DeleteProcThreadAttributeList,
    EXTENDED_STARTUPINFO_PRESENT, GetExitCodeProcess, InitializeProcThreadAttributeList,
    PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_INFORMATION, PROCESS_SYNCHRONIZE, ResumeThread,
    STARTF_USESTDHANDLES, STARTUPINFOEXW, STARTUPINFOW, TerminateProcess,
    UpdateProcThreadAttribute, WaitForSingleObject,
};

use crate::error::{AnalysisError, AppError, AppResult};

const POLL_INTERVAL: Duration = Duration::from_millis(20);
const JOB_TERMINATION_CODE: u32 = 0xC000_013A;

pub(super) fn run(
    command: Command,
    deadline: Duration,
    cancellation: Arc<AtomicBool>,
) -> AppResult<()> {
    let end = Instant::now() + deadline;
    if cancellation.load(Ordering::Acquire) {
        return Err(AppError::Analysis(AnalysisError::Failed));
    }

    let program = command.get_program();
    let current_dir = command.get_current_dir();
    let args = command.get_args();
    let environment = command.get_envs();
    let mut command_line = quote_argument(program)?;
    for argument in args {
        command_line.push(' ' as u16);
        command_line.extend(quote_argument(argument)?);
    }
    if command_line.len() + 1 > 32_767 {
        return Err(AppError::Analysis(AnalysisError::Unavailable));
    }
    command_line.push(0);

    let environment = environment_block(environment)?;
    let directory = current_dir
        .map(|path| wide_path(path.as_os_str()))
        .transpose()?;
    let directory_ptr = directory
        .as_ref()
        .map_or(std::ptr::null(), |value| value.as_ptr());
    let application = wide_path(program)?;

    let job = OwnedHandle::new(unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) })
        .map_err(|_| AppError::Analysis(AnalysisError::Unavailable))?;
    configure_job(job.raw())?;

    let null_handles = NullHandles::open()?;
    let attributes = HandleAttributeList::new([null_handles.0])?;
    let mut startup = STARTUPINFOEXW {
        StartupInfo: STARTUPINFOW {
            cb: std::mem::size_of::<STARTUPINFOEXW>() as u32,
            dwFlags: STARTF_USESTDHANDLES,
            hStdInput: null_handles.0,
            hStdOutput: null_handles.0,
            hStdError: null_handles.0,
            ..unsafe { std::mem::zeroed() }
        },
        lpAttributeList: attributes.as_ptr(),
    };
    let mut process_info = PROCESS_INFORMATION::default();
    let created = unsafe {
        CreateProcessW(
            application.as_ptr(),
            command_line.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
            CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT | EXTENDED_STARTUPINFO_PRESENT,
            environment.as_ptr().cast(),
            directory_ptr,
            (&mut startup.StartupInfo) as *mut STARTUPINFOW,
            &mut process_info,
        )
    };
    if created == 0 {
        return Err(AppError::Analysis(AnalysisError::Unavailable));
    }
    let mut process = ProcessHandles::new(process_info);

    if unsafe { AssignProcessToJobObject(job.raw(), process.process.raw()) } == 0 {
        if !terminate_process(&mut process, JOB_TERMINATION_CODE) {
            return Err(AppError::Analysis(AnalysisError::Failed));
        }
        return Err(AppError::Analysis(AnalysisError::Unavailable));
    }
    let resume_count = unsafe { ResumeThread(process.thread.raw()) };
    if resume_count != 1 {
        terminate_job_and_wait(job.raw())?;
        return Err(AppError::Analysis(AnalysisError::Failed));
    }
    drop(null_handles);

    loop {
        if cancellation.load(Ordering::Acquire) {
            terminate_job_and_wait(job.raw())?;
            return Err(AppError::Analysis(AnalysisError::Failed));
        }
        let now = Instant::now();
        if now >= end {
            terminate_job_and_wait(job.raw())?;
            return Err(AppError::Analysis(AnalysisError::Timeout));
        }
        let remaining = end.saturating_duration_since(now);
        let wait_ms = POLL_INTERVAL.min(remaining).as_millis().max(1) as u32;
        match unsafe { WaitForSingleObject(process.process.raw(), wait_ms) } {
            WAIT_OBJECT_0 => break,
            WAIT_TIMEOUT => continue,
            WAIT_FAILED => {
                terminate_job_and_wait(job.raw())?;
                return Err(AppError::Analysis(AnalysisError::Failed));
            }
            _ => {
                terminate_job_and_wait(job.raw())?;
                return Err(AppError::Analysis(AnalysisError::Failed));
            }
        }
    }

    let mut exit_code = 0;
    if unsafe { GetExitCodeProcess(process.process.raw(), &mut exit_code) } == 0 {
        terminate_job_and_wait(job.raw())?;
        return Err(AppError::Analysis(AnalysisError::Failed));
    }
    terminate_job_and_wait(job.raw())?;
    if exit_code != 0 {
        return Err(AppError::Analysis(AnalysisError::Failed));
    }
    // Closing the kill-on-close job reaps any descendants that outlived Codex.
    drop(job);
    Ok(())
}

fn configure_job(job: HANDLE) -> AppResult<()> {
    let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    if unsafe {
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    } == 0
    {
        Err(AppError::Analysis(AnalysisError::Unavailable))
    } else {
        Ok(())
    }
}

fn terminate_job_and_wait(job: HANDLE) -> AppResult<()> {
    let mut terminated = false;
    loop {
        let mut accounting: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { std::mem::zeroed() };
        let queried = unsafe {
            QueryInformationJobObject(
                job,
                JobObjectBasicAccountingInformation,
                (&mut accounting as *mut JOBOBJECT_BASIC_ACCOUNTING_INFORMATION).cast(),
                std::mem::size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                std::ptr::null_mut(),
            )
        } != 0;
        if queried && accounting.ActiveProcesses == 0 {
            return Ok(());
        }
        if !terminated {
            terminated = unsafe { TerminateJobObject(job, JOB_TERMINATION_CODE) } != 0;
        }
        thread::sleep(Duration::from_millis(20));
    }
}

fn environment_block<'a>(
    environment: impl Iterator<Item = (&'a OsStr, Option<&'a OsStr>)>,
) -> AppResult<Vec<u16>> {
    let mut variables: Vec<(Vec<u16>, Vec<u16>)> = Vec::new();
    for (key, value) in environment {
        let Some(value) = value else { continue };
        let key = wide_os(key)?;
        let value = wide_os(value)?;
        if key.is_empty() || key.contains(&(b'=' as u16)) {
            return Err(AppError::Analysis(AnalysisError::Unavailable));
        }
        variables.push((key, value));
    }
    variables.sort_by(|left, right| {
        left.0
            .iter()
            .map(fold_ascii)
            .cmp(right.0.iter().map(fold_ascii))
    });
    let mut block = Vec::new();
    for (key, value) in variables {
        block.extend(key);
        block.push(b'=' as u16);
        block.extend(value);
        block.push(0);
    }
    block.push(0);
    if block.len() == 1 {
        block.push(0);
    }
    if block.len() > 32_767 {
        return Err(AppError::Analysis(AnalysisError::Unavailable));
    }
    Ok(block)
}

fn fold_ascii(unit: &u16) -> u16 {
    if (b'A' as u16..=b'Z' as u16).contains(unit) {
        unit + (b'a' - b'A') as u16
    } else {
        *unit
    }
}

fn quote_argument(argument: &OsStr) -> AppResult<Vec<u16>> {
    let mut quoted = vec![b'"' as u16];
    let mut backslashes = 0usize;
    for unit in wide_os(argument)? {
        if unit == b'\\' as u16 {
            backslashes += 1;
        } else if unit == b'"' as u16 {
            quoted.extend(std::iter::repeat_n(b'\\' as u16, backslashes * 2 + 1));
            quoted.push(unit);
            backslashes = 0;
        } else {
            quoted.extend(std::iter::repeat_n(b'\\' as u16, backslashes));
            quoted.push(unit);
            backslashes = 0;
        }
    }
    quoted.extend(std::iter::repeat_n(b'\\' as u16, backslashes * 2));
    quoted.push(b'"' as u16);
    Ok(quoted)
}

fn wide_path(path: &OsStr) -> AppResult<Vec<u16>> {
    let mut wide = wide_os(path)?;
    wide.push(0);
    Ok(wide)
}

fn wide_os(value: &OsStr) -> AppResult<Vec<u16>> {
    let wide: Vec<u16> = value.encode_wide().collect();
    if wide.contains(&0) {
        Err(AppError::Analysis(AnalysisError::Unavailable))
    } else {
        Ok(wide)
    }
}

fn terminate_process(process: &mut ProcessHandles, code: u32) -> bool {
    if unsafe { TerminateProcess(process.process.raw(), code) } == 0 {
        return unsafe { WaitForSingleObject(process.process.raw(), 0) } == WAIT_OBJECT_0;
    }
    wait_terminated(process)
}

fn wait_terminated(process: &mut ProcessHandles) -> bool {
    (unsafe { WaitForSingleObject(process.process.raw(), u32::MAX) }) == WAIT_OBJECT_0
}

struct NullHandles(HANDLE);

impl NullHandles {
    fn open() -> AppResult<Self> {
        let mut path: Vec<u16> = OsStr::new("NUL").encode_wide().collect();
        path.push(0);
        let mut security = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: std::ptr::null_mut(),
            bInheritHandle: 1,
        };
        OwnedHandle::new(unsafe {
            CreateFileW(
                path.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                &mut security,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                std::ptr::null_mut(),
            )
        })
        .map(|handle| Self(handle.into_raw()))
        .map_err(|_| AppError::Analysis(AnalysisError::Unavailable))
    }
}

impl Drop for NullHandles {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

struct OwnedHandle(HANDLE);

impl OwnedHandle {
    fn new(handle: HANDLE) -> io::Result<Self> {
        if handle.is_null() || handle as isize == -1 {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self(handle))
        }
    }

    fn raw(&self) -> HANDLE {
        self.0
    }

    fn into_raw(self) -> HANDLE {
        let handle = self.0;
        std::mem::forget(self);
        handle
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

struct HandleAttributeList {
    storage: Vec<usize>,
}

impl HandleAttributeList {
    fn new(handles: [HANDLE; 1]) -> AppResult<Self> {
        let mut bytes = 0usize;
        unsafe {
            InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut bytes);
        }
        if bytes == 0 {
            return Err(AppError::Analysis(AnalysisError::Unavailable));
        }
        let mut storage = vec![0usize; bytes.div_ceil(std::mem::size_of::<usize>())];
        let list = storage.as_mut_ptr().cast();
        if unsafe { InitializeProcThreadAttributeList(list, 1, 0, &mut bytes) } == 0 {
            return Err(AppError::Analysis(AnalysisError::Unavailable));
        }
        if unsafe {
            UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                handles.as_ptr().cast(),
                std::mem::size_of_val(&handles),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        } == 0
        {
            unsafe { DeleteProcThreadAttributeList(list) };
            return Err(AppError::Analysis(AnalysisError::Unavailable));
        }
        Ok(Self { storage })
    }

    fn as_ptr(&self) -> *mut std::ffi::c_void {
        self.storage.as_ptr().cast_mut().cast()
    }
}

impl Drop for HandleAttributeList {
    fn drop(&mut self) {
        unsafe { DeleteProcThreadAttributeList(self.storage.as_mut_ptr().cast()) };
    }
}

struct ProcessHandles {
    process: OwnedHandle,
    thread: OwnedHandle,
}

impl ProcessHandles {
    fn new(info: PROCESS_INFORMATION) -> Self {
        Self {
            process: OwnedHandle(info.hProcess),
            thread: OwnedHandle(info.hThread),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::process::Stdio;
    use std::thread;

    const ROLE_ENV: &str = "MWH_JOB_TREE_TEST_ROLE";
    const PID_FILE_ENV: &str = "MWH_JOB_TREE_TEST_PID_FILE";

    #[test]
    fn synthetic_job_parent_spawns_grandchild() {
        match std::env::var(ROLE_ENV).as_deref() {
            Ok("parent") => {
                let mut child = Command::new(std::env::current_exe().unwrap())
                    .arg("--exact")
                    .arg("infra::codex_item_analyzer::process::windows::tests::synthetic_job_parent_spawns_grandchild")
                    .arg("--nocapture")
                    .env(ROLE_ENV, "grandchild")
                    .env(PID_FILE_ENV, std::env::var_os(PID_FILE_ENV).unwrap())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .unwrap();
                loop {
                    thread::sleep(Duration::from_secs(60));
                    let _ = child.try_wait();
                }
            }
            Ok("grandchild") => {
                let pid_file = std::env::var_os(PID_FILE_ENV).expect("test pid file");
                fs::write(pid_file, std::process::id().to_string()).unwrap();
                loop {
                    thread::sleep(Duration::from_secs(60));
                }
            }
            _ => {}
        }
    }

    #[test]
    fn timeout_kills_synthetic_descendant_tree() {
        let directory = std::env::temp_dir().join(format!("mwh-job-{}", std::process::id()));
        fs::create_dir(&directory).unwrap();
        let pid_file = directory.join("grandchild.pid");
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .env_clear()
            .env("SystemRoot", std::env::var_os("SystemRoot").unwrap())
            .arg("--exact")
            .arg("infra::codex_item_analyzer::process::windows::tests::synthetic_job_parent_spawns_grandchild")
            .arg("--nocapture")
            .env(ROLE_ENV, "parent")
            .env(PID_FILE_ENV, &pid_file);
        let result = run(
            command,
            Duration::from_secs(2),
            Arc::new(AtomicBool::new(false)),
        );
        assert!(result.is_err());
        let pid = fs::read_to_string(&pid_file)
            .unwrap()
            .parse::<u32>()
            .unwrap();
        let handle = unsafe {
            windows_sys::Win32::System::Threading::OpenProcess(PROCESS_SYNCHRONIZE, 0, pid)
        };
        if handle.is_null() {
            assert_eq!(std::io::Error::last_os_error().raw_os_error(), Some(87));
        } else {
            let handle = OwnedHandle::new(handle).unwrap();
            assert_eq!(
                unsafe { WaitForSingleObject(handle.raw(), 5_000) },
                WAIT_OBJECT_0
            );
        }
        fs::remove_dir_all(directory).unwrap();
    }
}
