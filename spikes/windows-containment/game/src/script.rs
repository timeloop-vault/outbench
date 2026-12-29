//! The test script: one command per line, and the state the commands change.

use std::fmt;

/// Most rectangles kept between two `clear`s; the oldest is dropped beyond this.
const MAX_RECTS: usize = 4096;

/// A filled rectangle in client coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub color: (u8, u8, u8),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Command {
    Title(String),
    Color(u8, u8, u8),
    Rect {
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    },
    Clear,
    WaitMs(u32),
    Log,
    Loop,
    Exit(u8),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Line {
    command: Command,
    text: String,
}

/// A line that is not a valid command.
#[derive(Debug, PartialEq, Eq)]
pub struct ParseError {
    pub line: usize,
    pub reason: &'static str,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.reason)
    }
}

impl std::error::Error for ParseError {}

/// A parsed script.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Script {
    lines: Vec<Line>,
}

impl Script {
    /// Parses a whole script. Blank lines and lines starting with `#` are ignored.
    ///
    /// # Errors
    ///
    /// Returns the first line that is not a valid command.
    pub fn parse(source: &str) -> Result<Self, ParseError> {
        let source = source.strip_prefix('\u{feff}').unwrap_or(source);
        let mut lines = Vec::new();
        for (index, raw) in source.lines().enumerate() {
            let text = raw.trim();
            if text.is_empty() || text.starts_with('#') {
                continue;
            }
            let command = parse_command(text).map_err(|reason| ParseError {
                line: index + 1,
                reason,
            })?;
            lines.push(Line {
                command,
                text: text.to_owned(),
            });
        }
        Ok(Self { lines })
    }
}

fn parse_command(text: &str) -> Result<Command, &'static str> {
    let (name, rest) = text
        .split_once(char::is_whitespace)
        .map_or((text, ""), |(name, rest)| (name, rest.trim_start()));
    match name {
        "title" if !rest.is_empty() => Ok(Command::Title(rest.to_owned())),
        "log" if !rest.is_empty() => Ok(Command::Log),
        "title" | "log" => Err("missing text"),
        "color" => {
            let [r, g, b] = numbers(rest)?;
            Ok(Command::Color(r, g, b))
        }
        "rect" => {
            let [x, y, width, height] = numbers(rest)?;
            if width < 0 || height < 0 {
                return Err("negative size");
            }
            Ok(Command::Rect {
                x,
                y,
                width,
                height,
            })
        }
        "wait_ms" => {
            let [ms] = numbers(rest)?;
            Ok(Command::WaitMs(ms))
        }
        "exit" => {
            let [code] = numbers(rest)?;
            Ok(Command::Exit(code))
        }
        "clear" | "loop" if !rest.is_empty() => Err("unexpected argument"),
        "clear" => Ok(Command::Clear),
        "loop" => Ok(Command::Loop),
        _ => Err("unknown command"),
    }
}

fn numbers<T: std::str::FromStr + Copy + Default, const N: usize>(
    rest: &str,
) -> Result<[T; N], &'static str> {
    let mut words = rest.split_whitespace();
    let mut out = [T::default(); N];
    for slot in &mut out {
        let word = words.next().ok_or("missing number")?;
        *slot = word.parse().map_err(|_| "bad number")?;
    }
    if words.next().is_some() {
        return Err("unexpected argument");
    }
    Ok(out)
}

/// What the window has to do after one command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Nothing to show; go on with the next command.
    Next,
    Title(String),
    Redraw,
    Wait(u32),
    Exit(u8),
}

/// Runs a script one command at a time.
#[derive(Debug)]
pub struct Interpreter {
    script: Script,
    next: usize,
    color: (u8, u8, u8),
    rects: Vec<Rect>,
}

impl Interpreter {
    #[must_use]
    pub fn new(script: Script) -> Self {
        Self {
            script,
            next: 0,
            color: (0, 0, 0),
            rects: Vec::new(),
        }
    }

    /// The rectangles to paint, oldest first.
    #[must_use]
    pub fn rects(&self) -> &[Rect] {
        &self.rects
    }

    /// Executes the next command and returns its source text and effect.
    ///
    /// Returns `None` when the script has ended without `loop` or `exit`.
    pub fn step(&mut self) -> Option<(&str, Effect)> {
        let line = self.script.lines.get(self.next)?;
        self.next += 1;
        let effect = match &line.command {
            Command::Title(title) => Effect::Title(title.clone()),
            &Command::Color(r, g, b) => {
                self.color = (r, g, b);
                Effect::Next
            }
            &Command::Rect {
                x,
                y,
                width,
                height,
            } => {
                if self.rects.len() == MAX_RECTS {
                    self.rects.remove(0);
                }
                self.rects.push(Rect {
                    x,
                    y,
                    width,
                    height,
                    color: self.color,
                });
                Effect::Redraw
            }
            Command::Clear => {
                self.rects.clear();
                Effect::Redraw
            }
            &Command::WaitMs(ms) => Effect::Wait(ms),
            Command::Log => Effect::Next,
            Command::Loop => {
                self.next = 0;
                Effect::Next
            }
            &Command::Exit(code) => Effect::Exit(code),
        };
        Some((&line.text, effect))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(source: &str) -> Interpreter {
        Interpreter::new(Script::parse(source).unwrap())
    }

    fn effect(game: &mut Interpreter) -> Effect {
        game.step().unwrap().1
    }

    #[test]
    fn each_command_has_its_effect() {
        let mut game = run("title A  b\ncolor 1 2 3\nrect -4 5 6 7\n\
                            wait_ms 8\nlog hi # there\nclear\nexit 7");
        assert_eq!(effect(&mut game), Effect::Title("A  b".into()));
        assert_eq!(effect(&mut game), Effect::Next);
        assert_eq!(effect(&mut game), Effect::Redraw);
        let rect = Rect {
            x: -4,
            y: 5,
            width: 6,
            height: 7,
            color: (1, 2, 3),
        };
        assert_eq!(game.rects(), [rect]);
        assert_eq!(effect(&mut game), Effect::Wait(8));
        assert_eq!(game.step(), Some(("log hi # there", Effect::Next)));
        assert_eq!(effect(&mut game), Effect::Redraw);
        assert_eq!(game.rects(), []);
        assert_eq!(effect(&mut game), Effect::Exit(7));
    }

    #[test]
    fn comments_blank_lines_crlf_and_bom_are_ignored() {
        let script = Script::parse("\u{feff}# c\r\n\r\n  # d\r\n clear \r\n").unwrap();
        assert_eq!(script.lines.len(), 1);
        assert_eq!(script.lines[0].text, "clear");
    }

    #[test]
    fn ends_without_loop_or_exit() {
        let mut game = run("clear");
        assert!(game.step().is_some());
        assert_eq!(game.step(), None);
    }

    #[test]
    fn loop_goes_back_to_the_first_line() {
        let mut game = run("log a\nloop\nlog never");
        for expected in ["log a", "loop", "log a", "loop"] {
            assert_eq!(game.step().unwrap().0, expected);
        }
    }

    #[test]
    fn keeps_a_bounded_number_of_rects() {
        let mut game = run("rect 0 0 1 1\nloop");
        for _ in 0..=2 * MAX_RECTS {
            game.step();
        }
        assert_eq!(game.rects().len(), MAX_RECTS);
    }

    #[test]
    fn rejects_bad_lines_with_their_number() {
        for (bad, reason) in [
            ("jump", "unknown command"),
            ("title", "missing text"),
            ("log", "missing text"),
            ("color 1 2", "missing number"),
            ("color 1 2 256", "bad number"),
            ("rect 0 0 -1 1", "negative size"),
            ("rect 0 0 1 x", "bad number"),
            ("wait_ms -1", "bad number"),
            ("wait_ms 1 2", "unexpected argument"),
            ("exit 256", "bad number"),
            ("clear all", "unexpected argument"),
            ("loop 2", "unexpected argument"),
        ] {
            let error = Script::parse(&format!("# first\n{bad}\n")).unwrap_err();
            assert_eq!(error, ParseError { line: 2, reason }, "{bad}");
        }
    }
}
