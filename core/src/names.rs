//! Names of files: which ones Windows accepts, and which are still free.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

const DEVICES: [&str; 32] = [
    "con", "prn", "aux", "nul", "conin$", "conout$", "com0", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9",
    "lpt0", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9", "com¹", "com²", "com³", "lpt¹", "lpt²", "lpt³",
];

fn is_device(name: &str) -> bool {
    // most names are not, and this is asked about every file
    if !matches!(name.as_bytes().first().map(u8::to_ascii_lowercase), Some(b'a' | b'c' | b'l' | b'n' | b'p')) {
        return false;
    }
    let stem = name.split('.').next().unwrap_or("").trim_end().to_lowercase();
    DEVICES.contains(&stem.as_str())
}

fn is_bad(c: char) -> bool {
    matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || (c as u32) < 32
}

/// A name out of an archive made fit for this computer.
pub fn safe(name: &str) -> String {
    let mut out: String = name.chars().map(|c| if is_bad(c) { '_' } else { c }).collect();
    let kept = out.trim_end_matches([' ', '.']).len();
    if kept < out.len() {
        out.truncate(kept);
    }
    if out.is_empty() {
        return "_".into();
    }
    if is_device(&out) {
        out.insert(0, '_');
    }
    // no file system takes more than 255; some count bytes, NTFS counts UTF-16
    let long = |s: &str| if cfg!(windows) { s.encode_utf16().count() > 255 } else { s.len() > 255 };
    if long(&out) {
        let (stem, ext) = split(&out, false);
        let ext = if ext.chars().count() > 20 { "" } else { ext };
        let mut stem: String = stem.into();
        while long(&format!("{stem}{ext}")) {
            stem.pop();
        }
        return format!("{stem}{ext}");
    }
    out
}

/// What is wrong with a name somebody typed.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Flaw {
    Empty,
    /// `\ / : * ? " < > |`
    Letter,
    /// CON, NUL and others that belong to Windows.
    Taken,
    Long,
}

/// The name as it will be, without spaces around it.
pub fn typed(name: &str) -> Result<String, Flaw> {
    let name = name.trim().trim_end_matches(['.', ' ']);
    if name.is_empty() {
        return Err(Flaw::Empty);
    }
    if name.contains(is_bad) {
        return Err(Flaw::Letter);
    }
    if is_device(name) {
        return Err(Flaw::Taken);
    }
    if name.encode_utf16().count() > 255 {
        return Err(Flaw::Long);
    }
    Ok(name.into())
}

/// The name and its ending with the dot; `tar.gz` is one ending.
pub fn split(name: &str, dir: bool) -> (&str, &str) {
    if dir {
        return (name, "");
    }
    let Some(dot) = name.rfind('.').filter(|i| *i > 0) else { return (name, "") };
    let (stem, last) = (&name[..dot], &name[dot + 1..]);
    if last.is_empty() || last.contains(' ') {
        return (name, "");
    }
    if stem.len() > 4 && stem.is_char_boundary(stem.len() - 4) && stem[stem.len() - 4..].eq_ignore_ascii_case(".tar") {
        return name.split_at(dot - 4);
    }
    name.split_at(dot)
}

/// `name`, or `name (2)` and so on when it is taken.
pub fn free(folder: &Path, name: &str, dir: bool, taken: impl Fn(&Path) -> bool) -> PathBuf {
    let first = folder.join(name);
    if !taken(&first) {
        return first;
    }
    let (stem, ext) = split(name, dir);
    // «звіт (2)» is followed by «звіт (3)», not by «звіт (2) (2)»
    let (stem, from) = match stem.rsplit_once(" (").and_then(|(s, n)| Some((s, n.strip_suffix(')')?.parse::<u32>().ok()?))) {
        Some((s, n)) if n > 0 && n < 100_000 && !s.is_empty() => (s, n + 1),
        _ => (stem, 2),
    };
    (from..).map(|n| folder.join(format!("{stem} ({n}){ext}"))).find(|p| !taken(p)).unwrap()
}

// -------------------------------------------------------------------- strange names

/// Windows drops dots and spaces at the end of a name and takes some names for
/// devices. Files can have such names all the same, and then another file would
/// be meant.
fn is_strange(name: &OsStr) -> bool {
    matches!(name.as_encoded_bytes().last(), Some(b'.' | b' ')) || is_device(&name.to_string_lossy())
}

pub fn has_strange(path: &Path) -> bool {
    cfg!(windows) && path.components().any(|c| matches!(c, std::path::Component::Normal(n) if is_strange(n)))
}

/// The same path, written so that Windows takes every name in it literally.
pub fn exact(path: &Path) -> PathBuf {
    use std::path::{Component, Prefix};
    let mut parts = path.components();
    let start = match parts.next() {
        Some(Component::Prefix(p)) if has_strange(path) => match p.kind() {
            Prefix::Disk(letter) if path.has_root() => OsString::from(format!(r"\\?\{}:\", letter as char)),
            Prefix::UNC(server, share) => [r"\\?\UNC\".as_ref(), server, r"\".as_ref(), share, r"\".as_ref()].into_iter().collect(),
            _ => return path.into(),
        },
        _ => return path.into(),
    };
    parts.fold(PathBuf::from(start), |mut all, part| {
        match part {
            Component::Normal(name) => all.push(name),
            Component::ParentDir => drop(all.pop()),
            _ => {}
        }
        all
    })
}

/// What a path means: the file with exactly these names, when there is one.
pub fn real(path: &Path) -> PathBuf {
    if !has_strange(path) {
        return path.into();
    }
    Some(exact(path)).filter(|p| exists(p)).unwrap_or(path.into())
}

/// Something in a folder, by the name the folder tells.
pub fn below(folder: &Path, name: &OsStr) -> PathBuf {
    let path = folder.join(name);
    if cfg!(windows) && is_strange(name) { exact(&path) } else { path }
}

/// What it is called in a new place, where such names are not made any more.
pub fn fit(name: &OsStr) -> OsString {
    if cfg!(windows) && is_strange(name) { safe(&name.to_string_lossy()).into() } else { name.into() }
}

pub fn exists(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

/// What a folder with the insides of an archive should be called.
pub fn of_archive(name: &str) -> String {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let mut name = name;
    loop {
        let Some((stem, ext)) = name.rsplit_once('.').filter(|(s, _)| !s.is_empty()) else { break };
        let low = ext.to_ascii_lowercase();
        let part = low.strip_prefix("part").is_some_and(digits);
        let packed = ["gz", "bz2", "xz", "zst", "lz4", "lz", "lzma", "z", "br", "lzo", "bz"].contains(&low.as_str());
        name = stem;
        // letters.tar.gz, letters.7z.001, letters.part1.rar
        let next = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
        let more = (packed && (next == "tar" || next == "cpio"))
            || (digits(&low) && ["7z", "zip", "rar", "tar", "exe"].contains(&next.as_str()))
            || (!part && (low == "rar" || low == "exe") && next.strip_prefix("part").is_some_and(digits));
        if !more {
            break;
        }
    }
    safe(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn made_safe() {
        for (from, to) in [
            ("звіт.txt", "звіт.txt"),
            ("a:b?.txt", "a_b_.txt"),
            ("крапки...", "крапки"),
            (" ", "_"),
            ("..", "_"),
            ("nul", "_nul"),
            ("NUL.txt", "_NUL.txt"),
            ("con ", "_con"),
            ("Consul.txt", "Consul.txt"),
            ("a\u{7}b", "a_b"),
        ] {
            assert_eq!(safe(from), to, "{from:?}");
        }
        let long = format!("{}.docx", "ї".repeat(400));
        assert!(safe(&long).ends_with("ї.docx") && safe(&long).len() <= 510);
    }

    #[test]
    #[cfg(windows)]
    fn literal_names() {
        for (from, to) in [
            (r"C:\a\b.txt", r"C:\a\b.txt"),
            (r"C:\a.\b.txt", r"\\?\C:\a.\b.txt"),
            (r"C:\a\Nul", r"\\?\C:\a\Nul"),
            (r"C:\a\x\..\b ", r"\\?\C:\a\b "),
            (r"\\nas\фото\літо.", r"\\?\UNC\nas\фото\літо."),
            (r"\\?\C:\a.", r"\\?\C:\a."),
            (r"C:\", r"C:\"),
        ] {
            assert_eq!(exact(Path::new(from)).as_os_str(), OsStr::new(to), "{from}");
        }
        assert_eq!(fit(OsStr::new("літо.")), "літо");
        assert_eq!(fit(OsStr::new("nul")), "_nul");
    }

    #[test]
    fn typed_names() {
        assert_eq!(typed("  нова тека. "), Ok("нова тека".into()));
        assert_eq!(typed(" . "), Err(Flaw::Empty));
        assert_eq!(typed("a/b"), Err(Flaw::Letter));
        assert_eq!(typed("Aux.h"), Err(Flaw::Taken));
        assert_eq!(typed(&"a".repeat(256)), Err(Flaw::Long));
        assert_eq!(typed(".gitignore"), Ok(".gitignore".into()));
    }

    #[test]
    fn taken_names() {
        let all = ["звіт.txt", "звіт (2).txt", "a.tar.gz", "v1.2", "нотатки", ".env"];
        let next = |n: &str, dir| free(Path::new(""), n, dir, |p| all.contains(&p.to_str().unwrap())).to_str().unwrap().to_string();
        assert_eq!(next("звіт.txt", false), "звіт (3).txt");
        assert_eq!(next("звіт (2).txt", false), "звіт (3).txt");
        assert_eq!(next("a.tar.gz", false), "a (2).tar.gz");
        assert_eq!(next("v1.2", true), "v1.2 (2)");
        assert_eq!(next("нотатки", false), "нотатки (2)");
        assert_eq!(next(".env", false), ".env (2)");
        assert_eq!(next("інше.txt", false), "інше.txt");
    }

    #[test]
    fn folders_for_archives() {
        for (from, to) in [
            ("листи.zip", "листи"),
            ("листи.tar.gz", "листи"),
            ("листи.tgz", "листи"),
            ("листи.7z.001", "листи"),
            ("листи.part01.rar", "листи"),
            ("v1.2.zip", "v1.2"),
            ("звіт.docx.gz", "звіт.docx"),
            ("просто", "просто"),
            ("node.v20.tar.xz", "node.v20"),
        ] {
            assert_eq!(of_archive(from), to, "{from}");
        }
    }
}
