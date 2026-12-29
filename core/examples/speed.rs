//! How fast it packs, unpacks, lists and looks for things: speed <folder> <where> [rar|7z|zip…]
use havan_core::archive::{Access, Archives};
use havan_core::list;
use havan_core::pack::{Kind, Level, Options};
use havan_core::work::*;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

struct Nobody;
impl Host for Nobody {
    fn password(&self, _: &str, _: bool) -> Option<String> {
        None
    }
    fn clash(&self, _: &Clash) -> Answer {
        unreachable!()
    }
    fn trouble(&self, _: &Trouble) -> Reply {
        unreachable!()
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (from, to) = (Path::new(&args[0]), Path::new(&args[1]));
    let worker = || Worker::new(Arc::new(Nobody), Arc::new(Archives::default()));
    let size = |p: &Path| havan_core::work::weigh(p, &Default::default()).unwrap().0 as f64 / 1e6;
    let all = size(from);
    for kind in &args[2..] {
        let kind = match kind.as_str() {
            "rar" => Kind::Rar,
            "7z" => Kind::Seven,
            _ => Kind::Zip,
        };
        for level in [Level::Fast, Level::Normal, Level::Best] {
            let _ = std::fs::remove_dir_all(to);
            std::fs::create_dir_all(to).unwrap();
            let start = Instant::now();
            let name = format!("x.{}", kind.extension());
            let (_, result) = worker().pack(&[from.to_path_buf()], to, "x", &Options { kind, level, ..Default::default() });
            result.unwrap();
            let packing = start.elapsed().as_secs_f64();
            let small = size(&to.join(&name));
            let start = Instant::now();
            let (report, result) = worker().unpack(&[to.join(&name)], None);
            result.unwrap();
            if !(report.failed.is_empty() && report.hurt.is_empty()) {
                println!("NOT WHOLE: failed {:?} hurt {:?}", report.failed.iter().take(5).collect::<Vec<_>>(), report.hurt.iter().take(5).collect::<Vec<_>>());
            }
            let unpacking = start.elapsed().as_secs_f64();
            println!("{:4} {level:6?} {all:.0} MB -> {small:.1} MB, packs {:.1} MB/s, unpacks {:.0} MB/s", kind.extension(), all / packing, all / unpacking);
        }
    }
    let archives = Archives::default();
    let access = Access::default();
    let start = Instant::now();
    let listing = list::list(&archives, &from.join("code"), &access).unwrap();
    println!("list of {} files: {} ms", listing.items.len(), start.elapsed().as_millis());
}
