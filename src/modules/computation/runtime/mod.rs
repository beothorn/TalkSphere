//! The provider's runtimes: runtime pairs, the JavaScript engine, the worker process that runs it and the launcher that
//! times and stops that worker.
//!
//! Callers: input validation, the provider and the local check. Only pairs in [`INSTALLED`] can ever run; a name received
//! from a peer is never used to find or start a program.
pub mod engine;
pub mod pair;

#[cfg(target_os = "linux")]
pub mod launcher;
#[cfg(target_os = "linux")]
pub mod worker;

use pair::RuntimePair;

/// The JavaScript runtime this build carries: the language version it is advertised under.
pub const JAVASCRIPT_VERSION: &str = "ECMAScript 2024";

/// The runtime pairs this build can execute with Computation version 1 semantics.
pub fn installed() -> Vec<RuntimePair> {
    vec![RuntimePair {
        language: "javascript".into(),
        version: JAVASCRIPT_VERSION.into(),
    }]
}
