//! Tries what does not need a window.
use havan_shell::*;
use std::path::PathBuf;

fn main() {
    let dir = std::env::temp_dir().join("проба гавані");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("тека")).unwrap();
    let files: Vec<PathBuf> = ["перший файл.txt", "другий.txt"].map(|n| dir.join(n)).into();
    files.iter().for_each(|f| std::fs::write(f, "вміст").unwrap());
    println!("known: {:?}", known().iter().map(|k| (k.kind, k.path.display().to_string())).collect::<Vec<_>>());
    println!("drives: {:?}", drives());
    println!("kind: {:?}", kind(&files[0]));
    let age = clipboard_age();
    for cut in [false, true] {
        put_files(0, &files, cut, None).unwrap();
        assert_eq!(get_files(0), Some((files.clone(), cut)));
        assert!(has_files() && clipboard_age() != age);
    }
    put_files(0, &[], false, Some("тільки назви")).unwrap();
    assert!(!has_files() && get_files(0).is_none());
    println!("clipboard: good");
    if let Some(exe) = std::env::args().nth(1).map(PathBuf::from) {
        for icon in [true, false] {
            match image(&exe, 48, icon) {
                Some(p) => {
                    println!("image icon={icon}: {}×{} {} bytes of png", p.width, p.height, p.png().len());
                    std::fs::write(format!("probe-{icon}.png"), p.png()).unwrap();
                }
                None => println!("image icon={icon}: none"),
            }
        }
    }
    println!("has bin: {}", has_bin(&files[0]));
    let kept = recycle(&files[..1], &|_| true);
    println!("recycle: {kept:?}, still there: {}", files[0].exists());
    let list = bin_list();
    println!("bin: {:?} {list:?}", bin_state());
    let one: Vec<_> = list.into_iter().filter(|b| b.name == "перший файл.txt").collect();
    println!("restore: {:?}, there again: {}", bin_restore(&one), files[0].exists());
}
