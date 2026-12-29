//! What is in a folder, and looking for something in all of them.

use crate::archive::{children, Access, Archive, Archives, Found};
use crate::names;
use crate::seven::{Cancel, Error};
use crate::sys;
use crate::tree::{Node, ROOT};
use crate::work::millis;
use serde::Serialize;
use std::fs::{self, Metadata};
use std::path::{Path, PathBuf};

fn is_false(b: &bool) -> bool {
    !b
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Item {
    pub name: String,
    pub dir: bool,
    pub size: Option<u64>,
    /// Milliseconds since 1970.
    pub time: Option<i64>,
    #[serde(skip_serializing_if = "is_false")]
    pub hidden: bool,
    /// Needs a password.
    #[serde(skip_serializing_if = "is_false")]
    pub locked: bool,
    /// Lies in the cloud and would have to be fetched first.
    #[serde(skip_serializing_if = "is_false")]
    pub cloud: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub link: bool,
    /// The folder it is in, for things that were found.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Listing {
    pub path: PathBuf,
    pub items: Vec<Item>,
    pub archive: Option<About>,
}

/// What there is to say about an archive as a whole.
#[derive(Debug, Serialize)]
pub struct About {
    pub file: PathBuf,
    pub format: String,
    pub can_change: bool,
    pub hurt: bool,
    pub comment: Option<String>,
    pub files: usize,
    pub size: u64,
}

fn on_disk(name: String, about: &Metadata, path: impl Fn() -> PathBuf) -> Item {
    let bits = sys::attributes(about);
    let link = about.file_type().is_symlink();
    // what a link leads to decides how it behaves
    let target = if link { fs::metadata(path()).ok() } else { None };
    let about = target.as_ref().unwrap_or(about);
    let dir = about.is_dir();
    Item {
        dir,
        size: (!dir).then(|| about.len()),
        time: about.modified().ok().map(millis),
        hidden: bits & 2 != 0 || (cfg!(not(windows)) && name.starts_with('.')),
        locked: false,
        // offline, or to be recalled when it is read
        cloud: !dir && bits & 0x0040_1000 != 0,
        link,
        name,
        folder: None,
    }
}

fn in_archive(node: &Node) -> Item {
    Item {
        name: node.name.to_string(),
        dir: node.dir,
        size: node.size,
        time: node.time,
        hidden: false,
        locked: node.locked,
        cloud: false,
        link: node.link.is_some(),
        folder: None,
    }
}

pub fn about(file: &Path, archive: &Archive) -> About {
    About {
        file: file.into(),
        format: archive.format.clone(),
        can_change: archive.file_to_change().is_some(),
        hurt: archive.hurt,
        comment: archive.comment.clone(),
        files: archive.tree.nodes.iter().filter(|n| !n.dir).count(),
        size: archive.tree.get(ROOT).size.unwrap_or(0),
    }
}

pub fn list(archives: &Archives, path: &Path, access: &Access) -> Result<Listing, Error> {
    match archives.find(path, true, access)? {
        Found::Disk(folder) => {
            let mut items = Vec::new();
            for entry in fs::read_dir(&folder)? {
                // a file may be gone already
                let Ok(entry) = entry else { continue };
                let Ok(about) = entry.metadata() else { continue };
                items.push(on_disk(entry.file_name().to_string_lossy().into_owned(), &about, || entry.path()));
            }
            Ok(Listing { path: path.into(), items, archive: None })
        }
        Found::Inside { file, archive, node } => {
            let items = children(&archive, node).map(|(_, n)| in_archive(n)).collect();
            Ok(Listing { path: path.into(), items, archive: Some(about(&file, &archive)) })
        }
    }
}

/// One thing by its path.
pub fn item(archives: &Archives, path: &Path, access: &Access) -> Result<Item, Error> {
    match archives.find(path, false, access)? {
        Found::Disk(path) => {
            let about = fs::symlink_metadata(&path)?;
            Ok(on_disk(path.file_name().map_or(path.as_os_str(), |n| n).to_string_lossy().into_owned(), &about, || path.clone()))
        }
        Found::Inside { archive, node, .. } => Ok(in_archive(archive.tree.get(node))),
    }
}

// -------------------------------------------------------------------- looking for something

/// `звіт липень` wants both words in any order, `*.pdf` the whole name.
pub struct Query(Vec<String>);

impl Query {
    pub fn new(text: &str) -> Option<Self> {
        let words: Vec<String> = text.to_lowercase().split_whitespace().map(Into::into).collect();
        (!words.is_empty()).then_some(Self(words))
    }

    pub fn fits(&self, name: &str) -> bool {
        let name = name.to_lowercase();
        self.0.iter().all(|w| if w.contains(['*', '?']) { wild(w.as_bytes(), name.as_bytes()) } else { name.contains(w.as_str()) })
    }
}

fn wild(pattern: &[u8], name: &[u8]) -> bool {
    let (mut p, mut n, mut star) = (0, 0, None);
    while n < name.len() {
        match pattern.get(p) {
            Some(b'*') => {
                star = Some((p, n));
                p += 1;
            }
            Some(b'?') => {
                // one letter, however many bytes it takes
                n += 1;
                while n < name.len() && name[n] & 0xc0 == 0x80 {
                    n += 1;
                }
                p += 1;
            }
            Some(c) if *c == name[n] => (p, n) = (p + 1, n + 1),
            _ => match &mut star {
                Some((s, from)) => {
                    *from += 1;
                    (p, n) = (*s + 1, *from);
                }
                None => return false,
            },
        }
    }
    pattern[p..].iter().all(|c| *c == b'*')
}

/// Goes through everything below a folder, near things first, and hands over
/// what fits in small portions. Stops when told to.
pub fn search(archives: &Archives, root: &Path, query: &Query, hidden: bool, access: &Access, mut found: impl FnMut(Vec<Item>) -> bool) -> Result<(), Error> {
    let cancel = access.cancel.clone();
    match archives.find(root, true, access)? {
        Found::Disk(root) => {
            let mut left = std::collections::VecDeque::from([root]);
            let mut portion = Vec::new();
            let mut last = std::time::Instant::now();
            let mut first = true;
            while let Some(folder) = left.pop_front() {
                if cancel.is() {
                    return Err(Error::Cancelled);
                }
                for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
                    let Ok(about) = entry.metadata() else { continue };
                    let bits = sys::attributes(&about);
                    let name = entry.file_name().to_string_lossy().into_owned();
                    let secret = bits & 6 != 0 || (cfg!(not(windows)) && name.starts_with('.'));
                    if secret && !hidden {
                        continue;
                    }
                    if about.is_dir() {
                        left.push_back(names::below(&folder, &entry.file_name()));
                    }
                    if query.fits(&name) {
                        let mut item = on_disk(name, &about, || entry.path());
                        item.folder = Some(folder.to_string_lossy().into_owned());
                        portion.push(item);
                    }
                }
                // the first ones at once, the others in quiet steps
                let pause = if first { 40 } else { 300 };
                if !portion.is_empty() && (portion.len() >= 3000 || last.elapsed().as_millis() > pause) {
                    first = false;
                    last = std::time::Instant::now();
                    if !found(std::mem::take(&mut portion)) {
                        return Ok(());
                    }
                }
            }
            found(portion);
        }
        Found::Inside { archive, node, .. } => {
            let top = archive.tree.path(node).len();
            let fit = archive.tree.under(node).into_iter().skip(1).filter(|n| query.fits(&archive.tree.get(*n).name));
            let items = fit.map(|n| {
                let inside = archive.tree.path(archive.tree.get(n).parent);
                let folder = crate::tree::parts(&inside[top.min(inside.len())..]).fold(root.to_path_buf(), |p, part| p.join(part));
                Item { folder: Some(folder.to_string_lossy().into_owned()), ..in_archive(archive.tree.get(n)) }
            });
            found(items.collect());
        }
    }
    Ok(())
}

/// How big a folder is, for showing; `None` when stopped.
pub fn measure(archives: &Archives, path: &Path, cancel: &Cancel) -> Option<(u64, u64)> {
    let access = Access { cancel: cancel.clone(), ..Default::default() };
    match archives.find(path, false, &access).ok()? {
        Found::Disk(path) => crate::work::weigh(&path, cancel),
        Found::Inside { archive, node, .. } => {
            let files = archive.tree.under(node).into_iter().filter(|n| !archive.tree.get(*n).dir).count();
            Some((archive.tree.get(node).size.unwrap_or(0), files as u64))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Query;

    #[test]
    fn queries() {
        let fits = |q: &str, n: &str| Query::new(q).unwrap().fits(n);
        assert!(fits("ЗВІТ", "звіт за липень.docx") && fits("лип звіт", "Звіт за липень.docx"));
        assert!(!fits("звіт травень", "Звіт за липень.docx"));
        assert!(fits("*.pdf", "Книга.PDF") && !fits("*.pdf", "книга.pdf.zip"));
        assert!(fits("зв?т*", "звіт.txt") && fits("*", "x") && !fits("?", "xy") && fits("?", "ї"));
        assert!(fits("*а*а*", "банан а") && !fits("*z*", "банан"));
        assert!(Query::new("  ").is_none());
    }
}
