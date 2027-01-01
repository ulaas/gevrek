//! A program that runs for as long as this one wants it, and no longer: it
//! ends, with what it started, when its [`Helper`] is dropped.
//!
//! Where this program ends without dropping it (by force, say), Windows
//! ends them all the same; Linux ends the helper, not what that started;
//! macOS ends neither, and the helper finds its input closed.
//!
//! On Linux the helper also ends with the *thread* that started it: start it
//! on one that lives as long as it should.

use std::io;
use std::process::{Child, Command};

pub struct Helper {
    pub child: Child,
    #[cfg(windows)]
    _job: Option<Job>,
}

impl Helper {
    /// Start it, without a window of its own where it is a console program.
    pub fn start(command: &mut Command) -> io::Result<Self> {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // (CREATE_NO_WINDOW.)
            command.creation_flags(0x0800_0000);
            let child = command.spawn()?;
            let _job = Job::with(&child);
            Ok(Self { child, _job })
        }
        #[cfg(not(windows))]
        {
            use std::os::unix::process::CommandExt;
            // (A group of its own, to be ended as one.)
            command.process_group(0);
            #[cfg(target_os = "linux")]
            // SAFETY: between the fork and the program only `prctl` is
            // called, which may be called there.
            unsafe {
                command.pre_exec(|| {
                    libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                    Ok(())
                });
            }
            Ok(Self {
                child: command.spawn()?,
            })
        }
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        // (On Windows the job, closed after this, ends what it started.)
        #[cfg(unix)]
        // SAFETY: a signal to the group that was made for it. The child has
        // not been waited for by anyone else, so its number is still its
        // own, and its group's.
        unsafe {
            libc::kill(-(self.child.id() as i32), libc::SIGKILL);
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A job of Windows' whose programs end when it is closed.
#[cfg(windows)]
struct Job(windows::Win32::Foundation::HANDLE);

// SAFETY: a job's handle may be used and closed from any thread.
#[cfg(windows)]
unsafe impl Send for Job {}

#[cfg(windows)]
impl Job {
    /// One with this program in it. `None`: Windows refused, and only the
    /// program itself is ended.
    fn with(child: &Child) -> Option<Self> {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
            SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        };
        // SAFETY: the job is owned by what is returned from here on, the
        // limits live until the call returns, and the child's handle is its
        // own for as long as `child` is.
        unsafe {
            let job = Self(CreateJobObjectW(None, None).ok()?);
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
            .ok()?;
            AssignProcessToJobObject(job.0, HANDLE(child.as_raw_handle() as *mut _)).ok()?;
            Some(job)
        }
    }
}

#[cfg(windows)]
impl Drop for Job {
    fn drop(&mut self) {
        // SAFETY: the handle is this job's own, and closed once.
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.0);
        }
    }
}
