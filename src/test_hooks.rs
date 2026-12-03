//! Test-only control of node processes: a clock offset and named crash points.
//!
//! Callers: the node's wall-clock reads ([`unix_now`]) and five points on the paid-work path ([`crash_point`]): the
//! Services coordinator's admission (`before_acceptance`), complete input (`during_input`), commit decision
//! (`before_commit`) and delivered commit (`after_commit`), Peer Protocol's result sending (`during_result`) and an
//! issuer's committed transfer before its answer (`after_transfer`).
//! Process tests set `TALKSPHERE_TEST_CLOCK_OFFSET_SECONDS` to move a node's clock forward, and `TALKSPHERE_TEST_CRASH_AT`
//! to abort it at one point, so expiry, renewal and crash cases run without waiting and at exact places.
//!
//! Both exist only in debug builds: in a release build the variables are never read, the clock is the system clock and
//! every crash point does nothing. Neither changes anything another node sees except through this node's own behavior;
//! neither is an authenticated networking substitute. A debug node that has either set says so in a warning at startup.
use std::{
    sync::OnceLock,
    time::{SystemTime, UNIX_EPOCH},
};

/// The environment variable holding the clock offset in seconds.
pub const CLOCK_OFFSET: &str = "TALKSPHERE_TEST_CLOCK_OFFSET_SECONDS";
/// The environment variable naming the crash point.
pub const CRASH_AT: &str = "TALKSPHERE_TEST_CRASH_AT";
/// The environment variable naming a file that receives every Peer Protocol record this node sends or receives.
pub const RECORD_TAP: &str = "TALKSPHERE_TEST_RECORD_TAP";
/// Every crash point name.
pub const POINTS: [&str; 6] = [
    "before_acceptance",
    "during_input",
    "before_commit",
    "after_commit",
    "during_result",
    "after_transfer",
];

#[derive(Debug, Clone, PartialEq, Eq)]
struct Hooks {
    offset: u64,
    crash_at: Option<String>,
}

// The hooks this process runs with, read once; always empty in release builds.
fn hooks() -> &'static Hooks {
    static HOOKS: OnceLock<Hooks> = OnceLock::new();
    HOOKS.get_or_init(|| {
        if cfg!(debug_assertions) {
            parse(
                std::env::var(CLOCK_OFFSET).ok().as_deref(),
                std::env::var(CRASH_AT).ok().as_deref(),
            )
        } else {
            Hooks {
                offset: 0,
                crash_at: None,
            }
        }
    })
}

// The hooks two variable values select; an unparsable offset or unknown point is ignored.
fn parse(offset: Option<&str>, crash_at: Option<&str>) -> Hooks {
    Hooks {
        offset: offset.and_then(|v| v.parse().ok()).unwrap_or(0),
        crash_at: crash_at.filter(|p| POINTS.contains(p)).map(str::to_string),
    }
}

/// Seconds since the Unix epoch, moved forward by the test offset in debug builds; `None` before the epoch.
pub fn unix_now() -> Option<u64> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    now.checked_add(hooks().offset)
}

/// Abort the process when the test crash point is `point`; does nothing otherwise and always in release builds.
pub fn crash_point(point: &str) {
    if hooks().crash_at.as_deref() == Some(point) {
        eprintln!("test crash point {point} reached; aborting");
        std::process::abort();
    }
}

/// Append one framed Peer Protocol record to the tap file, as a JSON line with its direction (`in` or `out`), stream
/// and hex bytes; does nothing unless `TALKSPHERE_TEST_RECORD_TAP` names a file, and always in release builds.
///
/// `stream` is the wire stream number, so a fixture can group a request's records. The framed bytes are exactly what the
/// application sent or received inside DATA, so they include quotes, signatures and times of that run. A failure to
/// write is ignored: the tap must never change a node's behavior.
pub fn tap_record(direction: &str, stream: u32, framed: &[u8]) {
    use std::io::Write;
    let Some(path) = tap_path() else { return };
    let line = format!(
        "{{\"direction\":\"{direction}\",\"stream\":{stream},\"hex\":\"{}\"}}\n",
        framed
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    );
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = file.write_all(line.as_bytes());
    }
}

// The tap file of this process, read once; absent in release builds.
fn tap_path() -> Option<&'static std::path::PathBuf> {
    static TAP: OnceLock<Option<std::path::PathBuf>> = OnceLock::new();
    TAP.get_or_init(|| {
        if cfg!(debug_assertions) {
            std::env::var_os(RECORD_TAP).map(Into::into)
        } else {
            None
        }
    })
    .as_ref()
}

/// Warn when either hook is active, so a node run with them is never mistaken for a normal one.
pub fn announce() {
    let hooks = hooks();
    if hooks.offset != 0 || hooks.crash_at.is_some() || tap_path().is_some() {
        tracing::warn!(
            offset_seconds = hooks.offset,
            crash_at = hooks.crash_at.as_deref().unwrap_or(""),
            "Test hooks are active: the clock, crash behavior or record tap of this node is not normal"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Offsets parse as whole seconds and anything else is ignored; only the five known points are accepted.
    #[test]
    fn variables_are_parsed_strictly() {
        assert_eq!(
            parse(Some("3600"), Some("after_commit")),
            Hooks {
                offset: 3600,
                crash_at: Some("after_commit".into())
            }
        );
        assert_eq!(
            parse(Some("-5"), Some("nowhere")),
            Hooks {
                offset: 0,
                crash_at: None
            }
        );
        assert_eq!(
            parse(None, None),
            Hooks {
                offset: 0,
                crash_at: None
            }
        );
        for point in POINTS {
            assert_eq!(parse(None, Some(point)).crash_at.as_deref(), Some(point));
        }
        // The test process sets neither variable, so the clock is the system clock and no point aborts.
        crash_point("after_commit");
        let system = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        assert!(unix_now().unwrap().abs_diff(system) <= 1);
    }
}
