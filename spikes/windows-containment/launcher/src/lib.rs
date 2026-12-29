//! The launcher of the containment spike: a `LocalSystem` service that takes requests from one
//! service account over a named pipe.

pub mod census;
pub mod config;
pub mod dispatch;
pub mod host;
pub mod logging;
pub mod plan;
pub mod sddl;
pub mod shot;
#[cfg(windows)]
pub mod win;
