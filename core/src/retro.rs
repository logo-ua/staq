//! Archives of old times that 7-Zip never learned: ACE, ARC, ZOO, HA, UC2, SQZ,
//! HYP, LZX of the Amiga, StuffIt of the Mac, and LZO. They are small, so the
//! whole of one is unpacked at once and handed on as a TAR.

use crate::archive::Access;
use crate::seven::{Error, Source};
use crate::spool::Spool;
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use unarc_rs::date_time::DosDateTime;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Ace,
    Arc,
    Zoo,
    Ha,
    Uc2,
    Sqz,
    Hyp,
    Lzx,
    Sit,
    Lzo,
}

pub const EXTENSIONS: [&str; 13] = ["ace", "arc", "ark", "zoo", "ha", "uc2", "sqz", "hyp", "lzx", "sit", "lzo", "tzo", "pak"];

pub fn kind(head: &[u8], extension: &str) -> Option<Kind> {
    let at = |i: usize, what: &[u8]| head.get(i..).is_some_and(|h| h.starts_with(what));
    Some(match extension {
        _ if at(7, b"**ACE**") => Kind::Ace,
        _ if at(20, b"\xdc\xa7\xc4\xfd") => Kind::Zoo,
        _ if at(0, b"UC2\x1a") => Kind::Uc2,
        _ if at(0, b"HLSQZ") => Kind::Sqz,
        _ if at(0, b"\x89LZO\0\r\n\x1a\n") => Kind::Lzo,
        _ if (at(0, b"SIT!") && at(10, b"rLau")) || at(0, b"StuffIt (c)1997-") => Kind::Sit,
        "ha" if at(0, b"HA") => Kind::Ha,
        "hyp" if at(0, b"\x1aHP") || at(0, b"\x1aST") => Kind::Hyp,
        "lzx" if at(0, b"LZX") => Kind::Lzx,
        "arc" | "ark" | "pak" if head.len() > 2 && head[0] == 0x1a && (1..=20).contains(&head[1]) => Kind::Arc,
        _ => return None,
    })
}

/// Unpacks everything. What is damaged is left out; when nothing is left, it is
/// not an archive.
pub fn unpack(kind: Kind, mut from: Box<dyn Source>, file: Option<&Path>, access: &Access) -> Result<Spool, Error> {
    from.seek(SeekFrom::Start(0))?;
    if kind == Kind::Lzo {
        return Ok(Spool::fill(Lzo::new(BufReader::new(from))?, &access.cancel)?);
    }
    let mut tar = Tar::default();
    // these libraries are not as seasoned as 7-Zip, and may stumble
    let done = catch_unwind(AssertUnwindSafe(|| files(kind, from, file, access, &mut tar)));
    match done {
        Ok(Err(e @ (Error::Cancelled | Error::Password { .. }))) => Err(e),
        _ if tar.files == 0 => Err(Error::NotArchive),
        _ => Ok(tar.finish()?),
    }
}

fn files(kind: Kind, mut from: Box<dyn Source>, file: Option<&Path>, access: &Access, to: &mut Tar) -> Result<(), Error> {
    let bad = |_| Error::NotArchive;
    macro_rules! each {
        ($archive:expr, |$entry:ident| $name:expr, $time:expr, $dir:expr) => {{
            let mut archive = $archive.map_err(bad)?;
            while let Some($entry) = archive.get_next_entry().map_err(bad)? {
                if access.cancel.is() {
                    return Err(Error::Cancelled);
                }
                if $dir {
                    let _ = archive.skip(&$entry);
                    to.add(&$name, $time, None)?;
                } else if let Ok(data) = archive.read(&$entry) {
                    to.add(&$name, $time, Some(&data))?;
                }
            }
        }};
    }
    let time = |t: DosDateTime| Some(unix(t));
    match kind {
        Kind::Ace => {
            let mut password = None;
            let mut archive = unarc_rs::ace::AceArchive::new(from).map_err(bad)?;
            if let Some(file) = file {
                archive.set_volume_provider(Arc::new(Volumes(file.into())));
            }
            while let Some(entry) = archive.get_next_entry().map_err(bad)? {
                if access.cancel.is() {
                    return Err(Error::Cancelled);
                }
                if entry.is_directory() {
                    let _ = archive.skip(&entry);
                    to.add(&entry.filename, time(entry.datetime), None)?;
                    continue;
                }
                if entry.is_encrypted() && password.is_none() {
                    password = Some((access.ask)(false).ok_or(Error::Cancelled)?);
                }
                match archive.read_with_password(&entry, password.clone()) {
                    Ok(data) => to.add(&entry.filename, time(entry.datetime), Some(&data))?,
                    Err(_) if entry.is_encrypted() && to.files == 0 => return Err(Error::Password { wrong: true }),
                    Err(_) => {}
                }
            }
        }
        Kind::Arc => each!(unarc_rs::arc::arc_archive::ArcArchive::new(from), |e| e.name, time(e.date_time), false),
        Kind::Zoo => each!(
            unarc_rs::zoo::zoo_archive::ZooArchive::new(from),
            |e| format!("{}/{}", e.dirname, if e.lfname.is_empty() { &e.name } else { &e.lfname }),
            time(e.date_time),
            false
        ),
        Kind::Ha => each!(unarc_rs::ha::ha_archive::HaArchive::new(from), |e| e.name, time(e.timestamp), e.is_directory()),
        Kind::Uc2 => each!(unarc_rs::uc2::uc2_archive::Uc2Archive::new(from), |e| e.name, time(e.dos_time.into()), false),
        Kind::Sqz => each!(unarc_rs::sqz::sqz_archive::SqzArchive::new(from), |e| e.name, time(e.date_time), false),
        Kind::Hyp => each!(unarc_rs::hyp::hyp_archive::HypArchive::new(from), |e| e.name, time(e.date_time), false),
        Kind::Lzx => each!(unarc_rs::lzx::lzx_archive::LzxArchive::new(from), |e| e.name, e.modified_time.map(unix), false),
        Kind::Sit => {
            let mut data = Vec::new();
            (&mut from).take(1 << 30).read_to_end(&mut data)?;
            let archive = stuffit::SitArchive::parse_auto(&data).map_err(|_| Error::NotArchive)?;
            for entry in &archive.entries {
                let when = Some(stuffit::mac_time_to_unix(entry.modification_date).max(0) as u64);
                if entry.is_folder {
                    to.add(&entry.name, when, None)?;
                } else if let Ok((data, _)) = entry.decompressed_forks() {
                    to.add(&entry.name, when, Some(&data))?;
                }
            }
        }
        Kind::Lzo => unreachable!(),
    }
    Ok(())
}

/// `letters.ace` goes on in `letters.c00`, `letters.c01`…
struct Volumes(PathBuf);
impl unarc_rs::unified::VolumeProvider for Volumes {
    fn open_volume(&self, number: u32) -> Option<Box<dyn Read + Send>> {
        let next = self.0.with_extension(format!("c{:02}", number.checked_sub(1)?));
        Some(Box::new(BufReader::new(std::fs::File::open(next).ok()?)))
    }
}

/// Seconds since 1970, as if the old clock had shown the time of Greenwich.
fn unix(t: DosDateTime) -> u64 {
    let (y, m, d) = (t.year() as i64, t.month().clamp(1, 12) as i64, t.day().max(1) as i64);
    let y = if m <= 2 { y - 1 } else { y };
    let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    (days * 86_400 + t.hour() as i64 * 3600 + t.minute() as i64 * 60 + t.second() as i64).max(0) as u64
}

// -------------------------------------------------------------------- a TAR of our own

#[derive(Default)]
pub struct Tar {
    to: Spool,
    files: usize,
}

impl Tar {
    /// Without data it is a folder.
    pub fn add(&mut self, name: &str, time: Option<u64>, data: Option<&[u8]>) -> io::Result<()> {
        let name = name.replace('\\', "/");
        self.head(&name, time, data.map(|d| d.len() as u64))?;
        self.to.write_all(data.unwrap_or(&[]))?;
        self.fill(data.map_or(0, <[u8]>::len) as u64)
    }

    pub fn head(&mut self, name: &str, time: Option<u64>, size: Option<u64>) -> io::Result<()> {
        self.files += 1;
        if name.len() > 100 {
            self.to.write_all(&header("././@LongLink", name.len() as u64 + 1, 0, b'L'))?;
            self.to.write_all(name.as_bytes())?;
            self.to.write_all(&[0])?;
            self.fill(name.len() as u64 + 1)?;
        }
        self.to.write_all(&header(name, size.unwrap_or(0), time.unwrap_or(0), if size.is_some() { b'0' } else { b'5' }))
    }

    pub fn fill(&mut self, size: u64) -> io::Result<()> {
        self.to.write_all(&[0; 512][..(512 - size as usize % 512) % 512])
    }

    pub fn body(&mut self) -> &mut Spool {
        &mut self.to
    }

    pub fn finish(mut self) -> io::Result<Spool> {
        self.to.write_all(&[0; 1024])?;
        Ok(self.to)
    }
}

fn header(name: &str, size: u64, time: u64, kind: u8) -> [u8; 512] {
    let mut h = [0u8; 512];
    let n = name.len().min(100);
    h[..n].copy_from_slice(&name.as_bytes()[..n]);
    h[100..108].copy_from_slice(b"0000644\0");
    h[108..124].copy_from_slice(b"0000000\x000000000\0");
    if size < 1 << 33 {
        h[124..136].copy_from_slice(format!("{size:011o}\0").as_bytes());
    } else {
        h[124] = 0x80;
        h[128..136].copy_from_slice(&size.to_be_bytes());
    }
    h[136..148].copy_from_slice(format!("{:011o}\0", time.min((1 << 33) - 1)).as_bytes());
    h[148..156].copy_from_slice(b"        ");
    h[156] = kind;
    // GNU, who invented the long names
    h[257..265].copy_from_slice(b"ustar  \0");
    let sum: u32 = h.iter().map(|b| *b as u32).sum();
    h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    h
}

// -------------------------------------------------------------------- LZO

struct Lzo<R> {
    from: R,
    flags: u32,
    block: Vec<u8>,
    at: usize,
    over: bool,
}

impl<R: io::BufRead> Lzo<R> {
    fn new(from: R) -> io::Result<Self> {
        let mut lzo = Self { from, flags: 0, block: Vec::new(), at: 0, over: false };
        lzo.head()?;
        Ok(lzo)
    }

    fn number<const N: usize>(&mut self) -> io::Result<u32> {
        let mut b = [0; N];
        self.from.read_exact(&mut b)?;
        Ok(b.iter().fold(0, |n, b| n << 8 | *b as u32))
    }

    fn head(&mut self) -> io::Result<()> {
        let mut magic = [0; 9];
        self.from.read_exact(&mut magic)?;
        if &magic != b"\x89LZO\0\r\n\x1a\n" {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let version = self.number::<2>()?;
        self.number::<2>()?;
        if version >= 0x940 {
            self.number::<2>()?;
        }
        self.number::<1>()?;
        if version >= 0x940 {
            self.number::<1>()?;
        }
        self.flags = self.number::<4>()?;
        if self.flags & 0x800 != 0 {
            self.number::<4>()?;
        }
        self.number::<4>()?;
        self.number::<4>()?;
        if version >= 0x940 {
            self.number::<4>()?;
        }
        let name = self.number::<1>()? as u64;
        io::copy(&mut (&mut self.from).take(name + 4), &mut io::sink())?;
        if self.flags & 0x40 != 0 {
            let extra = self.number::<4>()? as u64;
            io::copy(&mut (&mut self.from).take(extra + 4), &mut io::sink())?;
        }
        Ok(())
    }
}

impl<R: io::BufRead> Read for Lzo<R> {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        while self.at == self.block.len() {
            if self.over || to.is_empty() {
                return Ok(0);
            }
            let size = self.number::<4>()? as usize;
            if size == 0 {
                self.over = self.from.fill_buf()?.is_empty() || self.head().is_err();
                continue;
            }
            let packed = self.number::<4>()? as usize;
            if size > 64 << 20 || packed > size {
                return Err(io::ErrorKind::InvalidData.into());
            }
            for flag in [0x1, 0x100] {
                if self.flags & flag != 0 {
                    self.number::<4>()?;
                }
            }
            for flag in [0x2, 0x200] {
                if self.flags & flag != 0 && packed < size {
                    self.number::<4>()?;
                }
            }
            let mut data = vec![0; packed];
            self.from.read_exact(&mut data)?;
            if packed < size {
                data = lzokay_native::decompress_all_bounded(&data, size).map_err(|_| io::ErrorKind::InvalidData)?;
            }
            (self.block, self.at) = (data, 0);
        }
        let n = to.len().min(self.block.len() - self.at);
        to[..n].copy_from_slice(&self.block[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}
