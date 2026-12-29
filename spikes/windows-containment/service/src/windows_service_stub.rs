//! Stands in for `win/service.rs` on other systems.

use std::path::PathBuf;

use anyhow::{Result, bail};

pub fn run(_: PathBuf) -> Result<()> {
    bail!("ob-service service: Windows only")
}
