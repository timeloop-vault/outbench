use std::process::ExitCode;

#[cfg(windows)]
fn main() -> ExitCode {
    use std::path::PathBuf;

    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let result = match args.as_slice() {
        [mode, flag, path] if mode == "service" && flag == "--config" => {
            launcher::win::service::run(PathBuf::from(path))
        }
        [mode, flag, path] if mode == "console" && flag == "--config" => {
            launcher::win::server::run_console(&PathBuf::from(path))
        }
        // The one-shot helper has exit codes of its own and reads no config.
        [mode, flag, path] if mode == "capture" && flag == "--out" => {
            return launcher::win::capture::run(std::path::Path::new(path));
        }
        _ => {
            eprintln!("usage: ob-launcher service|console --config <path> | capture --out <path>");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("ob-launcher: {error:#}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!("Windows only");
    ExitCode::FAILURE
}
