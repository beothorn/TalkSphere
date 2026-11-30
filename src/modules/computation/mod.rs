//! Computation: paid, time-bounded evaluation of requester-supplied source (CR2SE Computation version 1).
//!
//! Callers: node composition, Services registration and the requester's `node-ctl` commands. See
//! [the module guide](mod.md).
#[cfg(target_os = "linux")]
pub mod check;
#[cfg(target_os = "linux")]
pub mod completion;
pub mod error;
pub mod input;
pub mod runtime;
#[cfg(target_os = "linux")]
pub mod service;
pub mod standard;
pub mod terms;
#[cfg(target_os = "linux")]
pub mod wire;

pub use error::Error;
