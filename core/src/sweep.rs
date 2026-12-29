//! What has been lying in a folder for so long that nobody needs it any more.
//!
//! The dates of files alone do not tell how long they have been there: what is
//! moved in from elsewhere keeps its old ones. So it is written down when each
//! thing was first seen. A folder is one thing, as young as the youngest in it.

use crate::{names, sys};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const DAY: u64 = 86_400;

/// What is known about the folder. All times are in seconds since 1970.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Ledger {
    pub folder: PathBuf,
    /// When it was looked at last, 0 when never.
    pub last: u64,
    /// It has been said what is to become of all that was there from before.
    pub agreed: bool,
    things: HashMap<String, Thing>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Thing {
    /// Since when it counts: it came, or something was changed, or it was given more time.
    since: u64,
    /// Another thing under the same name has another mark.
    mark: (u64, u64),
    /// It does not fit into the bin, and that has been told already.
    #[serde(default)]
    kept: bool,
}

/// Something whose time has come.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Old {
    pub name: String,
    pub dir: bool,
    pub size: u64,
    pub since: u64,
}

pub fn seconds(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// When it was made or changed, whichever is later. A date out of the future tells nothing.
fn newest(about: &Metadata, now: u64) -> u64 {
    let dates = [about.created().ok(), about.modified().ok()];
    dates.into_iter().flatten().map(seconds).filter(|t| *t <= now + DAY).max().unwrap_or(now).min(now)
}

fn mark(about: &Metadata) -> (u64, u64) {
    let of = |t: io::Result<SystemTime>| t.map_or(0, seconds);
    if about.is_dir() { (0, of(about.created())) } else { (about.len(), of(about.modified())) }
}

/// What is hidden, belongs to the system, lies in the cloud or only leads
/// elsewhere is not something that was downloaded.
fn counts(name: &str, about: &Metadata) -> bool {
    let bits = sys::attributes(about);
    !about.file_type().is_symlink() && bits & 0x0040_1006 == 0 && !(cfg!(not(windows)) && name.starts_with('.'))
}

/// The newest date in a folder and how much there is in it.
fn inside(folder: &Path, now: u64) -> (u64, u64) {
    let (mut young, mut bytes) = (0, 0);
    let mut left = vec![folder.to_path_buf()];
    while let Some(folder) = left.pop() {
        // what cannot be looked into may be anything: it is taken for new
        let Ok(entries) = fs::read_dir(&folder) else { return (now, bytes) };
        for entry in entries {
            let Ok((name, about)) = entry.and_then(|e| Ok((e.file_name(), e.metadata()?))) else { return (now, bytes) };
            young = young.max(newest(&about, now));
            if about.is_dir() {
                left.push(names::below(&folder, &name));
            } else {
                bytes += about.len();
            }
        }
    }
    (young, bytes)
}

impl Ledger {
    pub fn of(folder: &Path) -> Self {
        Self { folder: folder.into(), ..Default::default() }
    }

    /// Looks at what is there now and tells what has been there for longer than a month.
    pub fn look(&mut self, now: u64, month: u64) -> io::Result<Vec<Old>> {
        let first = self.last == 0;
        let gap = now.checked_sub(self.last);
        let mut things = HashMap::new();
        let mut old = Vec::new();
        for entry in fs::read_dir(&self.folder)? {
            let Ok(entry) = entry else { continue };
            let (Ok(name), Ok(about)) = (entry.file_name().into_string(), entry.metadata()) else { continue };
            if !counts(&name, &about) {
                continue;
            }
            let mark = mark(&about);
            let mut thing = match self.things.get(&name) {
                Some(known) if known.mark == mark => known.clone(),
                // what was there before anybody looked is as old as it says
                _ => Thing { since: if first { newest(&about, now) } else { now }, mark, kept: false },
            };
            thing.since = thing.since.min(now);
            let mut size = about.len();
            if about.is_dir() && now - thing.since > month {
                let (young, bytes) = inside(&names::below(&self.folder, entry.file_name().as_os_str()), now);
                thing.since = thing.since.max(young);
                size = bytes;
            }
            if now - thing.since > month && !thing.kept {
                old.push(Old { name: name.clone(), dir: about.is_dir(), size, since: thing.since });
            }
            things.insert(name, thing);
        }
        self.things = things;
        self.last = now;
        // The clock may have jumped, or the computer was off for weeks. Then nothing
        // is done at once: by the next time a wrong clock will have been set right.
        if !first && !gap.is_some_and(|g| g <= month + 10 * DAY) {
            old.clear();
        }
        old.sort_by(|a, b| a.since.cmp(&b.since).then_with(|| a.name.cmp(&b.name)));
        Ok(old)
    }

    /// Everything that is there may stay for another month.
    pub fn give_time(&mut self, now: u64) {
        self.things.values_mut().for_each(|t| t.since = now);
    }

    /// What went away is forgotten, so that it is new again when it is brought back.
    /// What the bin did not take stays without being asked about any more.
    pub fn went(&mut self, all: &[String], too_big: &[String]) {
        for name in all {
            if too_big.contains(name) {
                self.things.entry(name.clone()).and_modify(|t| t.kept = true);
            } else if !names::exists(&names::below(&self.folder, name.as_ref())) {
                self.things.remove(name);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const MONTH: u64 = 30 * DAY;

    struct Place(tempfile::TempDir, Ledger, u64);
    impl Place {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let ledger = Ledger::of(dir.path());
            Self(dir, ledger, seconds(SystemTime::now()) + 5)
        }
        fn put(&self, name: &str, text: &str) {
            let path = self.0.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        /// Changed on a day after the beginning, or before it.
        fn date(&self, name: &str, day: i64) {
            let at = UNIX_EPOCH + Duration::from_secs(self.2.checked_add_signed(day * DAY as i64).unwrap());
            fs::File::options().write(true).open(self.0.path().join(name)).unwrap().set_modified(at).unwrap();
        }
        fn look(&mut self, day: u64) -> Vec<String> {
            let mut names: Vec<_> = self.1.look(self.2 + day * DAY, MONTH).unwrap().into_iter().map(|o| o.name).collect();
            names.sort();
            names
        }
    }

    #[test]
    fn a_month_from_when_it_came() {
        let mut p = Place::new();
        p.put("перший.pdf", "1");
        assert!(p.look(0).is_empty());
        p.put("другий.zip", "2");
        // moved in from somewhere, and very old by its date
        p.put("давній.doc", "3");
        p.date("давній.doc", -700);
        assert!(p.look(12).is_empty());
        assert!(p.look(29).is_empty());
        assert_eq!(p.look(31), ["перший.pdf"]);
        assert_eq!(p.look(42), ["перший.pdf"]);
        assert_eq!(p.look(43), ["давній.doc", "другий.zip", "перший.pdf"]);
    }

    #[test]
    fn what_was_there_before_is_as_old_as_it_says() {
        let mut p = Place::new();
        p.put("a.txt", "a");
        p.put("папка/b.txt", "b");
        // nobody had looked for five weeks since they were made
        assert_eq!(p.look(35), ["a.txt", "папка"]);
        p.1.give_time(p.2 + 35 * DAY);
        assert!(p.look(36).is_empty() && p.look(65).is_empty());
        assert_eq!(p.look(66), ["a.txt", "папка"]);
    }

    #[test]
    fn a_change_gives_a_new_month() {
        let mut p = Place::new();
        p.put("нотатки.txt", "1");
        p.put("проєкт/старе.txt", "1");
        p.put("проєкт/глибоко/нове.txt", "1");
        p.look(0);
        p.put("нотатки.txt", "12");
        p.date("нотатки.txt", 20);
        p.date("проєкт/глибоко/нове.txt", 25);
        p.look(20);
        assert!(p.look(35).is_empty());
        assert_eq!(p.look(51), ["нотатки.txt"]);
        // the folder goes whole, once nothing in it is young
        assert_eq!(p.look(56), ["нотатки.txt", "проєкт"]);
    }

    #[test]
    fn another_thing_under_the_same_name() {
        let mut p = Place::new();
        p.put("setup.exe", "old");
        p.look(0);
        p.put("setup.exe", "newer");
        p.date("setup.exe", -90);
        p.look(20);
        assert!(p.look(40).is_empty());
        assert_eq!(p.look(51), ["setup.exe"]);
    }

    #[test]
    fn a_clock_that_jumps() {
        let mut p = Place::new();
        p.put("a.txt", "a");
        p.look(0);
        assert!(p.look(4000).is_empty(), "nothing at once");
        assert!(p.look(1).is_empty(), "the clock was set right");
        assert!(p.look(2).is_empty() && p.look(29).is_empty());
        assert_eq!(p.look(35), ["a.txt"]);
        // off for ten weeks: the second look is believed
        assert!(p.look(110).is_empty());
        assert_eq!(p.look(111), ["a.txt"]);
    }

    #[test]
    fn leaves_what_was_not_downloaded() {
        let mut p = Place::new();
        for name in ["desktop.ini", ".прихований", "звичайний"] {
            p.put(name, "x");
        }
        sys::set_attributes(&p.0.path().join("desktop.ini"), 6).unwrap();
        #[cfg(not(windows))]
        {
            fs::remove_file(p.0.path().join("desktop.ini")).unwrap();
            std::os::unix::fs::symlink("/", p.0.path().join("посилання")).unwrap();
        }
        sys::set_attributes(&p.0.path().join(".прихований"), 2).unwrap();
        assert_eq!(p.look(40), ["звичайний"]);
    }

    #[test]
    fn brought_back_it_is_new() {
        let mut p = Place::new();
        p.put("a.txt", "a");
        p.put("завеликий.mkv", "b");
        assert_eq!(p.look(40), ["a.txt", "завеликий.mkv"]);
        fs::remove_file(p.0.path().join("a.txt")).unwrap();
        p.1.went(&["a.txt".into(), "завеликий.mkv".into()], &["завеликий.mkv".into()]);
        p.put("a.txt", "a");
        assert!(p.look(41).is_empty(), "and what does not fit is not asked about again");
        assert!(p.look(70).is_empty());
        assert_eq!(p.look(72), ["a.txt"]);
        // it survives being written down
        let text = serde_json::to_string(&p.1).unwrap();
        p.1 = serde_json::from_str(&text).unwrap();
        assert_eq!(p.look(73), ["a.txt"]);
    }
}
