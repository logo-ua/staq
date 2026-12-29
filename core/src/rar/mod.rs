//! RAR archives, written from RARLAB's own description of the format 5.0
//! (rarlab.com/technote.htm). How the data itself is packed is in `press`.

mod lock;
mod old;
mod press;

pub use old::{change, may_change, Next};

use crate::archive::Access;
use crate::pack::{Level, Missed, Options, Parts};
use crate::seven::{Data, Error, Fresh};
use crc32fast::Hasher;
use lock::{Cipher, Iv, Lock};
use press::{Bench, Effort, Job, Links, NEAR, SEGMENT};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

const SIGNATURE: &[u8] = b"Rar!\x1a\x07\x01\0";

/// Kinds of blocks.
const MAIN: u64 = 1;
const FILE: u64 = 2;
const LOCK: u64 = 4;
const END: u64 = 5;

/// What a block has besides its head, and whether a file goes on in other volumes.
const EXTRA: u64 = 1;
const DATA: u64 = 2;
const BEFORE: u64 = 8;
const AFTER: u64 = 16;

/// Files up to this size are read whole, several at a time.
const SMALL: u64 = 8 << 20;
const HEAP: usize = 16 << 20;

/// A number of any size, seven bits in a byte. It may be told to take more room
/// than it needs, for when it is known only later.
fn number(mut n: u64, least: usize, to: &mut Vec<u8>) {
    for i in 1.. {
        let more = n > 127 || i < least;
        to.push(n as u8 & 127 | (more as u8) << 7);
        n >>= 7;
        if !more {
            return;
        }
    }
}

fn width(n: u64) -> usize {
    (64 - (n | 1).leading_zeros()).div_ceil(7) as usize
}

fn block(kind: u64, flags: u64, extra: &[u8], data: Option<(u64, usize)>, body: &[u8]) -> Vec<u8> {
    let mut inner = Vec::new();
    number(kind, 1, &mut inner);
    number(flags | if extra.is_empty() { 0 } else { EXTRA } | if data.is_some() { DATA } else { 0 }, 1, &mut inner);
    if !extra.is_empty() {
        number(extra.len() as u64, 1, &mut inner);
    }
    if let Some((size, least)) = data {
        number(size, least, &mut inner);
    }
    inner.extend(body);
    inner.extend(extra);
    let mut whole = vec![0; 4];
    number(inner.len() as u64, 1, &mut whole);
    whole.extend(inner);
    let sum = crc32fast::hash(&whole[4..]);
    whole[..4].copy_from_slice(&sum.to_le_bytes());
    whole
}

/// What the archive tells about a file.
struct About {
    name: String,
    dir: bool,
    size: u64,
    /// The room its size takes, which may be known before the size is.
    room: usize,
    crc: u32,
    attrib: Option<u32>,
    time: Option<u64>,
    method: u64,
    window: u64,
    iv: Option<Iv>,
}

impl About {
    fn new(of: &Fresh, size: u64) -> Self {
        Self {
            name: of.path.clone(),
            dir: of.dir,
            size,
            room: width(size),
            crc: 0,
            attrib: of.attrib,
            time: of.mtime,
            method: 0,
            window: 0,
            iv: None,
        }
    }

    /// The head of the piece of this file that is in one volume.
    fn head(&self, lock: Option<&Lock>, packed: (u64, usize), before: bool, after: Option<u32>) -> Vec<u8> {
        let mut body = Vec::new();
        number(if self.dir { 1 } else { 4 }, 1, &mut body);
        number(self.size, self.room, &mut body);
        // the marks of Unix are where 7-Zip has them as well
        let (system, attrib) = match self.attrib {
            Some(a) if a & 0x8000 != 0 => (1, a >> 16),
            Some(a) => (0, a),
            None => (0, if self.dir { 0x10 } else { 0x20 }),
        };
        number(attrib as u64, 1, &mut body);
        let locked = lock.zip(self.iv.as_ref());
        if !self.dir {
            // a piece that is not the last has the sum of its packed bytes
            let sum = after.unwrap_or_else(|| locked.map_or(self.crc, |(l, _)| l.sum(self.crc)));
            body.extend(sum.to_le_bytes());
        }
        let window = if self.method == 0 { 0 } else { self.window.div_ceil(1 << 17).next_power_of_two().ilog2() as u64 };
        number(self.method << 7 | window << 10, 1, &mut body);
        number(system, 1, &mut body);
        number(self.name.len() as u64, 1, &mut body);
        body.extend(self.name.as_bytes());
        let mut extra = Vec::new();
        let mut record = |data: Vec<u8>| {
            number(data.len() as u64, 1, &mut extra);
            extra.extend(data);
        };
        if let Some((lock, iv)) = locked {
            record(lock.record(iv, after.is_none()));
        }
        if let Some(time) = self.time {
            record([&[3, 2][..], &time.to_le_bytes()].concat());
        }
        let flags = if before { BEFORE } else { 0 } | if after.is_some() { AFTER } else { 0 };
        block(FILE, flags, &extra, Some(packed), &body)
    }
}

// -------------------------------------------------------------------- the volumes

/// The part of a file that is in one volume.
struct Piece {
    volume: usize,
    at: u64,
    /// The size of its head, which cannot change any more.
    head: usize,
    packed: u64,
    sum: Hasher,
}

/// The archive on the disk, in one volume or in several.
struct Book<'a> {
    parts: &'a Parts,
    lock: Option<Lock>,
    hide: bool,
    file: File,
    volume: usize,
    at: u64,
    /// Of the file that is being written, and the room for the size of each.
    pieces: Vec<Piece>,
    room: usize,
}

impl<'a> Book<'a> {
    /// `about` is what the archive has to tell about itself.
    fn new(parts: &'a Parts, lock: Option<Lock>, hide: bool, about: &[u8]) -> io::Result<Self> {
        let hide = hide && lock.is_some();
        let mut new = Self { parts, lock, hide, file: parts.more()?, volume: 0, at: 0, pieces: Vec::new(), room: 1 };
        new.open(about)?;
        Ok(new)
    }

    fn write(&mut self, data: &[u8]) -> io::Result<()> {
        self.file.write_all(data)?;
        self.at += data.len() as u64;
        Ok(())
    }

    /// Heads are locked one by one when the names are secret.
    fn close_head(&self, mut head: Vec<u8>) -> io::Result<Vec<u8>> {
        let Some(lock) = self.lock.as_ref().filter(|_| self.hide) else { return Ok(head) };
        let iv = lock::random()?;
        head.resize(head.len().next_multiple_of(16), 0);
        lock::close(&mut lock.cipher(&iv), &mut head);
        Ok([&iv[..], &head].concat())
    }

    fn open(&mut self, about: &[u8]) -> io::Result<()> {
        self.write(SIGNATURE)?;
        if let Some(lock) = self.lock.as_ref().filter(|_| self.hide) {
            let head = block(LOCK, 0, &[], None, &lock.whole());
            self.write(&head)?;
        }
        let mut body = Vec::new();
        match (self.parts.size, self.volume) {
            (None, _) => number(0, 1, &mut body),
            (_, 0) => number(1, 1, &mut body),
            (_, n) => {
                number(3, 1, &mut body);
                number(n as u64, 1, &mut body);
            }
        }
        let head = self.close_head(block(MAIN, 0, about, None, &body))?;
        self.write(&head)
    }

    fn end(&mut self, more: bool) -> io::Result<()> {
        let end = self.close_head(block(END, 4, &[], None, &[more as u8]))?;
        self.write(&end)
    }

    fn next(&mut self) -> io::Result<()> {
        self.end(true)?;
        self.file = self.parts.more()?;
        (self.volume, self.at) = (self.volume + 1, 0);
        self.open(&[])
    }

    /// How much more this volume takes.
    fn left(&self) -> u64 {
        let end = if self.hide { 32 } else { 8 };
        self.parts.size.map_or(u64::MAX, |s| s.saturating_sub(self.at + end))
    }

    /// Writes a file that is there as a whole.
    fn put(&mut self, about: &About, data: &[u8]) -> io::Result<()> {
        let size = data.len() as u64;
        let head = self.close_head(about.head(self.lock.as_ref(), (size, 1), false, None))?;
        if head.len() as u64 + size <= self.left() {
            return self.write(&[&head, data].concat());
        }
        self.begin(about, size)?;
        self.pour(about, data)?;
        self.finish(about)
    }

    /// Begins a file that will take at most so many bytes.
    fn begin(&mut self, about: &About, most: u64) -> io::Result<()> {
        self.pieces.clear();
        self.room = width(most);
        let need = self.close_head(about.head(self.lock.as_ref(), (0, self.room), false, None))?.len() as u64 + 1;
        if self.left() < need {
            self.next()?;
            if self.left() < need {
                return Err(io::ErrorKind::InvalidFilename.into());
            }
        }
        self.piece(about)
    }

    fn piece(&mut self, about: &About) -> io::Result<()> {
        self.pieces.push(Piece { volume: self.volume, at: self.at, head: 0, packed: 0, sum: Hasher::new() });
        let head = self.head(about, self.pieces.len() - 1)?;
        self.pieces.last_mut().unwrap().head = head.len();
        self.write(&head)
    }

    fn head(&self, about: &About, i: usize) -> io::Result<Vec<u8>> {
        let piece = &self.pieces[i];
        let after = (i + 1 < self.pieces.len()).then(|| piece.sum.clone().finalize());
        self.close_head(about.head(self.lock.as_ref(), (piece.packed, self.room), i > 0, after))
    }

    fn pour(&mut self, about: &About, mut data: &[u8]) -> io::Result<()> {
        while !data.is_empty() {
            if self.left() == 0 {
                self.next()?;
                self.piece(about)?;
            }
            let (now, later) = data.split_at(data.len().min(self.left().try_into().unwrap_or(usize::MAX)));
            self.write(now)?;
            let piece = self.pieces.last_mut().unwrap();
            piece.packed += now.len() as u64;
            piece.sum.update(now);
            data = later;
        }
        Ok(())
    }

    /// Everything is known now, so the heads can tell it.
    fn finish(&mut self, about: &About) -> io::Result<()> {
        for i in 0..self.pieces.len() {
            let head = self.head(about, i)?;
            let piece = &self.pieces[i];
            if head.len() != piece.head {
                return Err(io::Error::other("no room for the size of a file"));
            }
            if piece.volume == self.volume {
                self.file.seek(SeekFrom::Start(piece.at))?;
                self.file.write_all(&head)?;
                self.file.seek(SeekFrom::Start(self.at))?;
            } else {
                let mut file = self.parts.again(piece.volume)?;
                file.seek(SeekFrom::Start(piece.at))?;
                file.write_all(&head)?;
            }
        }
        Ok(())
    }
}

// -------------------------------------------------------------------- packing

/// Closes what goes through it, in whole blocks of the cipher.
struct Closer {
    cipher: Option<Cipher>,
    rest: Vec<u8>,
}

impl Closer {
    fn new(lock: Option<&Lock>, about: &About) -> Self {
        Self { cipher: lock.zip(about.iv.as_ref()).map(|(l, iv)| l.cipher(iv)), rest: Vec::new() }
    }

    fn close(&mut self, mut data: Vec<u8>, last: bool) -> Vec<u8> {
        let Some(cipher) = &mut self.cipher else { return data };
        if !self.rest.is_empty() {
            data = [std::mem::take(&mut self.rest), data].concat();
        }
        if last {
            data.resize(data.len().next_multiple_of(16), 0);
        } else {
            self.rest = data.split_off(data.len() & !15);
        }
        lock::close(cipher, &mut data);
        data
    }
}

/// What was written: the names of the files and how long they are.
pub type Written = Vec<(String, u64)>;

struct Maker<'a> {
    book: Book<'a>,
    /// Nothing is packed without it.
    effort: Option<Effort>,
    method: u64,
    access: &'a Access,
    total: u64,
    done: AtomicU64,
    benches: Vec<Bench>,
    /// Small files, one after another, that wait for each other.
    heap: Vec<u8>,
    ready: Vec<(About, Range<usize>)>,
    written: Written,
}

/// Makes a new archive of these files. Those that cannot be read are left out.
pub fn write(files: &[Fresh], options: &Options, parts: &Parts, access: &Access) -> Result<(Written, Missed), Error> {
    let lock = options.password.as_deref().filter(|p| !p.is_empty()).map(Lock::new).transpose()?;
    let book = Book::new(parts, lock, options.hide, &[])?;
    let mut maker = Maker::new(book, options.level, (0, files.iter().map(|f| f.size).sum()), access);
    let missed = maker.all(files)?;
    Ok((maker.written, missed))
}

impl<'a> Maker<'a> {
    fn new(book: Book<'a>, level: Level, (done, total): (u64, u64), access: &'a Access) -> Self {
        let (method, effort) = match level {
            Level::None => (0, None),
            Level::Fast => (1, Some(Effort::FAST)),
            Level::Normal => (3, Some(Effort::NORMAL)),
            Level::Best => (5, Some(Effort::BEST)),
        };
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(16));
        Self {
            book,
            effort,
            method,
            access,
            total: total.max(1),
            done: AtomicU64::new(done),
            benches: (0..threads).map(|_| Bench::default()).collect(),
            heap: Vec::new(),
            ready: Vec::new(),
            written: Vec::new(),
        }
    }

    /// Puts all these files in, and finishes the archive.
    fn all(&mut self, files: &[Fresh]) -> Result<Missed, Error> {
        let mut missed = Missed::new();
        for file in files {
            if let Err(e) = self.add(file)? {
                missed.push((file.path.clone(), e));
            }
        }
        self.flush()?;
        self.book.end(false)?;
        Ok(missed)
    }

    /// The inner error is only about this file.
    fn add(&mut self, fresh: &Fresh) -> Result<io::Result<()>, Error> {
        if self.access.cancel.is() {
            return Err(Error::Cancelled);
        }
        let start = self.heap.len();
        let size = match &fresh.data {
            Data::Disk(path) if !fresh.dir => {
                let file = match File::open(path).and_then(|f| Ok((f.metadata()?.len(), f))) {
                    Ok((size, file)) if size > SMALL => {
                        self.flush()?;
                        return self.long(About::new(fresh, size), file).map(Ok);
                    }
                    Ok((size, file)) => file.take(size).read_to_end(&mut self.heap),
                    Err(e) => return Ok(Err(e)),
                };
                match file {
                    Ok(size) => size,
                    Err(e) => {
                        self.heap.truncate(start);
                        return Ok(Err(e));
                    }
                }
            }
            Data::Bytes(bytes) => {
                self.heap.extend(&bytes[..]);
                bytes.len()
            }
            _ => 0,
        };
        self.ready.push((About::new(fresh, size as u64), start..start + size));
        if self.heap.len() >= HEAP || self.ready.len() >= 4096 {
            self.flush()?;
        }
        Ok(Ok(()))
    }

    /// Hears that so many bytes more are packed.
    fn step(&self, n: usize) -> bool {
        (self.access.tick)(self.done.fetch_add(n as u64, Relaxed) + n as u64, self.total) && !self.access.cancel.is()
    }

    /// Packs and writes the small files that have come together.
    fn flush(&mut self) -> Result<(), Error> {
        let mut heap = std::mem::take(&mut self.heap);
        let mut ready = std::mem::take(&mut self.ready);
        ready.iter_mut().for_each(|(about, range)| about.crc = crc32fast::hash(&heap[range.clone()]));
        // the packed files one after another, and how many pieces each of them has
        let (mut packed, mut windows) = (Vec::new(), Vec::new());
        let mut counts = vec![0; ready.len()];
        let mut plain = Vec::new();
        if let Some(effort) = self.effort {
            let good = promising(&heap, ready.iter().map(|r| r.1.clone()), 16, &mut self.benches);
            let mut jobs: Vec<Job> = Vec::new();
            for ((count, (_, range)), _) in counts.iter_mut().zip(&ready).zip(good).filter(|x| x.1) {
                jobs.extend(pieces(range.clone(), range.start, true));
                *count = range.len().div_ceil(SEGMENT);
            }
            plain = heap.clone();
            press::dress(&mut heap, &mut jobs, |job| (job.start - job.low) as u64, &mut self.benches);
            windows = jobs.iter().map(Job::window).collect();
            // in small files everything is near
            let mut big = ready.iter().zip(&counts).filter(|((_, r), n)| r.len() > NEAR && **n > 0).map(|((_, r), _)| r.clone()).peekable();
            let mut links = big.peek().map(|_| Links::new(heap.len()));
            if let Some(links) = &mut links {
                big.for_each(|r| links.add(&heap[..r.end], r.start, r.start, self.benches.len()));
            }
            let mut benches = std::mem::take(&mut self.benches);
            packed = press::press(&heap, links.as_ref(), &jobs, effort, &mut benches, &|n| self.step(n)).ok_or(Error::Cancelled)?;
            self.benches = benches;
        }
        let mut packed = packed.into_iter().zip(windows);
        for ((about, range), count) in ready.iter_mut().zip(counts) {
            let raw = if plain.is_empty() { &heap[range.clone()] } else { &plain[range.clone()] };
            let mut data = Vec::new();
            // a file that fills more than half of the window makes libarchive, which
            // opens archives in Windows 11 itself, look for data behind its end
            let mut window = raw.len() * 2;
            packed.by_ref().take(count).for_each(|(piece, need)| {
                data.extend(piece);
                window = window.max(need);
            });
            if count == 0 && !self.step(raw.len()) {
                return Err(Error::Cancelled);
            }
            // what does not get smaller stays as it is
            if count == 0 || data.len() + data.len() / 128 >= raw.len() {
                data = raw.to_vec();
            } else {
                (about.method, about.window) = (self.method, window as u64);
            }
            if self.book.lock.is_some() && !raw.is_empty() {
                about.iv = Some(lock::random()?);
                data = Closer::new(self.book.lock.as_ref(), about).close(data, true);
            }
            self.book.put(about, &data)?;
            self.written.push((std::mem::take(&mut about.name), about.size));
        }
        self.heap = heap;
        self.heap.clear();
        Ok(())
    }

    /// Packs a file that is too big to be in the memory as a whole.
    fn long(&mut self, mut about: About, mut file: File) -> Result<(), Error> {
        let most = about.size;
        let mut effort = self.effort;
        if effort.is_some() {
            let mut data = vec![0; SAMPLE * SAMPLES];
            for (i, part) in data.chunks_mut(SAMPLE).enumerate() {
                file.seek(SeekFrom::Start((most - SAMPLE as u64) / (SAMPLES as u64 - 1) * i as u64))?;
                fill(&mut file, part)?;
            }
            file.seek(SeekFrom::Start(0))?;
            let all = 0..data.len();
            effort = effort.filter(|_| promising(&data, [all].into_iter(), 1, &mut self.benches)[0]);
        }
        if self.book.lock.is_some() {
            about.iv = Some(lock::random()?);
        }
        let mut closer = Closer::new(self.book.lock.as_ref(), &about);
        let mut file = file.take(most);
        let mut sum = Hasher::new();
        let mut size = 0;
        if let Some(effort) = effort {
            // which is always enough for what `press::dress` does
            let window = (effort.window as u64).min(most.next_power_of_two()) as usize;
            let room = (window as u64 + HEAP as u64).min(most) as usize;
            (about.method, about.window) = (self.method, window as u64);
            self.book.begin(&about, most + most / 32 + 4096)?;
            // one byte more tells whether the file goes on
            let mut data = vec![0; room + 1];
            let mut links = Links::new(room);
            let (mut start, mut ahead) = (0, 0);
            loop {
                let stop = room.min(start + HEAP);
                let have = start + ahead + fill(&mut file, &mut data[start + ahead..stop + 1])?;
                let last = have <= stop;
                let end = have.min(stop);
                sum.update(&data[start..end]);
                let mut jobs: Vec<Job> = pieces(start..end, 0, last).collect();
                press::dress(&mut data[..end], &mut jobs, |job| size + (job.start - start) as u64, &mut self.benches);
                links.add(&data[..end], 0, start.saturating_sub(7), self.benches.len());
                let mut benches = std::mem::take(&mut self.benches);
                let packed = press::press(&data[..end], Some(&links), &jobs, effort, &mut benches, &|n| self.step(n)).ok_or(Error::Cancelled)?;
                self.benches = benches;
                for packed in packed {
                    self.book.pour(&about, &closer.close(packed, false))?;
                }
                size += (end - start) as u64;
                if last {
                    self.book.pour(&about, &closer.close(Vec::new(), true))?;
                    break;
                }
                // the window moves on
                ahead = have - end;
                let gone = end.saturating_sub(window);
                data.copy_within(gone..have, 0);
                links.slide(gone, end);
                start = end - gone;
            }
        } else {
            self.book.begin(&about, most + 16)?;
            loop {
                let mut data = vec![0; SEGMENT];
                let n = fill(&mut file, &mut data)?;
                data.truncate(n);
                sum.update(&data);
                size += n as u64;
                let last = n < SEGMENT;
                self.book.pour(&about, &closer.close(data, last))?;
                if !self.step(n) {
                    return Err(Error::Cancelled);
                }
                if last {
                    break;
                }
            }
        }
        (about.size, about.crc) = (size, sum.finalize());
        self.book.finish(&about)?;
        self.written.push((about.name, size));
        Ok(())
    }
}

/// Cuts a file, or a part of it, into jobs.
fn pieces(range: Range<usize>, low: usize, last: bool) -> impl Iterator<Item = Job> {
    let end = range.end;
    range.step_by(SEGMENT).map(move |start| Job::new(low, start, end.min(start + SEGMENT), last && start + SEGMENT >= end))
}

fn fill(from: &mut dyn Read, to: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < to.len() {
        match from.read(&mut to[n..]) {
            Ok(0) => break,
            Ok(more) => n += more,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}

const SAMPLE: usize = 1 << 15;
const SAMPLES: usize = 24;

/// Tries a few places of every file, one in `share`: films and pictures do not get
/// smaller, and need not take anybody's time.
fn promising(data: &[u8], files: impl Iterator<Item = Range<usize>>, share: usize, benches: &mut [Bench]) -> Vec<bool> {
    let mut jobs = Vec::new();
    let counts: Vec<usize> = files
        .map(|file| {
            if file.len() < SAMPLE * 4 {
                return 0;
            }
            let n = (file.len() / (SAMPLE * share)).clamp(3, SAMPLES);
            for i in 0..n {
                let start = file.start + (file.len() - SAMPLE) / (n - 1) * i;
                jobs.push(Job::new(start, start, start + SAMPLE, true));
            }
            n
        })
        .collect();
    let packed = press::press(data, None, &jobs, Effort::FAST, benches, &|_| true).unwrap_or_default();
    let mut packed = packed.iter().map(Vec::len);
    counts.into_iter().map(|n| n == 0 || packed.by_ref().take(n).sum::<usize>() < n * SAMPLE * 199 / 200).collect()
}
