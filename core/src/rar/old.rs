//! Archives that are there already. Their files go into the next version packed as
//! they are, so a small change of a big archive takes no longer than copying it.

use super::lock::{self, Lock};
use super::{block, number, Book, Maker, Written, FILE, LOCK, MAIN, SIGNATURE};
use crate::archive::Access;
use crate::pack::{Level, Missed, Parts};
use crate::seven::{Error, Fresh};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

const SERVICE: u64 = 3;
/// Belongs to the file before it.
const CHILD: u64 = 0x20;
/// Whoever does not know what it is has to leave it out of the next version.
const PASSING: u64 = 4;
/// Several volumes, files packed together, something to mend it with, and a wish
/// that nobody changes it.
const SETTLED: u64 = 1 | 4 | 8 | 16;

struct Block {
    kind: u64,
    flags: u64,
    /// What only this kind of block has, and what any block may have besides.
    body: Vec<u8>,
    extra: Vec<u8>,
    /// Where it is in the archive, how long its head is there, and its data.
    at: u64,
    head: u64,
    data: u64,
}

/// Takes a number off the beginning.
fn take(from: &mut &[u8]) -> Option<u64> {
    let mut n = 0;
    for shift in (0..64).step_by(7) {
        let (byte, rest) = from.split_first()?;
        *from = rest;
        n |= (*byte as u64 & 127) << shift;
        if *byte < 128 {
            return Some(n);
        }
    }
    None
}

/// Everything a block tells besides, each with its kind in front.
fn records(mut extra: &[u8]) -> Vec<&[u8]> {
    let mut all = Vec::new();
    while let Some((record, rest)) = take(&mut extra).and_then(|n| extra.split_at_checked(n as usize)) {
        all.push(record);
        extra = rest;
    }
    all
}

impl Block {
    fn read(whole: &[u8], at: u64, head: u64) -> Option<Self> {
        let sum = u32::from_le_bytes(whole[..4].try_into().ok()?);
        let mut inner = &whole[4..];
        if crc32fast::hash(inner) != sum {
            return None;
        }
        take(&mut inner)?;
        let kind = take(&mut inner)?;
        let flags = take(&mut inner)?;
        let extra = if flags & super::EXTRA != 0 { take(&mut inner)? } else { 0 };
        let data = if flags & super::DATA != 0 { take(&mut inner)? } else { 0 };
        let (body, extra) = inner.split_at_checked(inner.len().checked_sub(extra as usize)?)?;
        Some(Self { kind, flags, body: body.into(), extra: extra.into(), at, head, data })
    }

    /// The size and the name of a file, and where the name is told.
    fn file(&self) -> Option<(u64, String, usize)> {
        let mut rest = &self.body[..];
        let flags = take(&mut rest)?;
        let size = take(&mut rest)?;
        take(&mut rest)?;
        rest = rest.get((flags & 2) as usize * 2 + (flags & 4) as usize..)?;
        take(&mut rest)?;
        take(&mut rest)?;
        let at = self.body.len() - rest.len();
        let long = take(&mut rest)? as usize;
        Some((size, String::from_utf8_lossy(rest.get(..long)?).into_owned(), at))
    }

    /// The head it has under another name.
    fn renamed(&self, name: &str) -> Option<Vec<u8>> {
        let mut body = self.body[..self.file()?.2].to_vec();
        number(name.len() as u64, 1, &mut body);
        body.extend(name.as_bytes());
        Some(block(self.kind, self.flags & !(super::EXTRA | super::DATA), &self.extra, Some((self.data, 1)), &body))
    }
}

struct Old {
    file: BufReader<File>,
    at: u64,
    /// Closes the heads.
    lock: Option<Lock>,
    main: Block,
}

impl Old {
    /// `None` when it is none of the archives that can be changed.
    fn open(path: &Path, password: Option<&str>) -> io::Result<Option<Self>> {
        let mut file = BufReader::new(File::open(path)?);
        let mut start = [0; SIGNATURE.len()];
        if file.read_exact(&mut start).is_err() || start != SIGNATURE {
            return Ok(None);
        }
        let mut at = SIGNATURE.len() as u64;
        let Some(mut main) = next(&mut file, at, None)? else { return Ok(None) };
        let mut lock = None;
        if main.kind == LOCK {
            at += main.head;
            lock = password.and_then(|p| Lock::known(p, &main.body, false));
            let Some(first) = lock.as_ref().and_then(|l| next(&mut file, at, Some(l)).transpose()).transpose()? else { return Ok(None) };
            main = first;
        }
        let settled = take(&mut &main.body[..]).is_none_or(|flags| flags & SETTLED != 0);
        Ok((main.kind == MAIN && !settled).then(|| Self { at: at + main.head, file, lock, main }))
    }

    /// All the blocks up to the end.
    fn blocks(&mut self) -> io::Result<Option<Vec<Block>>> {
        let mut all = Vec::new();
        loop {
            if self.file.fill_buf()?.is_empty() {
                return Ok(Some(all));
            }
            let Some(block) = next(&mut self.file, self.at, self.lock.as_ref())? else { return Ok(None) };
            if block.kind == super::END {
                return Ok(Some(all));
            }
            self.at += block.head + block.data;
            self.file.seek_relative(block.data as i64)?;
            all.push(block);
        }
    }
}

/// Reads the head that begins here.
fn next(file: &mut BufReader<File>, at: u64, lock: Option<&Lock>) -> io::Result<Option<Block>> {
    const MOST: u64 = 4 << 20;
    let mut cipher = None;
    let mut whole;
    if let Some(lock) = lock {
        let mut iv = [0; 16];
        file.read_exact(&mut iv)?;
        whole = vec![0; 16];
        file.read_exact(&mut whole)?;
        lock::open(cipher.insert(lock.opener(&iv)), &mut whole);
    } else {
        whole = vec![0; 7];
        file.read_exact(&mut whole)?;
    }
    let mut rest = &whole[4..];
    let Some(size) = take(&mut rest).filter(|s| *s < MOST) else { return Ok(None) };
    let size = whole.len() - rest.len() + size as usize;
    let more = if lock.is_some() { size.next_multiple_of(16) } else { size };
    let have = whole.len();
    if more > have {
        whole.resize(more, 0);
        file.read_exact(&mut whole[have..])?;
        if let Some(cipher) = &mut cipher {
            lock::open(cipher, &mut whole[have..]);
        }
    }
    let head = whole.len() as u64 + if lock.is_some() { 16 } else { 0 };
    if size > whole.len() {
        return Ok(None);
    }
    whole.truncate(size);
    Ok(Block::read(&whole, at, head))
}

/// Can files be put into this archive and taken away?
pub fn may_change(path: &Path, password: Option<&str>) -> bool {
    matches!(Old::open(path, password), Ok(Some(_)))
}

pub struct Next<'a> {
    /// The numbers of files as 7-Zip counts them, and how many there are.
    pub gone: &'a HashSet<u32>,
    pub names: &'a HashMap<u32, String>,
    pub count: u32,
    pub fresh: Vec<Fresh>,
    /// For the new files, when the old ones have one.
    pub password: Option<String>,
}

/// Writes the next version of an archive. Tells what is in it, how many of that was
/// there before, and what could not be read.
pub fn change(path: &Path, what: Next, parts: &Parts, access: &Access) -> Result<(Written, usize, Missed), Error> {
    let strange = || Error::Engine(0);
    let password = what.password.as_deref().filter(|p| !p.is_empty());
    let mut old = Old::open(path, password)?.ok_or_else(strange)?;
    let blocks = old.blocks()?.ok_or_else(strange)?;
    let hide = old.lock.is_some();
    // the new files take the password of the old ones, not just any
    if let Some(p) = password {
        let locks = |b: &Block| records(&b.extra).into_iter().find_map(|r| Some(r.strip_prefix(&[1])?.to_vec()));
        if blocks.iter().filter(|b| b.kind == FILE).find_map(locks).is_some_and(|l| Lock::known(p, &l, true).is_none()) {
            return Err(Error::Password { wrong: true });
        }
    }
    let lock = match old.lock.take() {
        Some(lock) => Some(lock),
        None => password.map(Lock::new).transpose()?,
    };
    let mut written = Written::new();
    let mut steps: Vec<(Option<Vec<u8>>, &Block)> = Vec::new();
    let (mut index, mut stays) = (0, true);
    for block in &blocks {
        if block.kind != FILE && block.kind != SERVICE {
            if block.flags & PASSING == 0 {
                return Err(strange());
            }
            continue;
        }
        let (size, name, _) = block.file().ok_or_else(strange)?;
        if block.kind == SERVICE && matches!(name.as_str(), "QO" | "RR") {
            continue; // these tell where things were
        }
        if block.kind == FILE {
            stays = !what.gone.contains(&index);
        }
        let mut head = None;
        let mut stay = stays || block.kind == SERVICE && block.flags & CHILD == 0;
        // streams of files are counted like files
        if block.kind == FILE || name == "STM" {
            stay = stays && !what.gone.contains(&index);
            if stay {
                let new = what.names.get(&index);
                head = new.map(|n| block.renamed(n).ok_or_else(strange)).transpose()?;
                written.push((new.cloned().unwrap_or(name), size));
            }
            index += 1;
        }
        if stay {
            steps.push((head, block));
        }
    }
    if index != what.count {
        return Err(strange());
    }
    // where the list of files was does not matter any more
    let mut about = Vec::new();
    for record in records(&old.main.extra).into_iter().filter(|r| r.first() != Some(&1)) {
        number(record.len() as u64, 1, &mut about);
        about.extend(record);
    }
    let mut book = Book::new(parts, lock, hide, &about)?;
    let mut done = 0;
    let total = steps.iter().map(|(_, b)| b.head + b.data).sum::<u64>() + what.fresh.iter().map(|f| f.size).sum::<u64>();
    let mut data = vec![0; 1 << 20];
    for (head, block) in steps {
        let (mut from, to) = (block.at, block.at + block.head + block.data);
        if let Some(head) = head {
            let head = book.close_head(head)?;
            book.write(&head)?;
            from += block.head;
        }
        old.file.seek(SeekFrom::Start(from))?;
        while from < to {
            let n = data.len().min((to - from) as usize);
            old.file.read_exact(&mut data[..n])?;
            book.write(&data[..n])?;
            (from, done) = (from + n as u64, done + n as u64);
            if !(access.tick)(done, total) || access.cancel.is() {
                return Err(Error::Cancelled);
            }
        }
    }
    let before = written.len();
    let mut maker = Maker::new(book, Level::Normal, (done, total), access);
    let missed = maker.all(&what.fresh)?;
    written.extend(maker.written);
    Ok((written, before, missed))
}
