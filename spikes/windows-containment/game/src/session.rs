//! One game run: the script interpreter together with its log file.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};

use crate::args::Args;
use crate::script::{Effect, Interpreter, Rect, Script};

/// Exit code for a bad command line or script.
pub const EXIT_BAD_INPUT: u8 = 2;
/// Exit code for a log that cannot be opened or written.
pub const EXIT_NO_LOG: u8 = 3;

/// The log: one counted line per call, readable by others while the game runs.
#[derive(Debug)]
struct Log {
    file: File,
    count: u64,
}

impl Log {
    fn line(&mut self, text: &str) -> io::Result<()> {
        self.count += 1;
        // One write per line, so a reader does not see a counter without its text.
        let line = format!("{} {text}\n", self.count);
        self.file.write_all(line.as_bytes())?;
        self.file.flush()
    }
}

/// A script that is ready to run.
#[derive(Debug)]
pub struct Session {
    interpreter: Interpreter,
    log: Log,
}

impl Session {
    /// Opens the log, then reads and parses the script.
    ///
    /// # Errors
    ///
    /// Returns the exit code to end with. A script problem is also written to the log.
    pub fn open(args: &Args) -> Result<Self, u8> {
        // The standard library's default share mode on Windows lets others read the file.
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&args.log)
            .map_err(|_| EXIT_NO_LOG)?;
        let mut log = Log { file, count: 0 };
        let script = std::fs::read_to_string(&args.script)
            .map_err(|error| format!("cannot read script: {error}"))
            .and_then(|source| Script::parse(&source).map_err(|error| error.to_string()));
        match script {
            Ok(script) => Ok(Self {
                interpreter: Interpreter::new(script),
                log,
            }),
            Err(message) => {
                log.line(&format!("error: {message}"))
                    .map_err(|_| EXIT_NO_LOG)?;
                Err(EXIT_BAD_INPUT)
            }
        }
    }

    /// The rectangles to paint, oldest first.
    #[must_use]
    pub fn rects(&self) -> &[Rect] {
        self.interpreter.rects()
    }

    /// Executes and logs the next command. `None` means the script has ended.
    pub fn step(&mut self) -> Option<Effect> {
        let (text, effect) = self.interpreter.step()?;
        if self.log.line(text).is_err() {
            return Some(Effect::Exit(EXIT_NO_LOG));
        }
        Some(effect)
    }
}
