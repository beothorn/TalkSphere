//! The worker process: one evaluation in its own process, limited by itself before it evaluates anything.
//!
//! Callers: the hidden `talksphere compute-worker` command, started by the [launcher](super::launcher). The worker first
//! lowers its own resource limits (CPU seconds, address space, open files, no core dumps), then reads one request from
//! standard input, evaluates it with the [engine](super::engine) and writes one reply line to standard output. Its
//! environment is empty and its working directory private, set by the launcher. The parent never trusts anything but a
//! complete, well-formed reply; anything else is an infrastructure failure.
use super::engine::{self, Evaluation};
use serde_json::{Value, json};
use std::io::{Read, Write};

/// What the launcher asks of a worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// The UTF-8 source.
    pub source: String,
    /// Longest result text returned.
    pub result_bytes: u64,
    /// Address-space limit, in bytes.
    pub memory_bytes: u64,
    /// CPU-time limit, in seconds.
    pub cpu_seconds: u64,
}

impl Request {
    /// The request for one attempt of `limit_ms` milliseconds: the CPU limit is one second above the wall-clock limit, so
    /// the launcher's deadline always comes first for a single-threaded engine and the attempt is billed as reaching it.
    pub fn new(source: &str, result_bytes: u64, memory_bytes: u64, limit_ms: u64) -> Self {
        Self {
            source: source.to_string(),
            result_bytes,
            memory_bytes,
            cpu_seconds: limit_ms.div_ceil(1000).saturating_add(1),
        }
    }

    /// The request as one JSON line.
    pub fn encode(&self) -> Vec<u8> {
        let mut line = json!({
            "source": self.source, "resultBytes": self.result_bytes,
            "memoryBytes": self.memory_bytes, "cpuSeconds": self.cpu_seconds,
        })
        .to_string()
        .into_bytes();
        line.push(b'\n');
        line
    }

    /// A request read from at most `maximum` bytes; `None` when malformed.
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let v: Value = serde_json::from_slice(bytes).ok()?;
        Some(Self {
            source: v["source"].as_str()?.to_string(),
            result_bytes: v["resultBytes"].as_u64()?,
            memory_bytes: v["memoryBytes"].as_u64()?,
            cpu_seconds: v["cpuSeconds"].as_u64()?,
        })
    }
}

/// The reply line of an evaluation.
pub fn encode_reply(evaluation: &Evaluation) -> Vec<u8> {
    let mut line = match evaluation {
        Evaluation::Result(text) => json!({"result": text}),
        Evaluation::Error(diagnostic) => json!({"error": diagnostic}),
        Evaluation::TooLarge => json!({"tooLarge": true}),
    }
    .to_string()
    .into_bytes();
    line.push(b'\n');
    line
}

/// The evaluation a reply line describes; `None` for anything else.
pub fn decode_reply(line: &[u8], result_bytes: u64) -> Option<Evaluation> {
    let v: Value = serde_json::from_slice(line).ok()?;
    let object = v.as_object().filter(|o| o.len() == 1)?;
    if let Some(text) = object.get("result") {
        let text = text.as_str()?;
        return (text.len() as u64 <= result_bytes).then(|| Evaluation::Result(text.to_string()));
    }
    if let Some(diagnostic) = object.get("error") {
        return match diagnostic {
            Value::Null => Some(Evaluation::Error(None)),
            Value::String(text) => Some(Evaluation::Error(Some(engine::truncate(text)))),
            _ => None,
        };
    }
    (object.get("tooLarge") == Some(&Value::Bool(true))).then_some(Evaluation::TooLarge)
}

/// Largest request a worker reads, in bytes: the source bound plus room for the other fields and JSON escaping.
pub fn request_bound(source_bytes: u64) -> u64 {
    source_bytes.saturating_mul(6).saturating_add(4096)
}

/// Run as the worker: limit this process, read one request of at most `maximum` bytes, evaluate it and reply.
/// # Errors
/// A message when the limits cannot be set or the request is unreadable; the launcher treats it as an infrastructure
/// failure.
pub fn serve(input: &mut impl Read, output: &mut impl Write, maximum: u64) -> Result<(), String> {
    let mut bytes = Vec::new();
    input
        .take(maximum.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|_| "the request could not be read".to_string())?;
    if bytes.len() as u64 > maximum {
        return Err("the request is too large".into());
    }
    let request = Request::decode(&bytes).ok_or("the request is malformed")?;
    limit(&request)?;
    let evaluation = engine::evaluate(&request.source, request.result_bytes);
    output
        .write_all(&encode_reply(&evaluation))
        .and_then(|()| output.flush())
        .map_err(|_| "the reply could not be written".into())
}

// Lower this process's own limits before any source runs: CPU time, address space, no new files and no core dumps.
fn limit(request: &Request) -> Result<(), String> {
    use rustix::process::{Resource, Rlimit, setrlimit};
    let set = |resource, value: u64| {
        setrlimit(
            resource,
            Rlimit {
                current: Some(value),
                maximum: Some(value),
            },
        )
        .map_err(|_| "a resource limit could not be set".to_string())
    };
    set(Resource::Cpu, request.cpu_seconds.max(1))?;
    set(Resource::As, request.memory_bytes)?;
    set(Resource::Core, 0)?;
    // A core-dump helper configured as a pipe ignores the core size limit, so the process is also marked non-dumpable:
    // a crashed evaluation leaves no copy of the requester's source or data behind.
    rustix::process::set_dumpable_behavior(rustix::process::DumpableBehavior::NotDumpable)
        .map_err(|_| "the process could not be made non-dumpable".to_string())?;
    // A provider that crashes must not leave the computation running: the worker is killed with the thread that started
    // it, which waits for it until the deadline.
    rustix::process::set_parent_process_death_signal(Some(rustix::process::Signal::KILL))
        .map_err(|_| "the parent death signal could not be set".to_string())?;
    set(Resource::Nofile, 3)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Requests and replies round-trip; malformed, extra-member, oversized or mistyped replies are refused.
    #[test]
    fn requests_and_replies_round_trip() {
        let request = Request {
            source: "1+1\n\"x\"".into(),
            result_bytes: 10,
            memory_bytes: 1 << 30,
            cpu_seconds: 2,
        };
        let line = request.encode();
        assert_eq!(Request::decode(&line[..line.len() - 1]), Some(request));
        assert_eq!(Request::decode(b"{}"), None);
        for evaluation in [
            Evaluation::Result("2".into()),
            Evaluation::Error(None),
            Evaluation::Error(Some("boom".into())),
            Evaluation::TooLarge,
        ] {
            assert_eq!(
                decode_reply(&encode_reply(&evaluation), 10),
                Some(evaluation)
            );
        }
        assert_eq!(decode_reply(br#"{"result":"too long"}"#, 3), None);
        assert_eq!(decode_reply(br#"{"result":"2","error":null}"#, 3), None);
        assert_eq!(decode_reply(br#"{"error":7}"#, 3), None);
        assert_eq!(decode_reply(br#"{"tooLarge":false}"#, 3), None);
        assert_eq!(decode_reply(b"garbage", 3), None);
        assert_eq!(decode_reply(b"{\"result\":\"\xff\"}", 3), None);
    }

    // The CPU limit sits one second above the wall-clock limit, rounded up to whole seconds.
    #[test]
    fn requests_carry_a_cpu_limit_above_the_time_limit() {
        assert_eq!(Request::new("1", 8, 1 << 30, 1).cpu_seconds, 2);
        assert_eq!(Request::new("1", 8, 1 << 30, 60_000).cpu_seconds, 61);
        assert_eq!(Request::new("1", 8, 1 << 30, 60_001).cpu_seconds, 62);
    }

    // An oversized or malformed request is refused before anything is evaluated.
    #[test]
    fn bad_requests_are_refused() {
        let mut out = Vec::new();
        assert!(serve(&mut &b"{}"[..], &mut out, 100).is_err());
        assert!(serve(&mut &[b'x'; 200][..], &mut out, 100).is_err());
        assert!(out.is_empty());
    }
}
