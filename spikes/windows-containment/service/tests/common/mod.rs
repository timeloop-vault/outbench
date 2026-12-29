//! A service of its own for each test: every file and folder sits in one temporary directory.

use std::fs;
use std::sync::Arc;

use service::Service;
use service::config::Config;
use tempfile::TempDir;

/// Clearly fake.
pub const TOKEN: &str = "sk-test-not-a-real-key";

pub struct Env {
    /// Deletes everything when the test is over.
    _root: TempDir,
    pub config: Config,
}

impl Env {
    pub fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let path = |name: &str| root.path().join(name).display().to_string();
        fs::write(path("credential"), format!("{TOKEN}\n")).unwrap();
        fs::write(path("forge-key"), "sk-test-not-a-forge-key\n").unwrap();
        // Literal TOML strings, so that Windows paths need no escaping.
        let text = format!(
            "listen = '127.0.0.1:0'\nlauncher = 'fake'\n\
             credential_file = '{}'\nforge_key_file = '{}'\nbundles_dir = '{}'\n\
             jobs_root = '{}'\nscratch_root = '{}'\nshots_dir = '{}'\nlog_file = '{}'\n",
            path("credential"),
            path("forge-key"),
            path("bundles"),
            path("jobs"),
            path("scratch"),
            path("shots"),
            path("service.log"),
        );
        let config = Config::parse(&text).unwrap();
        Self {
            _root: root,
            config,
        }
    }

    pub fn service(&self) -> Arc<Service> {
        Service::new(self.config.clone()).unwrap()
    }
}
