#[cfg(windows)]
mod windows;

use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::error::{AnalysisError, AppError, AppResult};

// The caller owns the workspace and holds a concurrency permit inside its
// blocking worker until this function has terminated and reaped the process.
pub(super) fn run(
    command: Command,
    deadline: Duration,
    cancelled: Arc<AtomicBool>,
) -> AppResult<()> {
    if cancelled.load(Ordering::Acquire) {
        return Err(AppError::Analysis(AnalysisError::Failed));
    }
    if deadline.is_zero() {
        return Err(AppError::Analysis(AnalysisError::Timeout));
    }

    #[cfg(unix)]
    return unix::run(command, deadline, &cancelled);

    #[cfg(windows)]
    return windows::run(command, deadline, cancelled);

    #[cfg(not(any(unix, windows)))]
    {
        let _ = command;
        Err(AppError::Analysis(AnalysisError::Unavailable))
    }
}

#[cfg(unix)]
mod unix {
    use std::io;
    use std::mem::MaybeUninit;
    use std::os::unix::process::CommandExt;
    use std::process::{Child, ExitStatus, Stdio};
    use std::thread;
    use std::time::Instant;

    use super::*;

    const POLL_INTERVAL: Duration = Duration::from_millis(20);

    pub(super) fn run(
        mut command: Command,
        deadline: Duration,
        cancelled: &AtomicBool,
    ) -> AppResult<()> {
        let started = Instant::now();
        command
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // SAFETY: this pre-exec hook changes only the child's umask with an
        // async-signal-safe syscall and touches no shared application state.
        unsafe {
            command.pre_exec(|| {
                libc::umask(0o077);
                Ok(())
            });
        }
        let mut group = ChildGroup::spawn(&mut command)
            .map_err(|_| AppError::Analysis(AnalysisError::Unavailable))?;
        let outcome = loop {
            if cancelled.load(Ordering::Acquire) {
                break Err(AppError::Analysis(AnalysisError::Failed));
            }
            let remaining = deadline.saturating_sub(started.elapsed());
            if remaining.is_zero() {
                break Err(AppError::Analysis(AnalysisError::Timeout));
            }
            match group.leader_exited() {
                Ok(true) => break Ok(()),
                Ok(false) => thread::sleep(remaining.min(POLL_INTERVAL)),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => break Err(AppError::Analysis(AnalysisError::Failed)),
            }
        };
        let status = group.stop_and_reap(outcome.is_ok());
        let successful = status.is_ok_and(|status| status.success());
        outcome.and_then(|()| {
            if successful {
                Ok(())
            } else {
                Err(AppError::Analysis(AnalysisError::Failed))
            }
        })
    }

    struct ChildGroup {
        child: Option<Child>,
        leader: libc::pid_t,
    }

    impl ChildGroup {
        fn spawn(command: &mut Command) -> io::Result<Self> {
            let mut child = command.spawn()?;
            let Ok(leader) = libc::pid_t::try_from(child.id()) else {
                let _ = child.kill();
                let _ = child.wait();
                return Err(io::Error::other("child PID is outside the native range"));
            };
            Ok(Self {
                child: Some(child),
                leader,
            })
        }

        fn leader_exited(&mut self) -> io::Result<bool> {
            let mut info = MaybeUninit::<libc::siginfo_t>::zeroed();
            // SAFETY: waitid writes a native siginfo_t into the supplied storage.
            // WNOWAIT leaves our child waitable, pinning its PID and group ID
            // until stop_and_reap has sent the group signal.
            let result = unsafe {
                libc::waitid(
                    libc::P_PID,
                    self.leader as libc::id_t,
                    info.as_mut_ptr(),
                    libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
                )
            };
            if result == -1 {
                let error = io::Error::last_os_error();
                if error.raw_os_error() == Some(libc::ECHILD) {
                    // Without our unreaped leader's identity, group signalling is unsafe.
                    self.child.take();
                }
                return Err(error);
            }
            // SAFETY: storage is zeroed for a no-event result and initialized by
            // waitid for a child event. This uses the native siginfo PID accessor.
            let exited_pid = unsafe { info.assume_init().si_pid() };
            Ok(exited_pid == self.leader)
        }

        fn stop_and_reap(&mut self, leader_exited: bool) -> io::Result<ExitStatus> {
            let mut child = self
                .child
                .take()
                .ok_or_else(|| io::Error::from_raw_os_error(libc::ECHILD))?;
            // SAFETY: `leader` is the PID of our still-unreaped child. Its group
            // was created explicitly at spawn; the ID cannot have been recycled.
            let signal_result = unsafe { libc::killpg(self.leader, libc::SIGKILL) };
            let group_error = (signal_result == -1)
                .then(io::Error::last_os_error)
                .filter(|error| !group_already_stopped(error, self.leader, leader_exited));
            if group_error.is_some() {
                let _ = child.kill();
            }
            let status = child.wait()?;
            match group_error {
                Some(error) => Err(error),
                None => Ok(status),
            }
        }
    }

    fn group_already_stopped(
        error: &io::Error,
        _leader: libc::pid_t,
        _leader_exited: bool,
    ) -> bool {
        #[cfg(target_os = "macos")]
        if _leader_exited && error.raw_os_error() == Some(libc::EPERM) {
            // Darwin can return EPERM when the unreaped leader is alone and
            // already dead. Reject it if group membership cannot be checked or
            // if another process might still belong to the group.
            let mut members = [0 as libc::pid_t; 2];
            // SAFETY: libproc writes at most the supplied buffer size. The
            // leader remains unreaped so this group ID cannot be recycled.
            let count = unsafe {
                *libc::__error() = 0;
                libc::proc_listpgrppids(
                    _leader,
                    members.as_mut_ptr().cast(),
                    std::mem::size_of_val(&members) as libc::c_int,
                )
            };
            return match count {
                0 => io::Error::last_os_error().raw_os_error() == Some(0),
                1 => members[0] == _leader,
                _ => false,
            };
        }
        error.raw_os_error() == Some(libc::ESRCH)
    }

    impl Drop for ChildGroup {
        fn drop(&mut self) {
            if self.child.is_some() {
                let _ = self.stop_and_reap(false);
            }
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs;
    use std::io;
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    use std::path::PathBuf;
    use std::thread;
    use std::time::Instant;

    use super::*;

    struct ProcessFixture(PathBuf);

    impl ProcessFixture {
        fn new() -> Self {
            let root =
                std::env::temp_dir().join(format!("mwh-process-{:032x}", rand::random::<u128>()));
            fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
            Self(root)
        }

        fn command(&self, action: &str) -> Command {
            let mut command = Command::new("/bin/sh");
            command
                .current_dir(&self.0)
                .arg("-c")
                .arg(
                    r#"/bin/sleep 5 &
                    printf '%s %s\n' "$$" "$!" > ids.tmp
                    /bin/mv ids.tmp ids
                    case "$1" in
                        succeed) exit 0 ;;
                        fail) exit 9 ;;
                        wait) wait ;;
                    esac"#,
                )
                .arg("supervisor-fixture")
                .arg(action);
            command
        }

        fn child_ids(&self) -> (libc::pid_t, libc::pid_t) {
            let ids = fs::read_to_string(self.0.join("ids")).unwrap();
            let (leader, descendant) = ids.trim().split_once(' ').unwrap();
            (leader.parse().unwrap(), descendant.parse().unwrap())
        }

        fn assert_group_stopped(&self) {
            let (leader, descendant) = self.child_ids();
            // SAFETY: this is our fixture's own direct child, which the
            // supervisor must have already reaped. The result buffer is unused.
            let result = unsafe { libc::waitpid(leader, std::ptr::null_mut(), libc::WNOHANG) };
            assert_eq!(result, -1, "leader still belongs to the test process");
            assert_eq!(
                io::Error::last_os_error().raw_os_error(),
                Some(libc::ECHILD)
            );

            let until = Instant::now() + Duration::from_secs(2);
            loop {
                // An already dead orphan can wait for an OS reaper as a zombie.
                let output = Command::new("/bin/ps")
                    .args(["-o", "stat=", "-p", &descendant.to_string()])
                    .output()
                    .unwrap();
                let state = std::str::from_utf8(&output.stdout).unwrap().trim();
                if state.is_empty() || state.starts_with('Z') {
                    break;
                }
                assert!(Instant::now() < until, "descendant is still running");
                thread::sleep(Duration::from_millis(20));
            }
        }
    }

    impl Drop for ProcessFixture {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn reaps_leader_and_stops_descendant_after_success_or_failure() {
        for action in ["succeed", "fail"] {
            let fixture = ProcessFixture::new();
            let result = run(
                fixture.command(action),
                Duration::from_secs(3),
                Arc::new(AtomicBool::new(false)),
            );
            if action == "succeed" {
                result.unwrap();
            } else {
                assert!(matches!(
                    result,
                    Err(AppError::Analysis(AnalysisError::Failed))
                ));
            }
            fixture.assert_group_stopped();
        }
    }

    #[test]
    fn accepts_direct_executable_script_exit_without_a_descendant() {
        let fixture = ProcessFixture::new();
        let script = fixture.0.join("codex");
        fs::write(
            &script,
            "#!/bin/sh\nprintf '%s\\n' fixture-diagnostic >&2\nexit 0\n",
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
        let mut command = Command::new(script);
        command.env_clear().current_dir(&fixture.0).arg("exec");
        run(
            command,
            Duration::from_secs(3),
            Arc::new(AtomicBool::new(false)),
        )
        .unwrap();
    }

    #[test]
    fn reaps_leader_and_stops_descendant_on_deadline() {
        let fixture = ProcessFixture::new();
        let result = run(
            fixture.command("wait"),
            Duration::from_secs(1),
            Arc::new(AtomicBool::new(false)),
        );
        assert!(matches!(
            result,
            Err(AppError::Analysis(AnalysisError::Timeout))
        ));
        fixture.assert_group_stopped();
    }

    #[test]
    fn reaps_leader_and_stops_descendant_on_cancellation() {
        let fixture = ProcessFixture::new();
        let command = fixture.command("wait");
        let cancelled = Arc::new(AtomicBool::new(false));
        let worker_cancelled = cancelled.clone();
        let worker = thread::spawn(move || run(command, Duration::from_secs(3), worker_cancelled));
        let until = Instant::now() + Duration::from_secs(2);
        while !fixture.0.join("ids").exists() && Instant::now() < until {
            thread::sleep(Duration::from_millis(20));
        }
        cancelled.store(true, Ordering::Release);
        let result = worker.join().unwrap();
        assert!(matches!(
            result,
            Err(AppError::Analysis(AnalysisError::Failed))
        ));
        fixture.assert_group_stopped();
    }
}
