#[test]
fn the_engine_answers() {
    let l = havan_core::seven::library().unwrap();
    println!("{} formats", l.formats.len());
    for f in &l.formats {
        print!("{}{}{} ", f.name, if f.writes { "+" } else { "" }, if f.wraps { "~" } else { "" });
    }
    println!();
    assert!(l.formats.len() > 50);
}
