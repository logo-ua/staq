//! What 7-Zip does not read by itself: LZ4, Brotli, lzip and raw copies of
//! compact discs.

use crate::seven::{Cancel, Source};
use crate::spool::{target, Spool};
use std::io::{self, Cursor, Read, Seek, SeekFrom};

/// Unpacks a stream that is not an archive of 7-Zip; `None` when it is none of ours.
pub fn unpack(head: &[u8], extension: &str, mut from: Box<dyn Source>, cancel: &Cancel) -> Option<io::Result<Spool>> {
    from.seek(SeekFrom::Start(0)).ok()?;
    match head {
        [0x04, 0x22, 0x4d, 0x18, ..] | [0x02, 0x21, 0x4c, 0x18, ..] => {
            let from = Back { first: Vec::new(), from: io::BufReader::new(from) };
            Some(Spool::fill(Frames(Some(lz4_flex::frame::FrameDecoder::new(from))), cancel))
        }
        [b'L', b'Z', b'I', b'P', 1, ..] => None, // see `lzip`
        _ if extension == "br" || extension == "tbr" => {
            Some(Spool::fill(brotli_decompressor::Decompressor::new(from, 1 << 16), cancel))
        }
        _ => None,
    }
}

/// LZ4 allows several frames in a row, and others between them that mean nothing.
struct Frames<R: io::BufRead>(Option<lz4_flex::frame::FrameDecoder<Back<R>>>);

impl<R: io::BufRead> Read for Frames<R> {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        loop {
            let Some(decoder) = &mut self.0 else { return Ok(0) };
            let n = decoder.read(to)?;
            if n > 0 || to.is_empty() {
                return Ok(n);
            }
            let mut rest = self.0.take().unwrap().into_inner();
            loop {
                let mut mark = Vec::new();
                (&mut rest).take(4).read_to_end(&mut mark)?;
                match mark[..] {
                    [0x50..=0x5f, 0x2a, 0x4d, 0x18] => {
                        let mut size = [0; 4];
                        rest.read_exact(&mut size)?;
                        io::copy(&mut (&mut rest).take(u32::from_le_bytes(size) as u64), &mut io::sink())?;
                    }
                    [_, _, 0x4d | 0x4c, 0x18] => {
                        rest.first = mark;
                        self.0 = Some(lz4_flex::frame::FrameDecoder::new(rest));
                        break;
                    }
                    _ => break,
                }
            }
        }
    }
}

/// A reader that takes back what was read by mistake.
struct Back<R> {
    first: Vec<u8>,
    from: R,
}

impl<R: Read> Read for Back<R> {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        if self.first.is_empty() {
            return self.from.read(to);
        }
        let n = to.len().min(self.first.len());
        to[..n].copy_from_slice(&self.first[..n]);
        self.first.drain(..n);
        Ok(n)
    }
}

impl<R: io::BufRead> io::BufRead for Back<R> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        if self.first.is_empty() { self.from.fill_buf() } else { Ok(&self.first) }
    }
    fn consume(&mut self, n: usize) {
        if self.first.is_empty() {
            self.from.consume(n);
        } else {
            self.first.drain(..n);
        }
    }
}

/// A part of a file, as if it were a file of its own.
pub struct Window<S> {
    pub from: S,
    pub start: u64,
    pub length: u64,
    pub at: u64,
}

impl<S: Read + Seek> Read for Window<S> {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        let left = self.length.saturating_sub(self.at);
        let n = left.min(to.len() as u64) as usize;
        if n == 0 {
            return Ok(0);
        }
        self.from.seek(SeekFrom::Start(self.start + self.at))?;
        let n = self.from.read(&mut to[..n])?;
        self.at += n as u64;
        Ok(n)
    }
}

impl<S> Seek for Window<S> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.at = target(to, self.at, || Ok(self.length))?;
        Ok(self.at)
    }
}

/// Lzip is LZMA in a wrapping of its own; dressed as an .lzma file, 7-Zip reads
/// it. Returns the members in their order.
pub fn lzip(from: &mut dyn Source) -> io::Result<Vec<(Vec<u8>, u64, u64)>> {
    let mut end = from.seek(SeekFrom::End(0))?;
    // something may lie behind the last member
    for _ in 0..1 << 16 {
        if end >= 36 && member(from, end)?.is_some() {
            break;
        }
        end = end.checked_sub(1).ok_or(io::ErrorKind::InvalidData)?;
    }
    let mut members = Vec::new();
    while end >= 36 {
        let (start, size, unpacked, coded) = member(from, end)?.ok_or(io::ErrorKind::InvalidData)?;
        // only whole powers of two are believed to be LZMA; a little more never hurts
        let dictionary = 1u32 << (coded & 0x1f).min(29);
        let mut dress = vec![0x5d];
        dress.extend(dictionary.to_le_bytes());
        dress.extend(unpacked);
        members.push((dress, start + 6, size - 26));
        end = start;
    }
    members.reverse();
    Ok(members)
}

/// Where a member begins, its size, the unpacked size and how the size of the
/// dictionary is written.
fn member(from: &mut dyn Source, end: u64) -> io::Result<Option<(u64, u64, [u8; 8], u8)>> {
    let mut tail = [0; 16];
    from.seek(SeekFrom::Start(end - 16))?;
    from.read_exact(&mut tail)?;
    let size = u64::from_le_bytes(tail[8..].try_into().unwrap());
    let Some(start) = end.checked_sub(size).filter(|_| size >= 36) else { return Ok(None) };
    let mut head = [0; 6];
    from.seek(SeekFrom::Start(start))?;
    from.read_exact(&mut head)?;
    Ok(head.starts_with(b"LZIP\x01").then(|| (start, size, tail[..8].try_into().unwrap(), head[5])))
}

/// Bytes in front of a stream.
pub struct Dressed<S>(pub Cursor<Vec<u8>>, pub Window<S>);

impl<S: Read + Seek> Read for Dressed<S> {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        match self.0.read(to)? {
            0 => self.1.read(to),
            n => Ok(n),
        }
    }
}

impl<S> Seek for Dressed<S> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let front = self.0.get_ref().len() as u64;
        let at = target(to, self.0.position() + self.1.at, || Ok(front + self.1.length))?;
        self.0.set_position(at.min(front));
        self.1.at = at.saturating_sub(front);
        Ok(at)
    }
}

/// The discs of old times were copied together with the bytes that only a drive
/// needs: 2352 for every 2048. This leaves them out.
pub struct RawDisc<S> {
    from: S,
    step: u64,
    skip: u64,
    sectors: u64,
    at: u64,
}

const SYNC: [u8; 12] = [0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0];

impl<S: Read + Seek> RawDisc<S> {
    pub fn find(head: &[u8], mut from: S) -> Result<Self, S> {
        let step = [2352, 2448].into_iter().find(|n| head.starts_with(&SYNC) && head.get(*n..).is_some_and(|h| h.starts_with(&SYNC)));
        let (Some(step), Ok(size)) = (step, from.seek(SeekFrom::End(0))) else { return Err(from) };
        // the byte after the address tells the layout
        let skip = if head[15] == 2 { 24 } else { 16 };
        Ok(Self { from, step: step as u64, skip, sectors: size / step as u64, at: 0 })
    }
}

impl<S: Read + Seek> Read for RawDisc<S> {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        let mut done = 0;
        while done < to.len() && self.at < self.sectors * 2048 {
            let (sector, inside) = (self.at / 2048, self.at % 2048);
            let n = (2048 - inside).min((to.len() - done) as u64) as usize;
            self.from.seek(SeekFrom::Start(sector * self.step + self.skip + inside))?;
            self.from.read_exact(&mut to[done..done + n])?;
            done += n;
            self.at += n as u64;
        }
        Ok(done)
    }
}

impl<S> Seek for RawDisc<S> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.at = target(to, self.at, || Ok(self.sectors * 2048))?;
        Ok(self.at)
    }
}
