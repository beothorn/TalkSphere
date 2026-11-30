//! Starting, timing and stopping one worker process (CR2SE Computation sections 3 and 9).
//!
//! Callers: the provider and the local check, through [`Executor`]. The launcher starts the worker program without a
//! shell, with an empty environment, a private working directory and no standard error, then starts the monotonic clock
//! immediately before handing it the source. It waits for one complete reply until the deadline. At the deadline the
//! worker is killed and the attempt is reported as having reached the limit; a reply that arrives at or after the deadline
//! is discarded. A worker that cannot start, exits without a well-formed reply or sends too much is an infrastructure
//! failure, which the provider turns into an uncharged service failure. Nothing here retries.
use super::{
    engine::{Evaluation, MAXIMUM_DIAGNOSTIC_BYTES},
    worker::{Request, decode_reply},
};
use std::{
    ffi::OsString,
    io::{Read, Write},
    os::unix::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

/// What one attempt observed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The worker replied before the deadline.
    Evaluated(Evaluation),
    /// The deadline came first; the worker was stopped.
    LimitReached,
    /// The worker could not start or did not reply well.
    Failed,
}

/// An attempt's event and the time from handing over the source to observing it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    /// What happened.
    pub event: Event,
    /// Monotonic time from the clock start to the observation.
    pub elapsed: Duration,
}

/// Runs one evaluation under a time limit.
pub trait Executor: Send + Sync {
    /// Run `request` for at most `limit_ms` milliseconds, exactly once.
    fn run(&self, request: &Request, limit_ms: u64) -> Observation;
}

/// The worker program and where it runs.
pub struct Worker {
    /// The program to start, normally this executable.
    pub program: PathBuf,
    /// Its arguments, normally `compute-worker`.
    pub arguments: Vec<OsString>,
    /// An owner-only directory used as the worker's working directory.
    pub directory: PathBuf,
}

impl Executor for Worker {
    fn run(&self, request: &Request, limit_ms: u64) -> Observation {
        tracing::trace!("Running one Computation worker");
        let failed = |elapsed| Observation {
            event: Event::Failed,
            elapsed,
        };
        let spawned = Command::new(&self.program)
            .args(&self.arguments)
            // Its own process group, so stopping it also stops anything it started.
            .process_group(0)
            .env_clear()
            .current_dir(&self.directory)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        let Ok(mut child) = spawned else {
            tracing::warn!("The Computation worker could not be started");
            return failed(Duration::ZERO);
        };
        let group = rustix::process::Pid::from_raw(child.id() as i32);
        let stop = |child: &mut std::process::Child| {
            if let Some(group) = group {
                let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
            }
            let _ = child.kill();
            let _ = child.wait();
        };
        let (Some(mut stdin), Some(mut stdout)) = (child.stdin.take(), child.stdout.take()) else {
            stop(&mut child);
            return failed(Duration::ZERO);
        };
        let deadline_after = Duration::from_millis(limit_ms);
        let bound = request
            .result_bytes
            .saturating_mul(6)
            .saturating_add(MAXIMUM_DIAGNOSTIC_BYTES as u64 * 6 + 64);
        let (sender, receiver) = mpsc::channel();
        let reader = std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let read = (&mut stdout)
                .take(bound.saturating_add(1))
                .read_to_end(&mut bytes);
            let _ = sender.send((
                read.is_ok() && bytes.len() as u64 <= bound,
                bytes,
                Instant::now(),
            ));
        });
        // The execution clock starts immediately before the source is handed over.
        let start = Instant::now();
        let written = stdin.write_all(&request.encode());
        drop(stdin);
        let outcome = if written.is_err() {
            None
        } else {
            receiver
                .recv_timeout(deadline_after.saturating_sub(start.elapsed()))
                .ok()
        };
        let observation = match outcome {
            None if written.is_err() => failed(start.elapsed()),
            None => {
                stop(&mut child);
                Observation {
                    event: Event::LimitReached,
                    elapsed: deadline_after,
                }
            }
            Some((complete, bytes, at)) => {
                let elapsed = at.saturating_duration_since(start);
                let event = if elapsed >= deadline_after {
                    Event::LimitReached
                } else {
                    let line = bytes.strip_suffix(b"\n").unwrap_or(&bytes);
                    match decode_reply(line, request.result_bytes) {
                        Some(evaluation) if complete => Event::Evaluated(evaluation),
                        _ => Event::Failed,
                    }
                };
                Observation { event, elapsed }
            }
        };
        stop(&mut child);
        let _ = reader.join();
        observation
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A fake worker: a shell script reading the request and doing `script`.
    fn shell(script: &str) -> Worker {
        Worker {
            program: "/bin/sh".into(),
            arguments: vec!["-c".into(), script.into()],
            directory: std::env::temp_dir(),
        }
    }

    // A request with a small source.
    fn request() -> Request {
        Request {
            source: "1+1".into(),
            result_bytes: 16,
            memory_bytes: 1 << 30,
            cpu_seconds: 2,
        }
    }

    // A well-formed reply before the deadline is the evaluation with its elapsed time; a worker that never replies is
    // stopped at the deadline; garbage, an oversized reply, a silent exit and a missing program are failures.
    #[test]
    fn replies_deadlines_and_failures() {
        let replied = shell(r#"cat >/dev/null; echo '{"result":"2"}'"#).run(&request(), 5000);
        assert_eq!(
            replied.event,
            Event::Evaluated(Evaluation::Result("2".into()))
        );
        assert!(replied.elapsed < Duration::from_secs(5));
        let started = Instant::now();
        let slow = shell("cat >/dev/null; sleep 30").run(&request(), 200);
        assert_eq!(
            slow,
            Observation {
                event: Event::LimitReached,
                elapsed: Duration::from_millis(200)
            }
        );
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "the worker was not stopped"
        );
        for script in [
            "cat >/dev/null; echo garbage",
            r#"cat >/dev/null; echo '{"result":"this is far too long"}'"#,
            "cat >/dev/null; exit 3",
            "cat >/dev/null; head -c 100000 /dev/zero",
        ] {
            assert_eq!(
                shell(script).run(&request(), 5000).event,
                Event::Failed,
                "{script}"
            );
        }
        let missing = Worker {
            program: "/nonexistent/worker".into(),
            arguments: vec![],
            directory: std::env::temp_dir(),
        };
        assert_eq!(missing.run(&request(), 1000).event, Event::Failed);
    }

    // The worker sees no environment: variables of this process are not passed on.
    #[test]
    fn the_environment_is_empty() {
        let seen =
            shell(r#"cat >/dev/null; printf '{"result":"%s"}\n' "$(env | wc -l | tr -d ' ')""#)
                .run(&request(), 5000);
        assert_eq!(
            seen.event,
            Event::Evaluated(Evaluation::Result("1".into())),
            "only PWD set by the shell"
        );
    }
}
