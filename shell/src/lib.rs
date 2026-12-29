//! What the desktop of the computer offers to a file manager: disks, the bin,
//! the clipboard, pictures of files, its own menu, and dragging.

use serde::Serialize;
use std::path::PathBuf;

/// A folder everybody has.
#[derive(Debug, Clone, Serialize)]
pub struct Known {
    pub kind: &'static str,
    pub path: PathBuf,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Drive {
    pub path: PathBuf,
    pub label: String,
    /// `fixed`, `removable`, `network`, `optical`.
    pub kind: &'static str,
    pub free: u64,
    /// Nothing when there is no disc in the drive.
    pub total: u64,
}

/// Something in the bin.
#[derive(Debug, Clone, Serialize)]
pub struct Binned {
    /// What the system calls it, to find it again.
    pub id: String,
    pub name: String,
    /// The folder it was in.
    pub from: String,
    pub dir: bool,
    pub size: Option<u64>,
    /// Milliseconds since 1970.
    pub gone: Option<i64>,
}

/// A picture, four bytes for a point, from the upper left corner.
#[derive(Clone, PartialEq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Picture {
    pub fn png(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, self.width, self.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        if let Ok(mut writer) = encoder.write_header() {
            let _ = writer.write_image_data(&self.rgba);
        }
        out
    }
}

/// What a drop does with the files.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    None,
    Copy,
    Move,
    Link,
}

/// Which effect a drop has, by the keys that are held and the disks.
pub fn effect(ctrl: bool, shift: bool, allowed: &[Effect], near: bool) -> Effect {
    let wish = match (ctrl, shift) {
        (true, false) => Effect::Copy,
        (false, true) => Effect::Move,
        _ if near => Effect::Move,
        _ => Effect::Copy,
    };
    let may = |e: &Effect| allowed.contains(e);
    Some(wish).filter(may).or(Some(Effect::Copy).filter(may)).or(Some(Effect::Move).filter(may)).unwrap_or(Effect::None)
}

#[cfg(windows)]
mod bin;
#[cfg(windows)]
mod clipboard;
#[cfg(windows)]
mod com;
#[cfg(windows)]
pub mod drag;
#[cfg(windows)]
mod items;
#[cfg(windows)]
mod menu;
#[cfg(windows)]
pub use {bin::*, clipboard::*, items::*, menu::*};

#[cfg(not(windows))]
mod other;
#[cfg(not(windows))]
pub use other::*;

#[cfg(test)]
mod tests {
    use super::{effect, Effect::*};

    #[test]
    fn effects() {
        assert_eq!(effect(false, false, &[Copy, Move, Link], true), Move);
        assert_eq!(effect(false, false, &[Copy, Move, Link], false), Copy);
        assert_eq!(effect(true, false, &[Copy, Move], true), Copy);
        assert_eq!(effect(false, true, &[Copy, Move], false), Move);
        // a browser gives only copies
        assert_eq!(effect(false, true, &[Copy, Link], true), Copy);
        assert_eq!(effect(false, false, &[], true), None);
    }
}
