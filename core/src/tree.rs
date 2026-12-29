//! What is inside an archive, as folders and files.

use crate::seven::{prop, Handle, Value};
use std::collections::HashMap;

pub const ROOT: u32 = 0;
const NOBODY: u32 = u32::MAX;

#[derive(Debug, Default, Clone)]
pub struct Node {
    pub name: Box<str>,
    pub parent: u32,
    pub kids: Vec<u32>,
    pub dir: bool,
    /// Its number in the archive; folders are often only implied.
    pub index: Option<u32>,
    /// For folders, of everything inside. Some wrappings do not tell.
    pub size: Option<u64>,
    pub packed: u64,
    /// Milliseconds since 1970.
    pub time: Option<i64>,
    pub locked: bool,
    pub attrib: Option<u32>,
    /// Points to another file of the archive (hard) or to any path.
    pub link: Option<Link>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub to: Box<str>,
    pub hard: bool,
}

#[derive(Debug, Default)]
pub struct Tree {
    pub nodes: Vec<Node>,
    by_index: Vec<u32>,
}

pub fn parts(path: &str) -> impl Iterator<Item = &str> {
    path.split(|c| c == '/' || (cfg!(windows) && c == '\\')).filter(|p| !p.is_empty() && *p != "." && *p != "..")
}

impl Tree {
    /// `named` gives better names than the engine does, for some; `alone` is the
    /// name for a file that has none.
    pub fn read(from: &Handle, named: &[Option<String>], alone: &str) -> Self {
        let count = from.count();
        let mut tree = Self { nodes: vec![Node { dir: true, ..Default::default() }], by_index: vec![NOBODY; count as usize] };
        let mut known: HashMap<(u32, Box<str>), u32> = HashMap::new();
        let (mut last_path, mut last_dir) = (String::new(), ROOT);
        let xar = from.is("Xar");
        for index in 0..count {
            if from.get(index, prop::IS_ALT_STREAM).yes() || from.get(index, prop::IS_AUX).yes() || from.get(index, prop::IS_ANTI).yes() {
                continue;
            }
            let path = named.get(index as usize).cloned().flatten().or_else(|| from.get(index, prop::PATH).text()).unwrap_or_default();
            // what file systems keep for themselves, and what a Mac leaves everywhere
            if from.is_disk() && ["[SYSTEM]", "[SYS]", "[BOOT]"].iter().any(|own| path.starts_with(own)) {
                continue;
            }
            if path.starts_with("__MACOSX") || path.ends_with(".DS_Store") {
                continue;
            }
            let path = if xar { plain(&path) } else { path };
            let path = if path.is_empty() {
                if count == 1 { alone.to_string() } else { (index + 1).to_string() }
            } else {
                path
            };
            let dir = from.get(index, prop::IS_DIR).yes();
            let cut = path.trim_end_matches(['/', '\\']).rfind(|c| c == '/' || (cfg!(windows) && c == '\\')).map_or(0, |i| i + 1);
            if path[..cut] != last_path {
                last_path = path[..cut].to_string();
                last_dir = parts(&last_path).fold(ROOT, |at, part| tree.child(&mut known, at, part, true));
            }
            let Some(name) = parts(&path[cut..]).next() else { continue };
            let id = tree.child(&mut known, last_dir, name, dir);
            tree.by_index[index as usize] = id;
            let node = &mut tree.nodes[id as usize];
            // the same file twice means the later one is meant
            if let Some(old) = node.index.replace(index) {
                tree.by_index[old as usize] = NOBODY;
            }
            node.time = from.get(index, prop::MTIME).time();
            node.locked = from.get(index, prop::ENCRYPTED).yes();
            node.attrib = from.get(index, prop::ATTRIB).number().map(|n| n as u32);
            if !dir {
                node.size = from.get(index, prop::SIZE).number();
                node.packed = from.get(index, prop::PACK_SIZE).number().unwrap_or(0);
                let link = |id, hard| from.get(index, id).text().filter(|t| !t.is_empty()).map(|t| Link { to: t.into(), hard });
                node.link = link(prop::SYM_LINK, false).or_else(|| link(prop::HARD_LINK, true));
            }
        }
        tree.add_up();
        tree
    }

    fn child(&mut self, known: &mut HashMap<(u32, Box<str>), u32>, parent: u32, name: &str, dir: bool) -> u32 {
        let id = *known.entry((parent, name.into())).or_insert_with(|| {
            let id = self.nodes.len() as u32;
            self.nodes.push(Node { name: name.into(), parent, ..Default::default() });
            self.nodes[parent as usize].kids.push(id);
            id
        });
        self.nodes[id as usize].dir |= dir;
        id
    }

    fn add_up(&mut self) {
        // whoever is inside always comes later
        for id in (1..self.nodes.len()).rev() {
            let (size, packed, parent) = (self.nodes[id].size, self.nodes[id].packed, self.nodes[id].parent as usize);
            *self.nodes[parent].size.get_or_insert(0) += size.unwrap_or(0);
            self.nodes[parent].packed += packed;
        }
    }

    pub fn get(&self, id: u32) -> &Node {
        &self.nodes[id as usize]
    }

    pub fn at(&self, index: u32) -> Option<u32> {
        self.by_index.get(index as usize).copied().filter(|id| *id != NOBODY)
    }

    /// Windows does not care about the size of letters, so neither does this
    /// unless it has to choose.
    pub fn find(&self, parent: u32, name: &str) -> Option<u32> {
        let kids = &self.get(parent).kids;
        let exact = kids.iter().find(|k| &*self.get(**k).name == name);
        exact.or_else(|| kids.iter().find(|k| self.get(**k).name.to_lowercase() == name.to_lowercase())).copied()
    }

    /// The way from the top, with `/` between the parts.
    pub fn path(&self, mut id: u32) -> String {
        let mut names = Vec::new();
        while id != ROOT {
            names.push(&*self.get(id).name);
            id = self.get(id).parent;
        }
        names.reverse();
        names.join("/")
    }

    /// Everything from here down, parents before children.
    pub fn under(&self, id: u32) -> Vec<u32> {
        let mut all = vec![id];
        let mut at = 0;
        while at < all.len() {
            all.extend(&self.get(all[at]).kids);
            at += 1;
        }
        all
    }
}

/// XAR writes names that are not English in Base64, and the engine leaves them so.
/// Base64 has a slash among its letters, so it is not clear where a name ends.
fn plain(path: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let parts: Vec<&str> = path.split(['/', '\\']).collect();
    let mut at = 0;
    while at < parts.len() {
        let name = (at + 1..=parts.len()).find_map(|end| Some((end, decode(&parts[at..end].join("/"))?)));
        let (end, name) = name.unwrap_or((at + 1, parts[at].into()));
        out.push(name);
        at = end;
    }
    out.join("/")
}

fn decode(name: &str) -> Option<String> {
    let value = |c: u8| b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/".iter().position(|x| *x == c);
    if name.is_empty() || name.len() % 4 != 0 {
        return None;
    }
    let letters: Vec<usize> = name.trim_end_matches('=').bytes().map(value).collect::<Option<_>>()?;
    let mut bytes = Vec::new();
    for four in letters.chunks(4) {
        let n = four.iter().fold(0, |n, v| n << 6 | v) << (6 * (4 - four.len()));
        bytes.extend(&[(n >> 16) as u8, (n >> 8) as u8, n as u8][..four.len() - 1]);
    }
    String::from_utf8(bytes).ok().filter(|t| !t.is_ascii() && !t.contains(['/', '\0']))
}

/// The value of a property as text, for the few that are only shown.
pub fn text(v: Value) -> Option<String> {
    v.text().map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
}
