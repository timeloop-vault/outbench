//! Spike: the caller's test client. Sends a commit to the service as a git bundle and calls its
//! tools. Results are one JSON object per line on stdout, messages for people go to stderr.

mod args;
mod bundle;
mod commands;
mod http;
mod mcp;
mod output;
mod reply;

use std::process::ExitCode;

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let args = match args::parse(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(error) => {
            eprintln!("ob-client: {error:#}\n{}", args::USAGE);
            return ExitCode::from(2);
        }
    };
    match commands::run(args).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            // The chain can quote what the server sent.
            eprintln!("ob-client: {}", output::printable(&format!("{error:#}")));
            ExitCode::FAILURE
        }
    }
}
