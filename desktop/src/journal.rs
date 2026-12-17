//! What Vertolis, its engine and Android say, kept so that a window can sort it.
//!
//! Each line has a tag, one word for the part that wrote it, so that a user can send exactly the parts
//! that matter. Each tag has its own room: the thousands of lines of one never push out the few of
//! another.

use std::collections::BTreeMap;
use std::collections::VecDeque;
use std::fmt::Write as _;
use std::fs::File;
use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::Path;
use std::path::PathBuf;
use std::sync::LazyLock;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::OnceLock;
use std::sync::PoisonError;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::Duration;

use log::Level;
use log::LevelFilter;
use log::Log;
use log::Metadata;
use log::Record;
use serde::Deserialize;
use serde::Serialize;
use windows::Win32::System::SystemInformation::GetLocalTime;

const KEPT_PER_TAG: usize = 4000;
const LONGEST_LINE: usize = 4096;
/// What a reply can hold, well under the limit of a message once written as JSON.
const LONGEST_REPLY: usize = 400_000;
const LARGEST_FILE: u64 = 20 << 20;
const FLUSH_PAUSE: Duration = Duration::from_secs(1);

/// The parts of this program, by module. The first that matches wins.
const TAGS: [(&str, &str); 20] = [
    ("vertolis::adb", "adb"),
    ("vertolis::agent", "link"),
    ("vertolis::android", "start"),
    ("vertolis::cover", "window"),
    ("vertolis::desktop", "window"),
    ("vertolis::disk", "start"),
    ("vertolis::engine", "engine"),
    ("vertolis::hardware", "computer"),
    ("vertolis::installer", "install"),
    ("vertolis::keyboard", "keyboard"),
    ("vertolis::library", "install"),
    ("vertolis::network", "network"),
    ("vertolis::notifications", "notifications"),
    ("vertolis::performance", "performance"),
    ("vertolis::placement", "window"),
    ("vertolis::preferences", "settings"),
    ("vertolis::relay", "network"),
    ("vertolis::session", "window"),
    ("vertolis::settings", "settings"),
    ("vertolis::shell", "install"),
];
const OTHER: &str = "vertolis";

#[derive(Clone, Serialize)]
struct Line {
    /// Grows by one with each line, whatever its tag.
    number: u64,
    /// The local time, to the millisecond.
    at: String,
    level: &'static str,
    tag: &'static str,
    message: String,
}

#[derive(Default)]
struct Journal {
    last_number: u64,
    lines: BTreeMap<&'static str, VecDeque<Line>>,
    file: Option<mpsc::Sender<String>>,
}

static JOURNAL: LazyLock<Mutex<Journal>> = LazyLock::new(Mutex::default);
static DETAILED: AtomicBool = AtomicBool::new(false);

/// What a window asks for.
#[derive(Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Wanted {
    /// Every tag if empty.
    pub tags: Vec<String>,
    /// Words separated by commas. A line must have one of them.
    pub holding: String,
    /// Only the lines that came after this one.
    pub after: u64,
    /// The most recent ones are kept.
    pub most: usize,
}

/// Keeps everything from now on, in memory and in a file. Only the background program does.
pub fn start(path: &Path, detailed: bool) {
    let (sender, lines) = mpsc::channel();
    let path = path.to_path_buf();
    std::thread::spawn(move || write_file(&path, &lines));
    journal().file = Some(sender);
    set_detailed(detailed);
    static LOGGER: OnceLock<Logger> = OnceLock::new();
    let _ = log::set_logger(LOGGER.get_or_init(|| Logger));
}

/// Details cost time and room, so the user turns them on to look into a problem.
pub fn set_detailed(detailed: bool) {
    DETAILED.store(detailed, Ordering::Relaxed);
    log::set_max_level(if detailed {
        LevelFilter::Debug
    } else {
        LevelFilter::Info
    });
}

pub fn is_detailed() -> bool {
    DETAILED.load(Ordering::Relaxed)
}

struct Logger;

impl Log for Logger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.target().starts_with(OTHER)
    }

    fn log(&self, record: &Record) {
        if self.enabled(record.metadata()) {
            let tag = TAGS
                .iter()
                .find(|(module, _)| record.target().starts_with(module))
                .map_or(OTHER, |(_, tag)| tag);
            remember(tag, record.level(), &record.args().to_string());
        }
    }

    fn flush(&self) {}
}

pub fn remember(tag: &'static str, level: Level, message: &str) {
    let mut journal = journal();
    journal.last_number += 1;
    let line = Line {
        number: journal.last_number,
        at: local_time(),
        level: match level {
            Level::Error => "error",
            Level::Warn => "warn",
            Level::Info => "info",
            Level::Debug | Level::Trace => "debug",
        },
        tag,
        message: as_one_line(message),
    };
    if let Some(file) = &journal.file {
        let _ = file.send(as_text(&line));
    }
    let kept = journal.lines.entry(tag).or_default();
    if kept.len() == KEPT_PER_TAG {
        kept.pop_front();
    }
    kept.push_back(line);
}

/// The lines for a window, with every tag and how many lines it has.
pub fn view(wanted: &Wanted) -> serde_json::Value {
    let journal = journal();
    let tags: Vec<_> = journal
        .lines
        .iter()
        .map(|(tag, lines)| serde_json::json!({"name": tag, "lines": lines.len()}))
        .collect();
    serde_json::json!({
        "detailed": is_detailed(),
        "last": journal.last_number,
        "tags": tags,
        "lines": journal.select(wanted),
    })
}

/// The same lines as text to paste, after what is worth knowing about this computer.
pub fn text(wanted: &Wanted, computer: &str) -> String {
    let lines = journal().select(wanted);
    let mut text = format!("vertolis {}\n{computer}\n", env!("VERTOLIS_VERSION"));
    let filter = wanted.tags.join(", ");
    let _ = writeln!(
        text,
        "tags: {}, words: {}, detailed: {}, lines: {}\n",
        if filter.is_empty() { "all" } else { &filter },
        if wanted.holding.is_empty() {
            "all"
        } else {
            &wanted.holding
        },
        is_detailed(),
        lines.len()
    );
    let mut repeated = 0;
    for (index, line) in lines.iter().enumerate() {
        let is_same = |other: &Line| (other.tag, &other.message) == (line.tag, &line.message);
        if lines.get(index + 1).is_some_and(is_same) {
            repeated += 1;
            continue;
        }
        text.push_str(as_text(line).trim_end());
        if repeated > 0 {
            let _ = write!(text, " (x{})", repeated + 1);
            repeated = 0;
        }
        text.push('\n');
    }
    text
}

/// So that what is copied after a test is only about that test.
pub fn forget() {
    journal().lines.clear();
}

impl Journal {
    fn select(&self, wanted: &Wanted) -> Vec<Line> {
        let words: Vec<_> = wanted
            .holding
            .split(',')
            .map(|word| word.trim().to_lowercase())
            .filter(|word| !word.is_empty())
            .collect();
        let has_word = |line: &Line| {
            let message = line.message.to_lowercase();
            words.is_empty() || words.iter().any(|word| message.contains(word))
        };
        let mut lines: Vec<&Line> = self
            .lines
            .iter()
            .filter(|(tag, _)| wanted.tags.is_empty() || wanted.tags.iter().any(|wanted| wanted == *tag))
            .flat_map(|(_, lines)| lines.iter().rev().take_while(|line| line.number > wanted.after))
            .filter(|line| has_word(line))
            .collect();
        lines.sort_unstable_by_key(|line| std::cmp::Reverse(line.number));
        let mut room = LONGEST_REPLY;
        let mut kept: Vec<_> = lines
            .into_iter()
            .take(wanted.most)
            .take_while(|line| {
                room = room.saturating_sub(line.message.len() + 100);
                room > 0
            })
            .cloned()
            .collect();
        kept.reverse();
        kept
    }
}

fn journal() -> MutexGuard<'static, Journal> {
    JOURNAL.lock().unwrap_or_else(PoisonError::into_inner)
}

fn as_text(line: &Line) -> String {
    format!("{} {:<5} [{}] {}\n", line.at, line.level, line.tag, line.message)
}

/// A message that could start a line of its own would pass for another one.
fn as_one_line(message: &str) -> String {
    let mut line: String = message
        .trim_end()
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(LONGEST_LINE)
        .collect();
    if line.len() < message.trim_end().len() && line.chars().count() == LONGEST_LINE {
        line.push_str(" [cut]");
    }
    line
}

fn local_time() -> String {
    // SAFETY: trivially safe.
    let now = unsafe { GetLocalTime() };
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        now.wHour, now.wMinute, now.wSecond, now.wMilliseconds
    )
}

/// Survives a crash of this program. The previous file is kept beside the current one.
fn write_file(path: &Path, lines: &mpsc::Receiver<String>) {
    let previous = |path: &Path| -> PathBuf { path.with_extension("previous.log") };
    let _ = std::fs::rename(path, previous(path));
    let mut file = create(path);
    let mut size = 0;
    while let Ok(first) = lines.recv() {
        let mut text = first;
        // Lines often come by the hundred, one write for all of them is enough.
        std::thread::sleep(FLUSH_PAUSE);
        text.extend(lines.try_iter());
        size += text.len() as u64;
        if let Some(file) = &mut file {
            let _ = file.write_all(text.as_bytes());
        }
        if size > LARGEST_FILE {
            drop(file.take());
            let _ = std::fs::rename(path, previous(path));
            file = create(path);
            size = 0;
        }
    }
}

fn create(path: &Path) -> Option<File> {
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Journal {
        let mut journal = Journal::default();
        for (number, tag, message) in [
            (1, "window", "opened"),
            (2, "link", "Round trip 2 ms"),
            (3, "window", "resized"),
            (4, "link", "lost"),
        ] {
            journal.lines.entry(tag).or_default().push_back(Line {
                number,
                at: String::new(),
                level: "info",
                tag,
                message: message.into(),
            });
        }
        journal
    }

    fn numbers(wanted: &Wanted) -> Vec<u64> {
        sample()
            .select(wanted)
            .into_iter()
            .map(|line| line.number)
            .collect()
    }

    #[test]
    fn lines_of_all_tags_come_in_order() {
        let wanted = Wanted {
            most: 10,
            ..Wanted::default()
        };
        assert_eq!(numbers(&wanted), [1, 2, 3, 4]);
    }

    #[test]
    fn the_most_recent_lines_are_kept() {
        let wanted = Wanted {
            most: 2,
            ..Wanted::default()
        };
        assert_eq!(numbers(&wanted), [3, 4]);
    }

    #[test]
    fn filters_add_up() {
        let wanted = Wanted {
            tags: vec!["link".into()],
            holding: "round, resized".into(),
            after: 1,
            most: 10,
        };
        assert_eq!(numbers(&wanted), [2]);
    }

    #[test]
    fn a_message_stays_on_its_line() {
        assert_eq!(as_one_line("one\ntwo\r\n"), "one two");
        assert!(as_one_line(&"é".repeat(LONGEST_LINE + 1)).ends_with("é [cut]"));
        assert_eq!(as_one_line(&"é".repeat(10)), "é".repeat(10));
    }
}
