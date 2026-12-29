//! Shows what is in a file without opening it: gives the page its bytes, makes
//! small pictures, and finds out in what alphabet a text is written.

use crate::Core;
use havan_core::archive::{extension, Access, Archive, Found};
use havan_core::seven::Error;
use havan_core::spool::{Reader, Spool};
use percent_encoding::percent_decode_str;
use serde::Serialize;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, Weak};
use tauri::http::{header, Request, Response, StatusCode};
use tauri::{AppHandle, Manager, UriSchemeContext, UriSchemeResponder, Wry};

/// The last files taken out of archives to be looked at. The archive is there to
/// notice when it was changed: then it is another one.
#[derive(Default)]
pub struct Shelf(Mutex<Vec<(PathBuf, Weak<Archive>, Spool)>>);

enum Body {
    File(File),
    Spool(Reader),
}

impl Read for Body {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::File(f) => f.read(to),
            Self::Spool(s) => s.read(to),
        }
    }
}
impl Seek for Body {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        match self {
            Self::File(f) => f.seek(to),
            Self::Spool(s) => s.seek(to),
        }
    }
}

impl Shelf {
    pub fn forget(&self) {
        self.0.lock().unwrap().clear();
    }

    fn open(&self, core: &Core, path: &Path, access: &Access) -> Result<Body, Error> {
        let (archive, node) = match core.archives.find(path, false, access)? {
            Found::Disk(path) => return Ok(Body::File(File::open(path)?)),
            Found::Inside { archive, node, .. } => (archive, node),
        };
        let mut shelf = self.0.lock().unwrap();
        shelf.retain(|(p, of, _)| p != path || of.as_ptr() == Arc::as_ptr(&archive));
        if let Some((_, _, spool)) = shelf.iter().find(|(p, ..)| p == path) {
            return Ok(Body::Spool(spool.reader()));
        }
        let spool = archive.read(node, access)?;
        shelf.push((path.into(), Arc::downgrade(&archive), spool.clone()));
        if shelf.len() > 6 {
            shelf.remove(0);
        }
        Ok(Body::Spool(spool.reader()))
    }
}

/// The path is one long encoded piece after the first slash.
fn path_of(request: &Request<Vec<u8>>) -> PathBuf {
    percent_decode_str(request.uri().path().trim_start_matches('/')).decode_utf8_lossy().into_owned().into()
}

fn asked(request: &Request<Vec<u8>>, name: &str) -> Option<String> {
    request.uri().query()?.split('&').find_map(|p| p.strip_prefix(name)?.strip_prefix('=').map(Into::into))
}

fn nothing(code: StatusCode) -> Response<Vec<u8>> {
    Response::builder().status(code).header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*").body(Vec::new()).unwrap()
}

/// `look://localhost/<path>` is the file itself.
pub fn file(context: UriSchemeContext<Wry>, request: Request<Vec<u8>>, responder: UriSchemeResponder) {
    let app = context.app_handle().clone();
    std::thread::spawn(move || {
        let answer = serve(&app, &request).unwrap_or_else(|_| nothing(StatusCode::NOT_FOUND));
        responder.respond(answer);
    });
}

fn serve(app: &AppHandle, request: &Request<Vec<u8>>) -> Result<Response<Vec<u8>>, Error> {
    let core = app.state::<Core>();
    let path = path_of(request);
    // nobody is asked for a password by a picture
    let mut body = core.shelf.open(&core, &path, &Access::default())?;
    let size = body.seek(SeekFrom::End(0))?;
    let range = request.headers().get(header::RANGE).and_then(|r| r.to_str().ok()).and_then(|r| span(r, size));
    let answer = Response::builder()
        .header(header::CONTENT_TYPE, kind_of(&path))
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*");
    let (answer, start, length) = match range {
        Some((start, end)) => {
            // films come in portions
            let length = (end - start + 1).min(2 << 20);
            let answer = answer.status(StatusCode::PARTIAL_CONTENT).header(header::CONTENT_RANGE, format!("bytes {start}-{}/{size}", start + length - 1));
            (answer, start, length)
        }
        None if size > 256 << 20 => return Ok(nothing(StatusCode::PAYLOAD_TOO_LARGE)),
        None => (answer, 0, size),
    };
    body.seek(SeekFrom::Start(start))?;
    let mut data = Vec::with_capacity(length as usize);
    body.take(length).read_to_end(&mut data)?;
    Ok(answer.header(header::CONTENT_LENGTH, data.len()).body(data).unwrap())
}

/// `bytes=5-9`, `bytes=5-` and `bytes=-5`, as the first and the last byte.
fn span(text: &str, size: u64) -> Option<(u64, u64)> {
    let (from, to) = text.strip_prefix("bytes=")?.split(',').next()?.trim().split_once('-')?;
    let (from, to) = match (from.parse::<u64>().ok(), to.parse::<u64>().ok()) {
        (Some(a), Some(b)) => (a, b),
        (Some(a), None) => (a, u64::MAX),
        (None, Some(n)) => (size.saturating_sub(n), u64::MAX),
        _ => return None,
    };
    let to = to.min(size.checked_sub(1)?);
    (from <= to).then_some((from, to))
}

fn kind_of(path: &Path) -> &'static str {
    match extension(&path.to_string_lossy()).as_str() {
        "jpg" | "jpeg" | "jfif" | "jpe" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "bmp" | "dib" => "image/bmp",
        "ico" | "cur" => "image/x-icon",
        "svg" => "image/svg+xml",
        "mp4" | "m4v" | "mov" => "video/mp4",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "ogv" => "video/ogg",
        "mp3" => "audio/mpeg",
        "m4a" | "aac" => "audio/mp4",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        "ogg" | "oga" | "opus" => "audio/ogg",
        "pdf" => "application/pdf",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}

// -------------------------------------------------------------------- small pictures

type Order = (Request<Vec<u8>>, UriSchemeResponder);

/// Makes small pictures in a few threads, the latest wish first: what was asked
/// for before has most likely been scrolled away.
pub struct Artists(Mutex<Option<Sender<Order>>>);

impl Default for Artists {
    fn default() -> Self {
        let (to, from) = channel::<Order>();
        let line = Arc::new((Mutex::new(Vec::<Order>::new()), std::sync::Condvar::new()));
        for _ in 0..3 {
            let line = line.clone();
            std::thread::spawn(move || loop {
                let mut orders = line.0.lock().unwrap();
                while orders.is_empty() {
                    orders = line.1.wait(orders).unwrap();
                }
                let (request, responder) = orders.pop().unwrap();
                drop(orders);
                let size = asked(&request, "s").and_then(|s| s.parse().ok()).unwrap_or(64u32).clamp(16, 1600);
                let icon = asked(&request, "i").is_some();
                let picture = havan_shell::image(&path_of(&request), size, icon);
                responder.respond(match picture {
                    Some(p) => Response::builder()
                        .header(header::CONTENT_TYPE, "image/png")
                        .header(header::CACHE_CONTROL, "max-age=600")
                        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                        .body(p.png())
                        .unwrap(),
                    None => nothing(StatusCode::NOT_FOUND),
                });
            });
        }
        std::thread::spawn(move || {
            for order in from {
                line.0.lock().unwrap().push(order);
                line.1.notify_one();
            }
        });
        Self(Mutex::new(Some(to)))
    }
}

/// `thumb://localhost/<path>?s=64` is a small picture of a file, with `&i=1` its icon.
pub fn thumb(context: UriSchemeContext<Wry>, request: Request<Vec<u8>>, responder: UriSchemeResponder) {
    let to = context.app_handle().state::<Core>().artists.0.lock().unwrap().clone();
    if let Some(to) = to {
        let _ = to.send((request, responder));
    }
}

// -------------------------------------------------------------------- texts

#[derive(Serialize, Debug, PartialEq)]
pub struct Text {
    pub text: String,
    /// There is more of it than is shown.
    pub more: bool,
}

const MOST: usize = 512 << 10;

pub fn text(core: &Core, path: &Path, access: &Access) -> Result<Option<Text>, Error> {
    let mut data = Vec::new();
    match core.archives.find(path, false, access)? {
        Found::Disk(path) => drop(File::open(path)?.take(MOST as u64 + 1).read_to_end(&mut data)?),
        Found::Inside { archive, node, .. } => data = archive.peek(node, MOST + 1, access)?,
    }
    let more = data.len() > MOST;
    data.truncate(MOST);
    Ok(decode(&data, more).map(|text| Text { text, more }))
}

/// `None` when it is not a text at all.
fn decode(mut data: &[u8], cut: bool) -> Option<String> {
    // the last letter may have been cut in two
    if let Err(e) = std::str::from_utf8(data) {
        if cut && data.len() - e.valid_up_to() < 4 {
            data = &data[..e.valid_up_to()];
        }
    }
    let guess = || {
        let mut detector = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Deny);
        detector.feed(data, true);
        detector.guess(Some(b"ua"), chardetng::Utf8Detection::Allow)
    };
    let encoding = match data {
        [0xef, 0xbb, 0xbf, ..] => encoding_rs::UTF_8,
        [0xff, 0xfe, ..] => encoding_rs::UTF_16LE,
        [0xfe, 0xff, ..] => encoding_rs::UTF_16BE,
        // no text has these
        _ if data.iter().any(|b| *b < 9 || (*b > 13 && *b < 27)) => return None,
        _ => match std::str::from_utf8(data) {
            Ok(_) => encoding_rs::UTF_8,
            Err(_) => guess(),
        },
    };
    let (text, _, _) = encoding.decode(data);
    let strange = text.chars().filter(|c| *c == '\u{fffd}').count();
    (strange * 20 <= text.chars().count()).then(|| text.into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        assert_eq!(span("bytes=0-", 100), Some((0, 99)));
        assert_eq!(span("bytes=5-9", 100), Some((5, 9)));
        assert_eq!(span("bytes=90-200", 100), Some((90, 99)));
        assert_eq!(span("bytes=-10", 100), Some((90, 99)));
        assert_eq!(span("bytes=100-", 100), None);
        assert_eq!(span("bytes=0-", 0), None);
        assert_eq!(span("щось", 5), None);
    }

    #[test]
    fn alphabets() {
        let sample = "Привіт! Це звичайний лист українською мовою, у якому є літери ї, є та ґ.\r\nДругий рядок.";
        assert_eq!(decode(sample.as_bytes(), false).as_deref(), Some(sample));
        let (old, _, bad) = encoding_rs::WINDOWS_1251.encode(sample);
        assert!(!bad);
        assert_eq!(decode(&old, false).as_deref(), Some(sample));
        let dos = "Это обычное письмо на русском языке, набранное в старом редакторе.";
        let (old, _, _) = encoding_rs::IBM866.encode(dos);
        assert_eq!(decode(&old, false).as_deref(), Some(dos));
        let wide: Vec<u8> = [0xff, 0xfe].into_iter().chain(sample.encode_utf16().flat_map(u16::to_le_bytes)).collect();
        assert_eq!(decode(&wide, false).as_deref(), Some(sample));
        assert_eq!(decode(b"\x7fELF\x02\x01\x01\0\0", false), None);
        assert_eq!(decode(&sample.as_bytes()[..11], true).as_deref(), Some("Приві"));
        assert_eq!(decode(b"", false).as_deref(), Some(""));
    }
}
