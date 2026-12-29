//! Opens archives and says what is in them: look [-l] [-p password] files…
use havan_core::archive::{Access, Archive};
use havan_core::tree::ROOT;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let list = args.first().is_some_and(|a| a == "-l");
    if list {
        args.remove(0);
    }
    let mut passwords = Vec::new();
    while args.first().is_some_and(|a| a == "-p") {
        passwords.push(args[1].clone());
        args.drain(..2);
    }
    for file in args {
        let asked = Arc::new(AtomicU32::new(0));
        let (count, all) = (asked.clone(), passwords.clone());
        let access = Access { ask: Arc::new(move |_| all.get(count.fetch_add(1, Ordering::Relaxed) as usize).cloned()), ..Default::default() };
        let name = file.rsplit('/').next().unwrap();
        let start = std::time::Instant::now();
        match Archive::open(file.as_ref(), &access) {
            Err(e) => println!("{name}: NOT OPENED {e:?}"),
            Ok(a) => {
                let all = a.tree.under(ROOT);
                let dirs = all.iter().filter(|n| a.tree.get(**n).dir).count() - 1;
                let size = a.tree.get(ROOT).size.unwrap_or(0);
                let bad = a.test(&access);
                let bad = match &bad {
                    Ok(b) if b.is_empty() => "good".to_string(),
                    Ok(b) => format!("BAD {:?}", b.iter().take(3).map(|(n, o)| format!("{} {o:?}", a.tree.path(*n))).collect::<Vec<_>>()),
                    Err(e) => format!("FAILED {e:?}"),
                };
                let (hurt, asked) = (if a.hurt { " hurt" } else { "" }, asked.load(Ordering::Relaxed));
                let asked = if asked > 0 { format!(" asked {asked}×") } else { String::new() };
                println!("{name}: {} {} files {dirs} folders {size} bytes, {bad}{hurt}{asked} {} ms", a.format, all.len() - 1 - dirs, start.elapsed().as_millis());
                if list {
                    for n in all.iter().skip(1) {
                        let node = a.tree.get(*n);
                        println!("    {}{} {:?} {:?} {}{}", a.tree.path(*n), if node.dir { "/" } else { "" }, node.size, node.time, if node.locked { "locked " } else { "" }, node.link.as_ref().map(|l| format!("{l:?}")).unwrap_or_default());
                    }
                }
            }
        }
    }
}
