//! Enough of a desktop to try the program on a machine without Windows.

use crate::{Binned, Drive, Known, Picture};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Debug)]
pub enum Kept {
    NoBin(PathBuf),
    Failed(PathBuf, io::Error),
}

pub fn known() -> Vec<Known> {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or("/".into()));
    [("downloads", "Downloads"), ("desktop", "Desktop"), ("documents", "Documents"), ("pictures", "Pictures"), ("music", "Music"), ("videos", "Videos"), ("home", "")]
        .map(|(kind, name)| Known { kind, path: home.join(name) })
        .into_iter()
        .filter(|k| k.path.is_dir())
        .collect()
}

pub fn quiet() {}

pub fn letters() -> u32 {
    4
}

pub fn drives() -> Vec<Drive> {
    vec![Drive { path: "/".into(), label: "Диск".into(), kind: "fixed", free: 61 << 30, total: 256 << 30 }]
}

pub fn open(path: &Path) -> io::Result<()> {
    println!("open {}", path.display());
    Ok(())
}
pub fn open_with(path: &Path) -> io::Result<()> {
    open(path)
}
pub fn properties(_: isize, path: &Path) -> io::Result<()> {
    open(path)
}
pub fn follow(_: &Path) -> Option<PathBuf> {
    None
}
pub fn image(_: &Path, _: u32, _: bool) -> Option<Picture> {
    None
}
pub fn kind(_: &Path) -> Option<String> {
    None
}
pub fn eject(_: &Path) -> io::Result<()> {
    Ok(())
}
pub fn system_menu(_: isize, files: &[PathBuf], _: i32, _: i32) -> io::Result<()> {
    println!("menu {files:?}");
    Ok(())
}

static CLIP: Mutex<(Vec<PathBuf>, bool, u32)> = Mutex::new((Vec::new(), false, 0));

pub fn put_files(_: isize, files: &[PathBuf], cut: bool, _: Option<&str>) -> io::Result<()> {
    let mut clip = CLIP.lock().unwrap();
    *clip = (files.to_vec(), cut, clip.2 + 1);
    Ok(())
}
pub fn get_files(_: isize) -> Option<(Vec<PathBuf>, bool)> {
    let clip = CLIP.lock().unwrap();
    Some((clip.0.clone(), clip.1)).filter(|c| !c.0.is_empty())
}
pub fn has_files() -> bool {
    get_files(0).is_some()
}
pub fn clipboard_age() -> u32 {
    CLIP.lock().unwrap().2
}
pub fn clear_clipboard(_: isize) {
    let mut clip = CLIP.lock().unwrap();
    *clip = (Vec::new(), false, clip.2 + 1);
}

pub fn recycle(files: &[PathBuf], told: &(dyn Fn(usize) -> bool + Sync)) -> Vec<Kept> {
    let one = |(_, f): (usize, &PathBuf)| trash::delete(f).err().map(|e| Kept::Failed(f.clone(), io::Error::other(e.to_string())));
    files.iter().enumerate().take_while(|(i, _)| told(*i)).filter_map(one).collect()
}
pub fn has_bin(_: &Path) -> bool {
    true
}
pub fn bin_state() -> (u64, u64) {
    (bin_list().len() as u64, 0)
}
fn all() -> Vec<trash::TrashItem> {
    trash::os_limited::list().unwrap_or_default()
}
pub fn bin_list() -> Vec<Binned> {
    all()
        .into_iter()
        .map(|i| {
            let about = trash::os_limited::metadata(&i).ok();
            let size = about.and_then(|a| if let trash::TrashItemSize::Bytes(n) = a.size { Some(n) } else { None });
            Binned {
                id: i.id.to_string_lossy().into_owned(),
                name: i.name.to_string_lossy().into_owned(),
                from: i.original_parent.to_string_lossy().into_owned(),
                dir: size.is_none(),
                size,
                gone: Some(i.time_deleted * 1000),
            }
        })
        .collect()
}
fn some(what: &[Binned]) -> Vec<trash::TrashItem> {
    all().into_iter().filter(|i| what.iter().any(|w| i.id.to_string_lossy() == w.id)).collect()
}
pub fn bin_restore(what: &[Binned]) -> Vec<(String, io::Error)> {
    trash::os_limited::restore_all(some(what)).err().map(|e| (String::new(), io::Error::other(e.to_string()))).into_iter().collect()
}
pub fn bin_purge(what: &[Binned]) -> Vec<(String, io::Error)> {
    trash::os_limited::purge_all(some(what)).err().map(|e| (String::new(), io::Error::other(e.to_string()))).into_iter().collect()
}
pub fn bin_empty() -> io::Result<()> {
    trash::os_limited::purge_all(all()).map_err(|e| io::Error::other(e.to_string()))
}
