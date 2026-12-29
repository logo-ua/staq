//! Makes archives, changes them, and checks what is inside.
use havan_core::archive::{Access, Archive, Sink};
use havan_core::pack::{change, create, Change, Kind, Level, Options};
use havan_core::seven::{Error, Outcome, Step};
use havan_core::tree::ROOT;
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

type Files = BTreeMap<String, Option<Vec<u8>>>;

fn sample(to: &Path) -> Vec<PathBuf> {
    std::fs::create_dir_all(to.join("папка/глибше/порожня")).unwrap();
    std::fs::write(to.join("Звіт.txt"), "Привіт, море!\n").unwrap();
    std::fs::write(to.join("порожній.txt"), "").unwrap();
    std::fs::write(to.join("папка/глибше/a.txt"), "aaa\n").unwrap();
    let mut x = 1u32;
    let noise: Vec<u8> = (0..900_000).map(|i| { x = x.wrapping_mul(1664525).wrapping_add(1013904223); if i < 500_000 { (x >> 24) as u8 } else { b'w' } }).collect();
    std::fs::write(to.join("папка/велике.bin"), noise).unwrap();
    vec![to.join("Звіт.txt"), to.join("порожній.txt"), to.join("папка")]
}

fn on_disk(at: &Path, name: String, to: &mut Files) {
    if at.is_dir() {
        if !name.is_empty() {
            to.insert(name.clone(), None);
        }
        for e in std::fs::read_dir(at).unwrap().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            on_disk(&e.path(), if name.is_empty() { n } else { format!("{name}/{n}") }, to);
        }
    } else {
        to.insert(name, Some(std::fs::read(at).unwrap()));
    }
}

#[derive(Clone, Default)]
struct Buffer(Arc<Mutex<Vec<u8>>>);
impl Write for Buffer {
    fn write(&mut self, d: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend(d);
        Ok(d.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
#[derive(Default)]
struct Collect(BTreeMap<u32, Buffer>, Vec<(u32, Outcome)>);
impl Sink for Collect {
    fn file(&mut self, node: u32) -> Step {
        Step::Write(Box::new(self.0.entry(node).or_default().clone()))
    }
    fn done(&mut self, node: u32, outcome: Outcome, _: bool) -> bool {
        self.0.entry(node).or_default();
        if outcome != Outcome::Good {
            self.1.push((node, outcome));
        }
        true
    }
    fn again(&mut self, node: u32) {
        self.0.remove(&node);
    }
}

fn in_archive(path: &Path, access: &Access) -> Files {
    let a = Archive::open(path, access).unwrap();
    let all = a.tree.under(ROOT);
    let sink = Arc::new(Mutex::new(Collect::default()));
    a.take_out(&all, sink.clone(), access).unwrap();
    let got = sink.lock().unwrap();
    assert!(got.1.is_empty(), "{path:?} {:?}", got.1);
    all[1..].iter().map(|n| (a.tree.path(*n), (!a.tree.get(*n).dir).then(|| got.0[n].0.lock().unwrap().clone()))).collect()
}

fn with(passwords: &'static [&'static str]) -> (Access, Arc<AtomicU32>) {
    let asked = Arc::new(AtomicU32::new(0));
    let n = asked.clone();
    (Access { ask: Arc::new(move |_| passwords.get(n.fetch_add(1, Ordering::Relaxed) as usize).map(|s| s.to_string())), ..Default::default() }, asked)
}

/// Another program has to agree that the archive is good.
fn judge(path: &Path, password: &str) {
    if cfg!(windows) {
        return;
    }
    let rar = path.extension().is_some_and(|e| e == "rar");
    let lock = if rar && password.is_empty() { "-p-".into() } else { format!("-p{password}") };
    let out = std::process::Command::new(if rar { "unrar" } else { "7z" }).args(["t", &lock]).arg(path).output().unwrap();
    assert!(out.status.success(), "{path:?}\n{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
}

const KINDS: [Kind; 6] = [Kind::Zip, Kind::Rar, Kind::Seven, Kind::Tar, Kind::TarGz, Kind::TarXz];

#[test]
fn made_and_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let files = sample(&dir.path().join("in"));
    let mut expected = Files::new();
    on_disk(&dir.path().join("in"), String::new(), &mut expected);
    assert_eq!(expected.len(), 7);
    for kind in KINDS {
        for level in [Level::None, Level::Fast, Level::Normal, Level::Best] {
            let to = dir.path().join(format!("{level:?}.{}", kind.extension()));
            let (made, missed) = create(&files, &to, &Options { kind, level, ..Default::default() }, &Access::default()).unwrap();
            assert_eq!((made, missed.len()), (vec![to.clone()], 0));
            assert_eq!(in_archive(&to, &Access::default()), expected, "{to:?}");
            judge(&to, "");
            println!("{:?} {level:?} {}", kind, std::fs::metadata(&to).unwrap().len());
        }
    }
    let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().contains('~')).collect();
    assert!(left.is_empty());
}

#[test]
fn locked_and_cut() {
    let dir = tempfile::tempdir().unwrap();
    let files = sample(&dir.path().join("in"));
    let mut expected = Files::new();
    on_disk(&dir.path().join("in"), String::new(), &mut expected);
    for (kind, hide) in [(Kind::Zip, false), (Kind::Seven, false), (Kind::Seven, true), (Kind::Rar, false), (Kind::Rar, true)] {
        for part in [None, Some(200_000)] {
            let to = dir.path().join(format!("{hide}{}.{}", part.is_some(), kind.extension()));
            let options = Options { kind, password: Some("wave7".into()), hide, part, ..Default::default() };
            let (made, _) = create(&files, &to, &options, &Access::default()).unwrap();
            let first = made[0].clone();
            assert!(made.iter().all(|f| f.exists()) && (made.len() > 1) == part.is_some(), "{made:?}");
            let ending = if kind == Kind::Rar { ".part1.rar" } else { ".001" };
            assert_eq!(first.to_string_lossy().ends_with(ending), part.is_some(), "{first:?}");
            let (access, asked) = with(&["no", "wave7"]);
            assert_eq!(in_archive(&first, &access), expected, "{first:?}");
            assert_eq!(asked.load(Ordering::Relaxed), 2, "{first:?}");
            judge(&first, "wave7");
            // the same wrong password twice, or none at all
            let (access, _) = with(&["no"]);
            match Archive::open(&first, &access) {
                Err(Error::Cancelled) => assert!(hide),
                Ok(a) => assert!(matches!(a.take_out(&a.tree.under(ROOT), Arc::new(Mutex::new(Collect::default())), &access), Err(Error::Cancelled))),
                Err(e) => panic!("{e:?}"),
            }
        }
    }
}

#[test]
fn changed() {
    let dir = tempfile::tempdir().unwrap();
    let files = sample(&dir.path().join("in"));
    let more = dir.path().join("more");
    std::fs::create_dir_all(more.join("глибше")).unwrap();
    std::fs::write(more.join("глибше/a.txt"), "нове\n").unwrap();
    std::fs::write(more.join("глибше/б.txt"), "ще\n").unwrap();
    let plain = [Kind::Zip, Kind::Seven, Kind::Tar, Kind::Rar].map(|k| (k, None, false));
    let locked = [(Kind::Zip, false), (Kind::Seven, false), (Kind::Seven, true), (Kind::Rar, false), (Kind::Rar, true)].map(|(k, hide)| (k, Some("wave7"), hide));
    for (kind, password, hide) in plain.into_iter().chain(locked) {
        let to = dir.path().join(format!("{}{hide}.{}", password.is_some(), kind.extension()));
        create(&files, &to, &Options { kind, password: password.map(Into::into), hide, ..Default::default() }, &Access::default()).unwrap();
        let mut expected = in_archive(&to, &with(&["wave7"]).0);
        let open = || {
            let a = Archive::open(&to, &with(&["wave7"]).0).unwrap();
            let find = |p: &str| p.split('/').try_fold(ROOT, |n, part| a.tree.find(n, part)).unwrap();
            (a.clone(), find("папка"), find("Звіт.txt"))
        };
        // replaces one file and adds another
        let (a, folder, _) = open();
        change(&a, Change::Add { files: &[(more.join("глибше"), "глибше".into())], to: folder }, &with(&["wave7"]).0, || {}).unwrap();
        expected.insert("папка/глибше/a.txt".into(), Some("нове\n".into()));
        expected.insert("папка/глибше/б.txt".into(), Some("ще\n".into()));
        assert_eq!(in_archive(&to, &with(&["wave7"]).0), expected, "{to:?}");
        // a new name for a folder
        let (a, folder, _) = open();
        change(&a, Change::Rename { node: folder, name: "тека" }, &with(&["wave7"]).0, || {}).unwrap();
        expected = expected.into_iter().map(|(k, v)| (k.replacen("папка", "тека", 1), v)).collect();
        assert_eq!(in_archive(&to, &with(&["wave7"]).0), expected, "{to:?}");
        // less, and an empty folder
        let a = Archive::open(&to, &with(&["wave7"]).0).unwrap();
        let gone = [a.tree.find(ROOT, "Звіт.txt").unwrap(), a.tree.find(a.tree.find(ROOT, "тека").unwrap(), "велике.bin").unwrap()];
        change(&a, Change::Remove(&gone), &with(&["wave7"]).0, || {}).unwrap();
        expected.remove("Звіт.txt");
        expected.remove("тека/велике.bin");
        assert_eq!(in_archive(&to, &with(&["wave7"]).0), expected, "{to:?}");
        let a = Archive::open(&to, &with(&["wave7"]).0).unwrap();
        change(&a, Change::Folder { to: ROOT, name: "нова" }, &with(&["wave7"]).0, || {}).unwrap();
        expected.insert("нова".into(), None);
        assert_eq!(in_archive(&to, &with(&["wave7"]).0), expected, "{to:?}");
        judge(&to, "wave7");
        if hide {
            assert!(matches!(Archive::open(&to, &with(&[]).0), Err(Error::Cancelled)), "{to:?}");
        } else if password.is_some() {
            let a = Archive::open(&to, &with(&[]).0).unwrap();
            assert!(a.tree.nodes.iter().filter(|n| !n.dir && n.size != Some(0)).all(|n| n.locked), "{to:?}");
        }
    }
}

/// RAR is packed by code of our own, so it gets everything that is hard to pack.
#[test]
fn strange_data_in_rar() {
    let mut x = 88_172_645_463_325_252u64;
    let mut next = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    let sizes = [1, 2, 3, 4, 5, 7, 8, 9, 100, 1023, 1024, 4095, 4096, 4097, 4101, 32_767, 32_768, 32_769, 65_537, 131_073, 262_145, 1_048_575, 1_048_576, 1_048_577, 2_097_160];
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("in");
    std::fs::create_dir(&from).unwrap();
    for (n, size) in sizes.into_iter().enumerate() {
        for kind in 0..10 {
            if size > 300_000 && (n + kind) % 3 > 0 {
                continue;
            }
            let mut data: Vec<u8> = Vec::with_capacity(size + 5000);
            match kind {
                0 => data.resize(size, 7),
                1 => data.extend((0..size).map(|_| next() as u8)),
                2 => { let step = next() as usize % 9000 + 1; let one: Vec<u8> = (0..step).map(|_| next() as u8).collect(); data.extend(one.iter().cycle().take(size)) }
                3 => data.extend((0..size).map(|_| (next() % 100 + 1).ilog2() as u8)),
                4 => data.extend((0..size / 7 + 1).flat_map(|i| format!("{:06}\n", i + 1_234).into_bytes())), // numbers
                5 => data.extend((0..size / 4 + 1).flat_map(|i| (((i as f32 / 9.0).sin() * 9000.0 + (next() % 60) as f32) as i16 as i32).to_le_bytes())), // sound
                6 => while data.len() < size { data.extend((0..next() % 30).map(|_| next() as u8)); let to = (next() % 9 * 4000) as i32 - data.len() as i32 - 5; data.push(0xe8 + (next() % 2) as u8); data.extend(to.to_le_bytes()) }, // calls
                7 => while data.len() < size { let b = next() as u8; data.extend(std::iter::repeat_n(b, [1, 2, 300, 4096, 4097, 4101, 9000][next() as usize % 7])); data.push(next() as u8) },
                8 => { data.extend((0..99).map(|_| next() as u8)); while data.len() < size { let back = [1, 2, 256, 257, 8192, 8193, 0x40000, 0x40001][next() as usize % 8].min(data.len()); let at = data.len() - back; (0..next() % 40 + 2).for_each(|i| data.push(data[at + i as usize])); data.push(next() as u8) } }
                _ => data.extend((0..size).map(|i| if i / 40_000 % 2 == 0 { b'a' + (i % 13) as u8 } else { next() as u8 })),
            }
            data.truncate(size);
            std::fs::write(from.join(format!("{size}-{kind}")), data).unwrap();
        }
    }
    let mut expected = Files::new();
    on_disk(&from, "in".into(), &mut expected);
    for (level, part) in [(Level::Fast, None), (Level::Normal, Some(3_000_000)), (Level::Best, None)] {
        let to = dir.path().join(format!("{level:?}.rar"));
        let (made, missed) = create(&[from.clone()], &to, &Options { kind: Kind::Rar, level, part, ..Default::default() }, &Access::default()).unwrap();
        let first = made[0].clone();
        assert!(missed.is_empty());
        assert!(in_archive(&first, &Access::default()) == expected, "{level:?}");
        judge(&first, "");
    }
}

/// An archive made inside the folder it is made of has everything but itself.
#[test]
fn does_not_eat_itself() {
    for kind in KINDS {
        for part in [None, Some(150_000)] {
            let dir = tempfile::tempdir().unwrap();
            let folder = dir.path().join("усе");
            sample(&folder);
            let mut expected = Files::new();
            on_disk(&folder, "усе".into(), &mut expected);
            let to = folder.join(format!("а.{}", kind.extension()));
            let (made, _) = create(&[folder.clone()], &to, &Options { kind, part, ..Default::default() }, &Access::default()).unwrap();
            let first = made[0].clone();
            assert_eq!(in_archive(&first, &Access::default()), expected, "{first:?}");
        }
    }
}

/// Whatever is done to an archive, it holds what a folder would hold after the same.
#[test]
fn many_changes() {
    let mut x = 0x2545_f491_4f6c_dd1du64;
    let mut random = move |n: u64| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x % n
    };
    for (kind, password, hide) in [(Kind::Zip, "", false), (Kind::Seven, "", false), (Kind::Tar, "", false), (Kind::Rar, "", false), (Kind::Rar, "wave7", false), (Kind::Rar, "wave7", true)] {
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join(format!("a.{}", kind.extension()));
        let new = dir.path().join("new");
        std::fs::write(&new, "початок").unwrap();
        create(&[new.clone()], &to, &Options { kind, hide, password: Some(password.into()), ..Default::default() }, &Access::default()).unwrap();
        let mut expected = Files::from([("new".to_string(), Some("початок".into()))]);
        let access = || with(&["wave7", "wave7"]).0;
        for round in 0..45 {
            let a = Archive::open(&to, &access()).unwrap();
            let nodes = a.tree.under(ROOT);
            let node = nodes[random(nodes.len() as u64) as usize];
            let (path, folder) = (a.tree.path(node), a.tree.get(node).dir);
            let up = if folder { node } else { a.tree.get(node).parent };
            let place = |name: &str| if up == ROOT { name.to_string() } else { format!("{}/{name}", a.tree.path(up)) };
            let name = ["один.txt", "два", "три.bin", "a", "дуже довга назва, яка сама займає більше ніж сто двадцять сім байтів, щоб число перед нею стало довшим.txt"][random(5) as usize];
            let there = expected.get(&place(name)).cloned();
            match random(5) {
                0 | 1 if there.as_ref().is_none_or(|t| t.is_some()) => {
                    let size = [0, 5, 3000, 200_000][random(4) as usize];
                    let data: Vec<u8> = (0..size).map(|i| if i % 1000 < 500 { random(256) as u8 } else { 32 }).collect();
                    std::fs::write(&new, &data).unwrap();
                    change(&a, Change::Add { files: &[(new.clone(), name.into())], to: up }, &access(), || {}).unwrap();
                    expected.insert(place(name), Some(data));
                }
                2 if there.is_none() => {
                    change(&a, Change::Folder { to: up, name }, &access(), || {}).unwrap();
                    expected.insert(place(name), None);
                }
                3 if node != ROOT && expected.len() > 4 => {
                    change(&a, Change::Remove(&[node]), &access(), || {}).unwrap();
                    expected.retain(|k, _| *k != path && !k.starts_with(&format!("{path}/")));
                }
                4 if node != ROOT => {
                    let to = path.rsplit_once('/').map_or(name.to_string(), |(up, _)| format!("{up}/{name}"));
                    if expected.contains_key(&to) {
                        continue;
                    }
                    change(&a, Change::Rename { node, name }, &access(), || {}).unwrap();
                    let moved = |k: &String| k.strip_prefix(&path).filter(|r| r.is_empty() || r.starts_with('/')).map(|r| format!("{to}{r}"));
                    expected = expected.into_iter().map(|(k, v)| (moved(&k).unwrap_or(k), v)).collect();
                }
                _ => continue,
            }
            assert!(in_archive(&to, &access()) == expected, "{to:?} {password} {hide} round {round}");
        }
        assert!(!expected.is_empty());
        judge(&to, password);
    }
}

/// Archives made by WinRAR itself stay good for it, or stay as they are.
#[test]
fn changes_what_winrar_has_made() {
    let Some(from) = std::env::var_os("HAVAN_SAMPLES").map(std::path::PathBuf::from) else { return };
    let access = || with(&["хвиля7", "хвиля7"]).0;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("нове.txt"), "нове").unwrap();
    for (name, password) in [("a.rar", ""), ("comment.rar", ""), ("lock.rar", "хвиля7"), ("lock-names.rar", "хвиля7")] {
        let file = dir.path().join(name);
        std::fs::copy(from.join(name), &file).unwrap();
        let mut expected = in_archive(&file, &access());
        let open = || Archive::open(&file, &access()).unwrap();
        let a = open();
        let find = |a: &Archive, p: &str| p.split('/').try_fold(ROOT, |n, part| a.tree.find(n, part)).unwrap();
        change(&a, Change::Add { files: &[(dir.path().join("нове.txt"), "нове.txt".into())], to: find(&a, "папка/глибше") }, &access(), || {}).unwrap();
        expected.insert("папка/глибше/нове.txt".into(), Some("нове".into()));
        assert_eq!(in_archive(&file, &access()), expected, "{name}");
        let a = open();
        change(&a, Change::Rename { node: find(&a, "папка"), name: "дуже довга нова назва" }, &access(), || {}).unwrap();
        expected = expected.into_iter().map(|(k, v)| (k.replacen("папка", "дуже довга нова назва", 1), v)).collect();
        assert_eq!(in_archive(&file, &access()), expected, "{name}");
        judge(&file, password);
        let a = open();
        change(&a, Change::Remove(&[find(&a, "дуже довга нова назва/велике.bin"), find(&a, "порожній.txt")]), &access(), || {}).unwrap();
        expected.remove("дуже довга нова назва/велике.bin");
        expected.remove("порожній.txt");
        assert_eq!(in_archive(&file, &access()), expected, "{name}");
        judge(&file, password);
        assert_eq!(open().comment.as_deref().map(str::trim), (name == "comment.rar").then_some("Привіт!"));
        if !password.is_empty() {
            // another password has no business there
            let a = Archive::open(&file, &with(if name == "lock.rar" { &[] } else { &["хвиля7"] }).0).unwrap();
            let r = change(&a, Change::Folder { to: ROOT, name: "ні" }, &with(&["інший"]).0, || {});
            assert!(if name == "lock.rar" { matches!(r, Err(Error::Password { wrong: true })) } else { r.is_ok() }, "{name} {r:?}");
        }
    }
    for name in ["solid.rar", "recovery.rar", "settled.rar", "parts.part1.rar", "sfxrar.exe"] {
        let a = Archive::open(&from.join(name), &access()).unwrap();
        assert!(a.file_to_change().is_none(), "{name}");
    }
}

#[test]
fn stopped() {
    let dir = tempfile::tempdir().unwrap();
    let files = sample(&dir.path().join("in"));
    for kind in KINDS {
        let access = Access::default();
        let cancel = access.cancel.clone();
        let access = Access { tick: Arc::new(move |_, _| { cancel.set(); false }), ..access };
        let to = dir.path().join(format!("x.{}", kind.extension()));
        let r = create(&files, &to, &Options { kind, ..Default::default() }, &access);
        assert!(matches!(r, Err(Error::Cancelled)), "{kind:?} {:?}", r.map(|r| r.0));
    }
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}
