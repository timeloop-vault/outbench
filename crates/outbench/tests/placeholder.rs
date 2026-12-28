use std::process::Command;

#[test]
fn prints_name_version_and_status() {
    let output = Command::new(env!("CARGO_BIN_EXE_outbench"))
        .output()
        .expect("run the outbench binary");

    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim_end(),
        concat!(
            "outbench ",
            env!("CARGO_PKG_VERSION"),
            ": nothing is built yet"
        )
    );
}
