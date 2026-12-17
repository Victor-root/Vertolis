//! Sorts what the engine and Android write into the journal.

use std::collections::HashMap;
use std::fs::File;
use std::io::BufRead;
use std::io::BufReader;
use std::io::Read;
use std::thread;
use std::time::Duration;

use log::Level;

use crate::journal;

const CONNECT_ATTEMPTS: u32 = 300;
const CONNECT_PAUSE: Duration = Duration::from_millis(100);

/// Parts of Android whose lines are about drawing.
const DRAWING: [&str; 14] = [
    "BLASTBufferQueue",
    "BufferQueue",
    "Choreographer",
    "EGL",
    "Gralloc",
    "HWUI",
    "OpenGLRenderer",
    "RanchuHwc",
    "RenderThread",
    "SurfaceFlinger",
    "gfxstream",
    "hwcomposer",
    "skia",
    "vulkan",
];
/// Parts of Android that report that an app or a service has died.
const CRASHES: [&str; 8] = [
    "AndroidRuntime",
    "DEBUG",
    "am_anr",
    "am_crash",
    "am_wtf",
    "crash_dump64",
    "libc",
    "tombstoned",
];
/// The apps of Android itself and of Vertolis.
const OWN_PACKAGES: [&str; 5] = [
    "android.",
    "com.android.",
    "com.google.android.",
    "org.vertolis.",
    "system",
];

/// Reads the engine until it ends, and the messages of the kernel that it passes on.
pub fn follow_engine(output: impl Read + Send + 'static) {
    thread::spawn(move || {
        each_line(output, |line| {
            let (tag, level, message) = sort_engine_line(line);
            journal::remember(tag, level, message);
        });
    });
}

/// Reads the log of Android until it stops. The engine makes the pipe as it starts.
pub fn follow_android(pipe: String) {
    thread::spawn(move || {
        for _ in 0..CONNECT_ATTEMPTS {
            match File::open(&pipe) {
                Ok(output) => {
                    let mut sorter = AndroidLog::default();
                    return each_line(output, |line| sorter.keep(line));
                }
                Err(_) => thread::sleep(CONNECT_PAUSE),
            }
        }
        log::warn!("the log of Android cannot be read");
    });
}

fn each_line(output: impl Read, mut keep: impl FnMut(&str)) {
    let mut output = BufReader::new(output);
    let mut line = Vec::new();
    while output.read_until(b'\n', &mut line).is_ok_and(|count| count > 0) {
        let text = String::from_utf8_lossy(&line);
        if !text.trim().is_empty() {
            keep(text.trim_end());
        }
        line.clear();
    }
}

fn sort_engine_line(line: &str) -> (&'static str, Level, &str) {
    // `[   12.664672][  T420] init: starting service` comes from the kernel.
    if let Some((time, rest)) = bracketed(line)
        && time.trim_start().starts_with(|c: char| c.is_ascii_digit())
        && !time.contains('T')
    {
        let message = bracketed(rest).map_or(rest, |(_, message)| message).trim_start();
        let tag = if message.starts_with("init: ") {
            "init"
        } else {
            "kernel"
        };
        return (tag, Level::Debug, message);
    }
    // `[2026-01-31T12:00:00+00:00 WARN  crosvm::sys] message` comes from the engine.
    if let Some((header, message)) = bracketed(line) {
        let words: Vec<_> = header.split_whitespace().collect();
        if let [_, level, module] = words[..]
            && let Ok(level) = level.parse()
        {
            let tag = if module.contains("gpu") || module.contains("rutabaga") {
                "graphics"
            } else {
                "engine"
            };
            return (tag, level, message.trim_start());
        }
        // `[vk_decoder.cpp(896)] message` comes from the graphics library.
        if header.contains(".cpp(") {
            return ("graphics", Level::Debug, line);
        }
    }
    ("engine", Level::Info, line)
}

fn bracketed(line: &str) -> Option<(&str, &str)> {
    line.strip_prefix('[')?.split_once(']')
}

#[derive(Default)]
struct AndroidLog {
    /// The programs that Android started, by process.
    programs: HashMap<u32, String>,
}

impl AndroidLog {
    /// `01-31 12:00:00.000   595   612 I Choreographer: message`
    fn keep(&mut self, line: &str) {
        let Some(entry) = Entry::parse(line) else {
            return;
        };
        if entry.source == "ActivityManager"
            && let Some((process, program)) = started_program(entry.message)
        {
            self.programs.insert(process, program);
        }
        let tag = self.tag(&entry);
        if journal::is_detailed() || tag == "crash" {
            let program = self.programs.get(&entry.process).map_or("", String::as_str);
            let text = if program.is_empty() {
                format!("{}: {}", entry.source, entry.message)
            } else {
                format!("{program} {}: {}", entry.source, entry.message)
            };
            journal::remember(tag, entry.level, &text);
        }
    }

    fn tag(&self, entry: &Entry) -> &'static str {
        let is_one_of = |names: &[&str]| names.iter().any(|name| entry.source.starts_with(name));
        if is_one_of(&CRASHES) && (entry.level == Level::Error || entry.source.starts_with("am_")) {
            "crash"
        } else if entry.source == "VertolisAgent" {
            "agent"
        } else if is_one_of(&DRAWING) {
            "drawing"
        } else if self
            .programs
            .get(&entry.process)
            .is_some_and(|program| !OWN_PACKAGES.iter().any(|own| program.starts_with(own)))
        {
            "app"
        } else {
            "android"
        }
    }
}

#[derive(Debug, PartialEq)]
struct Entry<'a> {
    process: u32,
    level: Level,
    source: &'a str,
    message: &'a str,
}

impl<'a> Entry<'a> {
    fn parse(line: &'a str) -> Option<Self> {
        let mut rest = line;
        let mut word = || {
            let (word, next) = rest.trim_start().split_once(' ')?;
            rest = next;
            Some(word)
        };
        let (_date, _time) = (word()?, word()?);
        let process = word()?.parse().ok()?;
        let _thread = word()?;
        let level = match word()? {
            "E" | "F" => Level::Error,
            "W" => Level::Warn,
            "I" => Level::Info,
            _ => Level::Debug,
        };
        let (source, message) = rest.split_once(':')?;
        Some(Self {
            process,
            level,
            source: source.trim(),
            message: message.trim(),
        })
    }
}

/// `Start proc 2890:org.example.notes/u0a66 for top-activity`
fn started_program(message: &str) -> Option<(u32, String)> {
    let (process, rest) = message.strip_prefix("Start proc ")?.split_once(':')?;
    let program = rest.split(['/', ' ']).next()?;
    Some((process.parse().ok()?, program.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_lines_are_sorted_by_their_source() {
        let sorted = |line| {
            let (tag, level, message) = sort_engine_line(line);
            (tag, level, message.to_string())
        };
        assert_eq!(
            sorted("[    1.852][    T1] init: starting service 'notes'"),
            ("init", Level::Debug, "init: starting service 'notes'".into())
        );
        assert_eq!(
            sorted("[    0.000][    T0] tsc: calibrated"),
            ("kernel", Level::Debug, "tsc: calibrated".into())
        );
        assert_eq!(
            sorted("[2026-01-31T12:00:00.1+00:00 WARN  crosvm::sys::windows] slow"),
            ("engine", Level::Warn, "slow".into())
        );
        assert_eq!(sorted("[vk_decoder.cpp(12)] ready").0, "graphics");
        assert_eq!(sorted("anything else").0, "engine");
    }

    #[test]
    fn android_lines_are_read() {
        assert_eq!(
            Entry::parse("01-31 12:00:00.000   595   612 W Choreographer: Skipped 40 frames!"),
            Some(Entry {
                process: 595,
                level: Level::Warn,
                source: "Choreographer",
                message: "Skipped 40 frames!",
            })
        );
        assert_eq!(Entry::parse("--------- beginning of main"), None);
    }

    #[test]
    fn apps_of_the_user_have_their_own_tag() {
        let mut log = AndroidLog::default();
        log.keep(
            "01-31 12:00:00.000   10   10 I ActivityManager: Start proc 20:org.example.notes/u0a66 for x",
        );
        let tag = |line| log.tag(&Entry::parse(line).unwrap());
        assert_eq!(tag("01-31 12:00:00.000   20   21 I Notes: saved"), "app");
        assert_eq!(tag("01-31 12:00:00.000   10   11 I Watchdog: fine"), "android");
        assert_eq!(
            tag("01-31 12:00:00.000   20   21 E AndroidRuntime: FATAL"),
            "crash"
        );
        assert_eq!(tag("01-31 12:00:00.000   20   21 I Choreographer: x"), "drawing");
    }
}
