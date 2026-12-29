//! Holds what had to be unpacked to look further inside: in memory while it is
//! small, in a temporary file that disappears by itself when it is not.

use crate::seven::Cancel;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::sync::{Arc, Mutex};
use tempfile::SpooledTempFile;

const IN_MEMORY: usize = 64 << 20;

#[derive(Clone)]
pub struct Spool(Arc<Mutex<SpooledTempFile>>);

impl Default for Spool {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(SpooledTempFile::new(IN_MEMORY))))
    }
}

impl Spool {
    pub fn len(&self) -> io::Result<u64> {
        self.0.lock().unwrap().seek(SeekFrom::End(0))
    }

    /// Reads independently of everybody else who reads the same.
    pub fn reader(&self) -> Reader {
        Reader { spool: self.clone(), at: 0 }
    }

    /// Fills itself from a stream of unknown length.
    pub fn fill(mut from: impl Read, cancel: &Cancel) -> io::Result<Self> {
        let mut spool = Self::default();
        let mut buffer = vec![0; 1 << 17];
        loop {
            if cancel.is() {
                return Err(io::ErrorKind::ConnectionAborted.into());
            }
            match from.read(&mut buffer) {
                Ok(0) => return Ok(spool),
                Ok(n) => spool.write_all(&buffer[..n])?,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
    }
}

impl Write for Spool {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().write(data)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub struct Reader {
    spool: Spool,
    at: u64,
}

impl Read for Reader {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        let mut file = self.spool.0.lock().unwrap();
        file.seek(SeekFrom::Start(self.at))?;
        let n = file.read(to)?;
        self.at += n as u64;
        Ok(n)
    }
}

impl Seek for Reader {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.at = target(to, self.at, || self.spool.len())?;
        Ok(self.at)
    }
}

pub fn target(to: SeekFrom, at: u64, length: impl FnOnce() -> io::Result<u64>) -> io::Result<u64> {
    let (from, offset) = match to {
        SeekFrom::Start(n) => return Ok(n),
        SeekFrom::Current(n) => (at, n),
        SeekFrom::End(n) => (length()?, n),
    };
    from.checked_add_signed(offset).ok_or_else(|| io::ErrorKind::InvalidInput.into())
}
