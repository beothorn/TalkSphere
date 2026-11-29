//! Public File Sharing: canonical manifests, hosted immutable shares, signed catalogs, paid piece downloads and verified
//! multi-host retrieval (CR2SE Public File Sharing service version 1).
//!
//! Callers: node composition, Services registration, the requester's `node-ctl` commands and Discovery publication. See
//! [the module guide](README.md).
pub mod check;

#[cfg(target_os = "linux")]
pub mod download;

pub mod error;

#[cfg(target_os = "linux")]
pub mod host;

pub mod manifest;

pub use error::Error;

pub mod profile;

pub mod request;

pub mod response;

#[cfg(target_os = "linux")]
pub mod service;

pub mod standard;

pub mod terms;

#[cfg(target_os = "linux")]
pub mod wire;
