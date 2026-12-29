//! Ties the programs Inferix starts to its own life.
//!
//! `llama-server`, `sd-server` and the Python workers hold ports and video memory. Stopping them
//! from our own code is not enough: when Inferix is closed with its window, ended from the Task
//! Manager or crashes, that code never runs and they are left behind.

use anyhow::Result;

/// Make every program started from now on end when this process ends, however it ends.
///
/// Call it before anything is started. Only Windows is covered; elsewhere it does nothing.
#[cfg(windows)]
pub fn end_children_with_us() -> Result<()> {
    use anyhow::Context as _;
    use win32job::{ExtendedLimitInfo, Job};

    let mut limits = ExtendedLimitInfo::new();
    limits.limit_kill_on_job_close();
    let job = Job::create_with_limit_info(&limits).context("could not create a job object")?;
    job.assign_current_process()
        .context("could not join the job object")?;
    // Windows closes the handle when this process ends, and that is what ends the others.
    // Closing it any earlier would end this process too, so it is never closed here. The
    // handle is not inherited, so no program we start can keep the job alive.
    let _ = job.into_handle();
    Ok(())
}

/// Make every program started from now on end when this process ends, however it ends.
///
/// Call it before anything is started. Only Windows is covered; elsewhere it does nothing.
#[cfg(not(windows))]
pub fn end_children_with_us() -> Result<()> {
    Ok(())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    const PARENT_VAR: &str = "INFERIX_TEST_JOB_PARENT";
    const STARTED: &str = "child started";

    /// Not a test by itself: when [`PARENT_VAR`] is set, this process stands in for Inferix,
    /// starting a long-running program and then waiting to be killed.
    #[test]
    fn helper_starts_a_child() {
        if std::env::var_os(PARENT_VAR).is_none() {
            return;
        }
        end_children_with_us().unwrap();
        // The program writes to our output, so that output stays open for as long as it runs.
        let mut child = Command::new("ping")
            .args(["-n", "30", "127.0.0.1"])
            .spawn()
            .unwrap();
        println!("\n{STARTED}");
        child.wait().unwrap();
    }

    #[test]
    fn a_program_we_started_ends_when_we_are_killed() {
        let mut parent = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "process_group::tests::helper_starts_a_child",
                "--nocapture",
            ])
            .env(PARENT_VAR, "1")
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut output = BufReader::new(parent.stdout.take().unwrap());
        let mut line = String::new();
        while !line.contains(STARTED) {
            line.clear();
            let read = output.read_line(&mut line).unwrap();
            assert!(read > 0, "the helper ended before starting its program");
        }

        let killed = Instant::now();
        parent.kill().unwrap();
        parent.wait().unwrap();
        // The output closes once nothing holds it, the program included.
        output.read_to_end(&mut Vec::new()).unwrap();

        assert!(
            killed.elapsed() < Duration::from_secs(10),
            "the program was still running {:?} after its parent was killed",
            killed.elapsed()
        );
    }
}
