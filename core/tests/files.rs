//! Copies, moves, deletes and unpacks real files, and checks that nothing is
//! lost, half-done or put where it does not belong.
use havan_core::archive::Archives;
use havan_core::seven::Error;
use havan_core::work::*;
use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::sync::atomic::Ordering::Relaxed;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

type Tree = BTreeMap<String, Option<Vec<u8>>>;

fn tree(at: &Path) -> Tree {
    fn go(at: &Path, name: String, to: &mut Tree) {
        let m = fs::symlink_metadata(at).unwrap();
        if m.is_dir() {
            if !name.is_empty() {
                to.insert(name.clone(), None);
            }
            for e in fs::read_dir(at).unwrap().flatten() {
                let n = e.file_name().to_string_lossy().into_owned();
                go(&e.path(), if name.is_empty() { n } else { format!("{name}/{n}") }, to);
            }
        } else {
            to.insert(name, Some(fs::read(at).unwrap_or_default()));
        }
    }
    let mut to = Tree::new();
    go(at, String::new(), &mut to);
    to
}

fn grow(at: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = at.join(name);
        if name.ends_with('/') {
            fs::create_dir_all(path).unwrap();
        } else {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
    }
}

#[derive(Default)]
struct Person {
    clashes: Mutex<VecDeque<Answer>>,
    replies: Mutex<VecDeque<Reply>>,
    passwords: Mutex<VecDeque<&'static str>>,
    asked: Mutex<Vec<String>>,
}
impl Host for Person {
    fn password(&self, archive: &str, wrong: bool) -> Option<String> {
        self.asked.lock().unwrap().push(format!("password {archive} {wrong}"));
        self.passwords.lock().unwrap().pop_front().map(Into::into)
    }
    fn clash(&self, c: &Clash) -> Answer {
        self.asked.lock().unwrap().push(format!("clash {}{}", c.name, if c.new.dir && c.old.dir { "/" } else { "" }));
        self.clashes.lock().unwrap().pop_front().expect("an answer")
    }
    fn trouble(&self, t: &Trouble) -> Reply {
        self.asked.lock().unwrap().push(format!("trouble {} {}", t.name, t.why.kind));
        self.replies.lock().unwrap().pop_front().expect("a reply")
    }
}

struct Set {
    dir: tempfile::TempDir,
    person: Arc<Person>,
    archives: Arc<Archives>,
}
impl Set {
    fn new() -> Self {
        Self { dir: tempfile::tempdir().unwrap(), person: Default::default(), archives: Default::default() }
    }
    fn at(&self, p: &str) -> PathBuf {
        self.dir.path().join(p)
    }
    fn worker(&self) -> Worker {
        Worker::new(self.person.clone(), self.archives.clone())
    }
    fn say(&self, answers: &[(Choice, bool)]) {
        self.person.clashes.lock().unwrap().extend(answers.iter().map(|(choice, all)| Answer { choice: *choice, all: *all }));
    }
    fn asked(&self) -> Vec<String> {
        assert!(self.person.clashes.lock().unwrap().is_empty(), "answers nobody asked for");
        std::mem::take(&mut *self.person.asked.lock().unwrap())
    }
    fn left(&self) {
        let half: Vec<_> = tree(self.dir.path()).into_keys().filter(|k| k.contains('~')).collect();
        assert!(half.is_empty(), "{half:?}");
    }
}

/// Another disk, where there is one.
fn far() -> tempfile::TempDir {
    if cfg!(windows) { tempfile::tempdir().unwrap() } else { tempfile::tempdir_in("/dev/shm").unwrap() }
}

const SMALL: &[(&str, &str)] = &[("папка/a.txt", "a"), ("папка/b/c.txt", "c"), ("папка/порожня/", ""), ("звіт.txt", "звіт")];

#[test]
fn copies() {
    let s = Set::new();
    grow(&s.at("from"), SMALL);
    fs::create_dir(s.at("to")).unwrap();
    let was = tree(&s.at("from"));
    let w = s.worker();
    let progress = w.progress.clone();
    let (r, e) = w.bring(&[s.at("from/папка"), s.at("from/звіт.txt")], &s.at("to"), false);
    e.unwrap();
    assert_eq!((tree(&s.at("to")), tree(&s.at("from"))), (was.clone(), was.clone()));
    assert_eq!(r.made, [s.at("to/папка"), s.at("to/звіт.txt")]);
    assert_eq!(r.undo, Some(Undo::Made(r.made.clone())));
    assert_eq!((progress.done.load(Relaxed), progress.total.load(Relaxed), r.files), (10, 10, 3));
    // once more into the same place, keeping both
    s.say(&[(Choice::Both, false), (Choice::Both, false)]);
    let (r, e) = s.worker().bring(&[s.at("from/папка"), s.at("from/звіт.txt")], &s.at("to"), false);
    e.unwrap();
    assert_eq!(r.made, [s.at("to/папка (2)"), s.at("to/звіт (2).txt")]);
    assert_eq!(s.asked(), ["clash папка/", "clash звіт.txt"]);
    // beside itself, without questions
    let (r, e) = s.worker().bring(&[s.at("from/звіт.txt")], &s.at("from"), false);
    e.unwrap();
    assert_eq!(r.made, [s.at("from/звіт (2).txt")]);
    // not into itself
    let (r, e) = s.worker().bring(&[s.at("from/папка")], &s.at("from/папка/b"), false);
    e.unwrap();
    assert_eq!((r.failed[0].why.kind, r.undo), ("itself", None));
    let (r, _) = s.worker().bring(&[s.at("from/папка")], &s.at("from/папка"), true);
    assert_eq!(r.failed[0].why.kind, "itself");
    s.left();
}

#[test]
fn puts_folders_together() {
    for moving in [false, true] {
        for other in [false, true] {
            let s = Set::new();
            let away = far();
            let to = if other { away.path().to_path_buf() } else { s.at("to") };
            grow(&s.at("from"), &[("папка/a.txt", "нове"), ("папка/b/c.txt", "c"), ("папка/b/d.txt", "нове d"), ("папка/x/y.txt", "y")]);
            grow(&to, &[("папка/a.txt", "старе"), ("папка/b/d.txt", "старе d"), ("папка/z.txt", "z")]);
            let (from_was, to_was) = (tree(&s.at("from")), tree(&to));
            s.say(&[(Choice::Replace, false), (Choice::Skip, false), (Choice::Both, false)]);
            let (r, e) = s.worker().bring(&[s.at("from/папка")], &to, moving);
            e.unwrap();
            let asked = s.asked();
            assert_eq!(asked.len(), 3, "{asked:?}");
            let now = tree(&to);
            // the order of files in a folder is up to the disk
            let (skipped, both) = if asked[1] == "clash a.txt" { ("a.txt", "b/d (2).txt") } else { ("b/d.txt", "a (2).txt") };
            assert_eq!(now[&format!("папка/{skipped}")], to_was[&format!("папка/{skipped}")]);
            assert_eq!(now[&format!("папка/{both}")], from_was[&format!("папка/{}", both.replace(" (2)", ""))]);
            assert_eq!(now["папка/z.txt"], Some(b"z".to_vec()));
            assert_eq!(now["папка/x/y.txt"], Some(b"y".to_vec()));
            assert_eq!(r.skipped, 1);
            let from_now = tree(&s.at("from"));
            if moving {
                // only what was left out is still there
                assert!(from_now.keys().all(|k| format!("папка/{skipped}").starts_with(k)), "{from_now:?}");
                let Some(Undo::Moved(pairs)) = r.undo else { panic!() };
                let (_, e) = s.worker().take_back(&pairs);
                e.unwrap();
                assert_eq!((tree(&s.at("from")), tree(&to)), (from_was, to_was));
            } else {
                assert_eq!(from_now, from_was);
            }
            s.left();
        }
    }
}

#[test]
fn replaces() {
    let s = Set::new();
    grow(&s.at("from"), &[("a.txt", "нове"), ("b.txt", "нове"), ("c.txt", "нове"), ("d", "файл")]);
    grow(&s.at("to"), &[("a.txt", "старе"), ("b.txt", "старе"), ("c.txt", "старе"), ("d/e.txt", "у папці")]);
    let mut locked = fs::metadata(s.at("to/b.txt")).unwrap().permissions();
    locked.set_readonly(true);
    fs::set_permissions(s.at("to/b.txt"), locked).unwrap();
    s.say(&[(Choice::Replace, true)]);
    let all: Vec<_> = ["a.txt", "b.txt", "c.txt"].map(|n| s.at("from").join(n)).into();
    let (r, e) = s.worker().bring(&all, &s.at("to"), false);
    e.unwrap();
    assert_eq!(s.asked(), ["clash a.txt"]);
    assert!(r.undo.is_none(), "what was replaced cannot come back");
    assert!(["a.txt", "b.txt", "c.txt"].iter().all(|n| fs::read_to_string(s.at("to").join(n)).unwrap() == "нове"));
    // a file never takes the place of a folder
    s.say(&[(Choice::Replace, false)]);
    let (r, e) = s.worker().bring(&[s.at("from/d")], &s.at("to"), true);
    e.unwrap();
    assert_eq!(r.made, [s.at("to/d (2)")]);
    assert_eq!(fs::read_to_string(s.at("to/d/e.txt")).unwrap(), "у папці");
    s.asked();
    s.left();
}

#[test]
fn stops_without_halves() {
    for moving in [false, true] {
        let s = Set::new();
        let away = far();
        let big = vec![7u8; 6 << 20];
        for i in 0..4 {
            fs::create_dir_all(s.at("from/папка")).unwrap();
            fs::write(s.at(&format!("from/папка/{i}.bin")), &big).unwrap();
        }
        let was = tree(&s.at("from"));
        let w = s.worker();
        let (progress, cancel) = (w.progress.clone(), w.cancel.clone());
        let over = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let is_over = over.clone();
        let watch = std::thread::spawn(move || {
            while progress.done.load(Relaxed) < 8 << 20 && !is_over.load(Relaxed) {
                std::hint::spin_loop();
            }
            cancel.set();
        });
        let (r, e) = w.bring(&[s.at("from/папка")], away.path(), moving);
        over.store(true, Relaxed);
        watch.join().unwrap();
        let there = tree(away.path());
        if e.is_ok() {
            println!("too fast to be stopped");
            continue;
        }
        assert!(matches!(e, Err(Error::Cancelled)));
        // every file is whole in one place at least, and nowhere half
        assert!(there.values().flatten().all(|b| b.len() == big.len()));
        let here = tree(&s.at("from"));
        for k in was.keys().filter(|k| k.ends_with(".bin")) {
            assert!(here.contains_key(k) || there.contains_key(k), "{k} is lost");
            assert!(moving || here.contains_key(k));
        }
        if let Some(Undo::Moved(pairs)) = r.undo {
            s.say(&[(Choice::Replace, true)]);
            s.worker().take_back(&pairs).1.unwrap();
            assert_eq!(tree(&s.at("from")), was);
        }
        s.left();
    }
}

#[test]
fn erases() {
    let s = Set::new();
    grow(&s.at("from"), SMALL);
    grow(&s.at("other"), &[("цінне.txt", "!")]);
    let link = s.at("from/папка/до іншої");
    #[cfg(unix)]
    std::os::unix::fs::symlink(s.at("other"), &link).unwrap();
    #[cfg(windows)]
    let _ = std::os::windows::fs::symlink_dir(s.at("other"), &link);
    let mut p = fs::metadata(s.at("from/папка/a.txt")).unwrap().permissions();
    p.set_readonly(true);
    fs::set_permissions(s.at("from/папка/a.txt"), p).unwrap();
    let (r, e) = s.worker().erase(&[s.at("from/папка")]);
    e.unwrap();
    assert!(r.failed.is_empty());
    assert_eq!(tree(&s.at("from")).into_keys().collect::<Vec<_>>(), ["звіт.txt"]);
    // the link is gone, and what it led to is not
    assert_eq!(fs::read_to_string(s.at("other/цінне.txt")).unwrap(), "!");
}

/// A folder reached by another way is still the same folder.
#[test]
fn knows_itself_under_another_name() {
    let s = Set::new();
    grow(&s.at(""), &[("справжня/a.txt", "а"), ("справжня/глибше/b.txt", "б")]);
    #[cfg(not(windows))]
    let other = {
        std::os::unix::fs::symlink(s.at("справжня"), s.at("друга")).unwrap();
        s.at("друга")
    };
    // in Wine everything can be reached from Z: as well
    #[cfg(windows)]
    let other = {
        let Ok(root) = std::env::var("HAVAN_DRIVE_C") else { return };
        let path = s.at("справжня");
        PathBuf::from(root).join(path.strip_prefix(r"C:\").unwrap())
    };
    assert_eq!(fs::read_to_string(other.join("a.txt")).unwrap(), "а");
    let before = tree(&s.at("справжня"));

    // into itself, by the other way
    for moving in [false, true] {
        let (report, result) = s.worker().bring(&[s.at("справжня")], &other.join("глибше"), moving);
        assert!(result.is_ok() && report.failed.len() == 1 && report.failed[0].why.kind == "itself", "{report:?} {result:?}");
        assert_eq!(tree(&s.at("справжня")), before);
    }
    // onto itself: a copy beside, without a question about the old one
    let (report, result) = s.worker().bring(&[s.at("справжня/a.txt")], &other, false);
    assert!(result.is_ok() && report.made == [other.join("a (2).txt")], "{report:?} {result:?}");
    fs::remove_file(other.join("a (2).txt")).unwrap();
    // moved onto itself it must not vanish
    if cfg!(windows) {
        for what in ["справжня/a.txt", "справжня/глибше"] {
            let (report, result) = s.worker().bring(&[s.at(what)], &other, true);
            assert!(result.is_ok() && report.failed.is_empty(), "{report:?} {result:?}");
            assert_eq!(tree(&s.at("справжня")), before, "{what}");
        }
    }
    assert!(s.asked().is_empty());
}

#[test]
#[cfg(not(windows))]
fn links_that_lead_nowhere() {
    let s = Set::new();
    grow(&s.at(""), &[("куди/", "")]);
    let link = |name: &str| std::os::unix::fs::symlink("/немає/такого", s.at(name)).unwrap();
    let there = |name: &str| fs::symlink_metadata(s.at(name)).is_ok_and(|m| m.is_symlink());
    link("a");
    let (_, result) = s.worker().rename(&s.at("a"), "b");
    assert!(result.is_ok() && there("b") && !there("a"), "{result:?}");
    let (_, result) = s.worker().bring(&[s.at("b")], &s.at("куди"), true);
    assert!(result.is_ok() && there("куди/b") && !there("b"), "{result:?}");
    let (_, result) = s.worker().erase(&[s.at("куди/b")]);
    assert!(result.is_ok() && !there("куди/b"), "{result:?}");
    assert!(s.asked().is_empty());
}

/// `звіт.` and `nul` are files too, and are not to be taken for others.
#[test]
#[cfg(windows)]
fn strange_names() {
    let s = Set::new();
    let literal = |name: &str| PathBuf::from(format!(r"\\?\{}", s.at(name).display()));
    let there = |name: &str| fs::read_to_string(literal(name)).ok();
    let make = |name: &str, text: &str| fs::write(literal(name), text).unwrap();
    grow(&s.at(""), &[("тека/", ""), ("куди/", "")]);
    fs::create_dir(literal(r"тека\дім.")).unwrap();
    make(r"тека\звіт", "звичайний");
    make(r"тека\звіт.", "з крапкою");
    make(r"тека\nul", "порожнеча");
    make(r"тека\дім.\ключі", "під килимком");

    // looked into and weighed
    let access = Default::default();
    let inside = havan_core::list::list(&s.archives, &s.at(r"тека\дім."), &access).unwrap();
    assert_eq!(inside.path, s.at(r"тека\дім."));
    assert_eq!(inside.items.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), ["ключі"]);
    let all: u64 = ["звичайний", "з крапкою", "порожнеча", "під килимком"].map(|t| t.len() as u64).iter().sum();
    assert_eq!(havan_core::list::measure(&s.archives, &s.at("тека"), &Default::default()), Some((all, 4)));

    // copied under names that everybody understands
    s.say(&[(Choice::Both, false)]);
    let (report, result) = s.worker().bring(&[s.at("тека")], &s.at("куди"), false);
    assert!(result.is_ok() && report.failed.is_empty(), "{report:?} {result:?}");
    assert_eq!(s.asked(), ["clash звіт"]);
    let mut texts = vec![there(r"куди\тека\звіт").unwrap(), there(r"куди\тека\звіт (2)").unwrap()];
    texts.sort();
    assert_eq!(texts, ["з крапкою", "звичайний"]);
    assert_eq!(there(r"куди\тека\_nul").as_deref(), Some("порожнеча"));
    assert_eq!(there(r"куди\тека\дім\ключі").as_deref(), Some("під килимком"));

    // deleted without taking the neighbour along
    let (report, result) = s.worker().erase(&[s.at(r"тека\звіт."), s.at(r"тека\nul")]);
    assert!(result.is_ok() && report.failed.is_empty(), "{report:?} {result:?}");
    assert_eq!((there(r"тека\звіт.").is_some(), there(r"тека\nul").is_some()), (false, false));
    assert_eq!(there(r"тека\звіт").as_deref(), Some("звичайний"));
    // and with the whole folder
    let (report, result) = s.worker().erase(&[s.at("тека")]);
    assert!(result.is_ok() && report.failed.is_empty() && !s.at("тека").exists(), "{report:?} {result:?}");
}

#[test]
fn archives_are_places() {
    let s = Set::new();
    grow(&s.at("from"), SMALL);
    let was = tree(&s.at("from"));
    let all = [s.at("from/папка"), s.at("from/звіт.txt")];
    for kind in ["zip", "7z", "tar", "rar"] {
        let options = Options { kind: serde_json::from_str(&format!("{kind:?}")).unwrap(), ..Default::default() };
        let (r, e) = s.worker().pack(&all, &s.dir.path().to_path_buf(), "архів", &options);
        e.unwrap();
        let zip = s.at(&format!("архів.{kind}"));
        assert_eq!((r.made.clone(), r.undo), (vec![zip.clone()], Some(Undo::Made(r.made))));
        // out of it, as if out of a folder
        let out = s.at(&format!("out-{kind}"));
        fs::create_dir(&out).unwrap();
        let (r, e) = s.worker().bring(&[zip.join("папка/b"), zip.join("звіт.txt")], &out, false);
        e.unwrap();
        assert_eq!(r.made, [out.join("b"), out.join("звіт.txt")]);
        assert_eq!(tree(&out).into_keys().collect::<Vec<_>>(), ["b", "b/c.txt", "звіт.txt"]);
        // the second time there is a question
        s.say(&[(Choice::Replace, false), (Choice::Both, true)]);
        let (_, e) = s.worker().bring(&[zip.join("папка/b"), zip.join("звіт.txt")], &out, false);
        e.unwrap();
        let mut asked = s.asked();
        asked.sort();
        assert_eq!(asked, ["clash b/", "clash c.txt"]);
        assert_eq!(tree(&out).into_keys().collect::<Vec<_>>(), ["b", "b/c (2).txt", "b/c.txt", "звіт (2).txt", "звіт.txt"]);
        // into it, and away from here
        grow(&s.at("more"), &[("нове/x.txt", "x")]);
        let (r, e) = s.worker().bring(&[s.at("more/нове")], &zip.join("папка"), true);
        e.unwrap();
        assert!(r.failed.is_empty() && !s.at("more/нове").exists());
        // from one archive to another
        let (_, e) = s.worker().pack(&[s.at("from/звіт.txt")], &out, "інший", &Default::default());
        e.unwrap();
        let (_, e) = s.worker().bring(&[zip.join("папка/нове")], &out.join("інший.zip"), true);
        e.unwrap();
        let (r, e) = s.worker().unpack(&[out.join("інший.zip"), zip.clone()], Some(&s.at(&format!("all-{kind}"))));
        e.unwrap();
        assert_eq!(r.made, [s.at(&format!("all-{kind}/інший")), s.at(&format!("all-{kind}/архів"))]);
        assert_eq!(tree(&r.made[1]), was);
        assert_eq!(tree(&r.made[0]).into_keys().collect::<Vec<_>>(), ["звіт.txt", "нове", "нове/x.txt"]);
        // a folder of it by itself
        let (r, e) = s.worker().unpack(&[zip.join("папка")], None);
        e.unwrap();
        assert_eq!(r.made, [s.at("папка")]);
        assert!(s.at("папка/b/c.txt").exists());
        fs::remove_dir_all(s.at("папка")).unwrap();
        // out of the archive, and gone from it
        let (_, e) = s.worker().erase(&[zip.join("папка")]);
        e.unwrap();
        let (r, e) = s.worker().unpack(&[zip.clone()], None);
        e.unwrap();
        assert_eq!(r.made.len(), 1);
        assert_eq!(fs::read_to_string(&r.made[0]).unwrap(), "звіт", "a single file needs no folder");
        fs::remove_file(&r.made[0]).unwrap();
    }
    s.left();
}
use havan_core::pack::{Kind, Options};

#[test]
fn volumes_belong_together() {
    let s = Set::new();
    let mut x = 7u32;
    let noise: Vec<u8> = std::iter::repeat_with(|| { x = x.wrapping_mul(1664525).wrapping_add(1013904223); (x >> 24) as u8 }).take(500_000).collect();
    fs::write(s.at("шум.bin"), &noise).unwrap();
    for (kind, name) in [(Kind::Rar, "а.part"), (Kind::Seven, "а.7z.0"), (Kind::Zip, "а.zip.0")] {
        let options = Options { kind, part: Some(100_000), ..Default::default() };
        let (r, e) = s.worker().pack(&[s.at("шум.bin")], s.dir.path(), "а", &options);
        e.unwrap();
        assert!(r.made.len() == 6 && r.made.iter().all(|f| f.exists() && name_of(f).starts_with(name)), "{:?}", r.made);
        // all of them go when it is taken back, and none is overwritten by the next
        assert_eq!(r.undo, Some(Undo::Made(r.made.clone())));
        let (again, e) = s.worker().pack(&[s.at("шум.bin")], s.dir.path(), "а", &options);
        e.unwrap();
        assert!(again.made.iter().all(|f| !r.made.contains(f)), "{:?}", again.made);
        let (out, e) = s.worker().unpack(&[again.made[0].clone()], Some(&s.at(&format!("{kind:?}"))));
        e.unwrap();
        assert!(fs::read(&out.made[0]).unwrap() == noise);
    }
    s.left();
}
fn name_of(f: &Path) -> String {
    f.file_name().unwrap().to_string_lossy().into_owned()
}

#[test]
fn many_hands_on_one_archive() {
    for kind in ["Zip", "Seven", "Tar", "Rar"] {
        let s = Set::new();
        let names: Vec<String> = (0..12).map(|i| format!("файл {i}.txt")).collect();
        grow(&s.at("from"), &names.iter().map(|n| (n.as_str(), "вміст")).collect::<Vec<_>>());
        let options = Options { kind: serde_json::from_str(&format!("{:?}", if kind == "Seven" { "7z".into() } else { kind.to_lowercase() })).unwrap(), ..Default::default() };
        let (r, e) = s.worker().pack(&names.iter().map(|n| s.at("from").join(n)).collect::<Vec<_>>(), s.dir.path(), "a", &options);
        e.unwrap();
        let file = r.made[0].clone();
        // everybody looks at the same list and wants something else
        s.archives.find(&file, true, &Default::default()).unwrap();
        grow(&s.at("more"), &[("нове 1.txt", "1"), ("нове 2.txt", "2")]);
        std::thread::scope(|scope| {
            for i in 0..5 {
                let (w, path) = (s.worker(), file.join(&names[i]));
                scope.spawn(move || w.erase(&[path]).1.unwrap());
            }
            for i in 1..3 {
                let (w, path, to) = (s.worker(), s.at(&format!("more/нове {i}.txt")), file.clone());
                scope.spawn(move || w.bring(&[path], &to, false).1.unwrap());
            }
            let (w, path) = (s.worker(), file.join(&names[5]));
            scope.spawn(move || w.rename(&path, "інша назва.txt").1.unwrap());
        });
        let out = s.worker().unpack(&[file.clone()], Some(&s.at("out"))).0.made.remove(0);
        let mut expected: Vec<String> = names[6..].to_vec();
        expected.extend(["інша назва.txt", "нове 1.txt", "нове 2.txt"].map(Into::into));
        expected.sort();
        assert_eq!(tree(&out).into_keys().collect::<Vec<_>>(), expected, "{kind}");
        s.left();
    }
}

fn zip_of(files: &[(&str, &[u8])], spoil: bool) -> Vec<u8> {
    let (mut out, mut table) = (Vec::new(), Vec::new());
    for (name, data) in files {
        let crc = data.iter().fold(!0u32, |c, b| (0..8).fold(c ^ *b as u32, |c, _| if c & 1 == 1 { c >> 1 ^ 0xedb8_8320 } else { c >> 1 }));
        let crc = if spoil { crc ^ 1 } else { !crc };
        let mut h = Vec::new();
        h.extend([20, 0, 0, 8, 0, 0, 0, 0x3a, 0xa6, 0x52]);
        h.extend(crc.to_le_bytes());
        h.extend((data.len() as u32).to_le_bytes());
        h.extend((data.len() as u32).to_le_bytes());
        h.extend((name.len() as u16).to_le_bytes());
        h.extend([0, 0]);
        table.extend(b"PK\x01\x02\x14\x00");
        table.extend(&h);
        table.extend([0; 6]);
        table.extend([0, 0, 0, 0]);
        table.extend((out.len() as u32).to_le_bytes());
        table.extend(name.as_bytes());
        out.extend(b"PK\x03\x04");
        out.extend(&h);
        out.extend(name.as_bytes());
        out.extend(*data);
    }
    let at = out.len() as u32;
    out.extend(&table);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((table.len() as u32).to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0, 0]);
    out
}

#[test]
fn nothing_gets_out_of_the_folder() {
    let s = Set::new();
    fs::create_dir(s.at("in")).unwrap();
    let bad: &[(&str, &[u8])] = &[
        ("../../злий.txt", b"1"),
        ("..\\..\\злий2.txt", b"2"),
        ("/etc/злий3.txt", b"3"),
        ("C:\\Windows\\злий4.txt", b"4"),
        ("a/../../../злий5.txt", b"5"),
        ("nul", b"6"),
        ("папка/con.txt", b"7"),
        ("a?.txt", b"8"),
        ("a*.txt", b"9"),
        ("A_.TXT", b"10"),
        ("file.txt:stream", b"11"),
        ("кінець. ", b"12"),
    ];
    fs::write(s.at("in/bad.zip"), zip_of(bad, false)).unwrap();
    let (r, e) = s.worker().unpack(&[s.at("in/bad.zip")], None);
    e.unwrap();
    assert!(r.failed.is_empty() && r.hurt.is_empty(), "{:?}", r.failed);
    let here = tree(s.dir.path());
    let files: Vec<_> = here.iter().filter(|(_, v)| v.is_some()).map(|(k, _)| k.as_str()).collect();
    assert_eq!(files.len(), 1 + bad.len(), "{files:#?}");
    assert!(files.iter().all(|f| f.starts_with("in/bad")), "{files:#?}");
    let mut found: Vec<_> = here.iter().filter(|(k, _)| k.starts_with("in/bad/")).filter_map(|(_, v)| v.as_ref()?.first().copied()).collect();
    found.sort();
    assert_eq!(found, b"111123456789", "everything is there");
    // a link that leads out, and a file behind it
    let mut tar = havan_core::retro::Tar::default();
    tar.add("ok.txt", None, Some(b"ok")).unwrap();
    let mut data = Vec::new();
    std::io::Read::read_to_end(&mut tar.finish().unwrap().reader(), &mut data).unwrap();
    let mut link = data[..512].to_vec();
    link[..6].copy_from_slice(b"out\0\0\0");
    link[124..136].copy_from_slice(b"00000000000\0");
    link[156] = b'2';
    let outside = s.at("outside").to_string_lossy().into_owned();
    fs::create_dir(s.at("outside")).unwrap();
    link[157..157 + outside.len()].copy_from_slice(outside.as_bytes());
    let mut inner = data[..1024].to_vec();
    inner[..12].copy_from_slice(b"out/evil.txt");
    for h in [&mut link[..], &mut inner[..512]] {
        h[148..156].copy_from_slice(b"        ");
        let sum: u32 = h[..512].iter().map(|b| *b as u32).sum();
        h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    }
    fs::write(s.at("in/link.tar"), [link, inner, data].concat()).unwrap();
    let (_, e) = s.worker().unpack(&[s.at("in/link.tar")], None);
    e.unwrap();
    assert!(tree(&s.at("outside")).is_empty());
}

#[test]
fn damaged_ones_do_not_pass_for_whole() {
    let s = Set::new();
    fs::write(s.at("x.zip"), zip_of(&[("фото.jpg", b"half of a picture"), ("b.txt", b"b")], true)).unwrap();
    let (r, e) = s.worker().unpack(&[s.at("x.zip")], None);
    e.unwrap();
    assert_eq!(r.hurt.len(), 2);
    assert_eq!(tree(&s.at("x")).into_keys().collect::<Vec<_>>(), ["b (damaged).txt", "фото (damaged).jpg"]);
    let (r, e) = s.worker().test(&[s.at("x.zip")]);
    e.unwrap();
    assert_eq!(r.hurt.len(), 2);
    // not an archive at all
    fs::write(s.at("y.zip"), "просто текст").unwrap();
    let (r, e) = s.worker().unpack(&[s.at("y.zip")], None);
    e.unwrap();
    assert_eq!(r.failed[0].why.kind, "notarchive");
    assert!(!s.at("y").exists());
}

#[test]
fn asks_for_passwords() {
    let s = Set::new();
    grow(&s.at("from"), SMALL);
    let was = tree(&s.at("from"));
    let options = Options { password: Some("wave7".into()), ..Default::default() };
    s.worker().pack(&[s.at("from/папка"), s.at("from/звіт.txt")], s.dir.path(), "таємне", &options).1.unwrap();
    s.person.passwords.lock().unwrap().extend(["ні", "wave7"]);
    let (r, e) = s.worker().unpack(&[s.at("таємне.zip")], None);
    e.unwrap();
    assert_eq!((tree(&r.made[0]), r.failed.len(), r.hurt.len()), (was, 0, 0));
    assert_eq!(s.asked(), ["password таємне.zip false", "password таємне.zip true"]);
    // it is remembered
    let (r, e) = s.worker().bring(&[s.at("таємне.zip/звіт.txt")], &s.at("from/папка"), false);
    e.unwrap();
    assert_eq!((fs::read_to_string(&r.made[0]).unwrap(), s.asked()), ("звіт".into(), vec![]));
}

#[test]
fn a_thousand_mixtures() {
    // whatever is answered, no file that was not to be replaced is lost
    let mut x = 88172645463325252u64;
    let mut random = move |n: u64| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x % n
    };
    for round in 0..150 {
        let s = Set::new();
        let names = ["a", "b", "c", "d"];
        let mut fill = |root: &str, tag: &str| {
            fs::create_dir_all(s.at(root)).unwrap();
            for i in 0..random(12) {
                let depth = 1 + random(3);
                let path: Vec<_> = (0..depth).map(|_| names[random(4) as usize]).collect();
                let path = s.at(root).join(path.join("/"));
                if path.parent().unwrap().is_file() || fs::create_dir_all(path.parent().unwrap()).is_err() {
                    continue;
                }
                if random(4) == 0 { let _ = fs::create_dir(&path); } else if !path.exists() { fs::write(&path, format!("{tag}{i}")).unwrap() }
            }
        };
        fill("from", "from");
        fill("to", "to");
        let moving = random(2) == 0;
        let all: Vec<_> = fs::read_dir(s.at("from")).unwrap().flatten().map(|e| e.path()).collect();
        let answers: Vec<_> = (0..40).map(|_| ([Choice::Replace, Choice::Both, Choice::Skip][random(3) as usize], false)).collect();
        s.say(&answers);
        let texts = |t: &Tree| { let mut v: Vec<_> = t.values().flatten().cloned().collect(); v.sort(); v };
        let (from_was, to_was) = (tree(&s.at("from")), tree(&s.at("to")));
        let w = s.worker();
        let progress = w.progress.clone();
        let (r, e) = w.bring(&all, &s.at("to"), moving);
        e.unwrap();
        s.person.clashes.lock().unwrap().clear();
        assert!(r.failed.is_empty(), "{:?}", r.failed);
        let (from_now, to_now) = (tree(&s.at("from")), tree(&s.at("to")));
        let everything: Vec<_> = texts(&from_now).into_iter().chain(texts(&to_now)).collect();
        assert!(texts(&from_was).iter().all(|t| everything.contains(t)), "round {round}: something of the source is lost");
        if !moving {
            assert_eq!(from_now, from_was);
            assert_eq!(progress.done.load(Relaxed), progress.total.load(Relaxed), "round {round}");
        }
        match r.undo {
            Some(Undo::Moved(pairs)) => {
                assert!(texts(&to_was).iter().all(|t| everything.contains(t)));
                let (_, e) = s.worker().take_back(&pairs);
                e.unwrap();
                assert_eq!(tree(&s.at("to")), to_was, "round {round}");
                assert_eq!(texts(&tree(&s.at("from"))), texts(&from_was), "round {round}");
            }
            Some(Undo::Made(made)) => {
                assert!(texts(&to_was).iter().all(|t| everything.contains(t)));
                s.worker().erase(&made).1.unwrap();
                assert_eq!(tree(&s.at("to")), to_was, "round {round}");
            }
            _ => {}
        }
        s.left();
    }
}

#[test]
fn names_and_folders() {
    let s = Set::new();
    grow(&s.at("from"), SMALL);
    s.worker().pack(&[s.at("from/папка"), s.at("from/звіт.txt")], s.dir.path(), "архів", &Default::default()).1.unwrap();
    let list = |p: PathBuf| {
        let l = havan_core::list::list(&s.archives, &p, &Default::default()).unwrap();
        let mut n: Vec<_> = l.items.into_iter().map(|i| format!("{}{}", i.name, if i.dir { "/" } else { "" })).collect();
        n.sort();
        n
    };
    for (base, taken) in [(s.at("from"), true), (s.at("архів.zip"), false)] {
        let (r, new) = s.worker().rename(&base.join("звіт.txt"), "Звіт.txt");
        assert_eq!((new.unwrap(), r.undo.is_some()), (base.join("Звіт.txt"), taken));
        if cfg!(windows) && taken {
            continue; // Wine does not see a difference between these names
        }
        assert_eq!(list(base.clone()), ["Звіт.txt", "папка/"]);
        let (_, e) = s.worker().rename(&base.join("Звіт.txt"), "папка");
        assert!(matches!(e, Err(Error::Disk(e)) if e.kind() == std::io::ErrorKind::AlreadyExists));
        let (_, e) = s.worker().folder(&base, "нова");
        assert_eq!(e.unwrap(), base.join("нова"));
        let (_, e) = s.worker().folder(&base, "нова");
        assert_eq!(e.unwrap(), base.join("нова (2)"));
        assert_eq!(list(base.clone()), ["Звіт.txt", "нова (2)/", "нова/", "папка/"]);
        let mut found = Vec::new();
        let query = havan_core::list::Query::new("*.txt").unwrap();
        havan_core::list::search(&s.archives, &base, &query, false, &Default::default(), |items| {
            found.extend(items.into_iter().map(|i| Path::new(&i.folder.unwrap()).join(i.name)));
            true
        })
        .unwrap();
        found.sort();
        assert_eq!(found, [base.join("Звіт.txt"), base.join("папка/a.txt"), base.join("папка/b/c.txt")]);
        assert_eq!(havan_core::list::measure(&s.archives, &base.join("папка"), &Default::default()), Some((2, 2)));
    }
    s.left();
}

/// All the archives that samples.sh made hold the same files.
#[test]
fn every_kind_comes_out_the_same() {
    let Some(from) = std::env::var_os("HAVAN_SAMPLES").map(PathBuf::from) else { return };
    let was = tree(&from.join("in"));
    let mut count = 0;
    for file in fs::read_dir(&from).unwrap().flatten().map(|e| e.path()).filter(|p| p.is_file()) {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        // others hold something else, are not archives, or lost a name on the way
        if ["errors.txt", "a.msi", "fat.img", "ntfs.img", "hfs.img", "a.ar", "a.cab", "z.cab", "cp866.zip", "cp1251.zip", "a.arj"].contains(&name.as_str()) || name.contains("nested") {
            continue;
        }
        let s = Set::new();
        s.person.passwords.lock().unwrap().extend(["ні", "хвиля7", "wave7", "wave7"]);
        fs::create_dir(s.at("out")).unwrap();
        let (r, e) = s.worker().unpack(&[file.clone()], Some(&s.at("out")));
        assert!(e.is_ok() && r.failed.is_empty() && r.hurt.is_empty() && r.made.len() == 1, "{name}: {e:?} {r:?}");
        let mut now = tree(&r.made[0]);
        // packages and disks have more around it
        now.retain(|k, _| !matches!(k.as_str(), "lost+found" | "[TOC].xml" | "usr" | "usr/share"));
        let now: Tree = now.into_iter().map(|(k, v)| (k.trim_start_matches("usr/share/").trim_start_matches("share/").to_string(), v)).filter(|(k, _)| k != "share").collect();
        assert_eq!(now.keys().collect::<Vec<_>>(), was.keys().collect::<Vec<_>>(), "{name}");
        assert!(now == was, "{name}");
        // and with the dates they had, where the kind keeps them
        let time = fs::metadata(r.made[0].join("Звіт.txt")).or_else(|_| fs::metadata(r.made[0].join("share/Звіт.txt"))).unwrap().modified().unwrap();
        let old = time.elapsed().unwrap().as_secs() > 86_400 * 365;
        println!("{name} → {} {}", r.made[0].file_name().unwrap().to_string_lossy(), if old { "" } else { "(new dates)" });
        count += 1;
    }
    println!("{count} archives");
}
