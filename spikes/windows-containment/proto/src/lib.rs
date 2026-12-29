//! What the spike's programs share: pipe messages, the line codec, validated names, constants.

mod codec;
mod message;
mod name;

pub use codec::{CodecError, MAX_LINE_LEN, decode, encode, read};
pub use message::{AfterJob, AfterJobMode, Process, Request, Response};
pub use name::{CommitId, JobId, NameError, ScriptName};

/// The named pipe the launcher serves and the service connects to.
pub const PIPE_NAME: &str = r"\\.\pipe\outbench-spike-launcher";

/// The loopback port the service listens on unless its config says otherwise.
pub const DEFAULT_PORT: u16 = 8765;
