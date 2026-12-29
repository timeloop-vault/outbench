//! `Config::parse`.

use std::fmt::Write as _;

use service::config::{Config, ConfigError, LauncherKind};

const REQUIRED: [(&str, &str); 8] = [
    ("credential_file", "'credential'"),
    ("forge_key_file", "'forge-key'"),
    ("bundles_dir", "'bundles'"),
    ("jobs_root", "'jobs'"),
    ("scratch_root", "'scratch'"),
    ("shots_dir", "'shots'"),
    ("log_file", "'service.log'"),
    ("launcher", "'fake'"),
];

/// The required keys, but for `without`, followed by `extra`.
fn text(without: &str, extra: &str) -> String {
    let mut text = String::new();
    for (key, value) in REQUIRED {
        if key != without {
            writeln!(text, "{key} = {value}").unwrap();
        }
    }
    text + extra
}

#[test]
fn a_minimal_file_is_accepted_with_defaults() {
    let config = Config::parse(&text("", "")).unwrap();
    assert!(config.listen.ip().is_loopback());
    assert_eq!(config.listen.port(), proto::DEFAULT_PORT);
    assert_eq!(config.launcher, LauncherKind::Fake);
    assert_eq!(config.lease_secs, 60);
    assert_eq!(config.job_limit_secs, 600);
    assert_eq!(config.max_bundle_bytes, 64 << 20);
    assert_eq!(config.fake_exit_after_polls, None);
}

#[test]
fn an_ipv6_loopback_listen_is_accepted() {
    Config::parse(&text("", "listen = '[::1]:0'\n")).unwrap();
}

#[test]
fn a_listen_that_is_not_loopback_is_refused() {
    for listen in ["0.0.0.0:8765", "192.0.2.1:8765", "[::]:8765"] {
        let refused = Config::parse(&text("", &format!("listen = '{listen}'\n")));
        assert!(matches!(refused, Err(ConfigError::NotLoopback)), "{listen}");
    }
}

#[test]
fn an_unknown_field_is_refused() {
    let refused = Config::parse(&text("", "command = 'x'\n"));
    assert!(matches!(refused, Err(ConfigError::Parse(_))));
}

#[test]
fn each_missing_required_key_is_refused() {
    for (key, _) in REQUIRED {
        let refused = Config::parse(&text(key, ""));
        assert!(matches!(refused, Err(ConfigError::Parse(_))), "{key}");
    }
}

#[test]
fn times_out_of_range_are_refused() {
    for line in [
        "lease_secs = 0",
        "lease_secs = 86401",
        "job_limit_secs = 0",
        "job_limit_secs = 86401",
    ] {
        let refused = Config::parse(&text("", line));
        assert!(matches!(refused, Err(ConfigError::Seconds)), "{line}");
    }
}
