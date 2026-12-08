//! Prints what the library says about two files, for bin/parity to compare with
//! difft: `answer NAME OLD NEW`, where NAME is the path to guess the language from.

#[path = "../tests/answer/mod.rs"]
mod answer;

use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [name, old, new] = &args[..] else {
        panic!("give a name, the old file and the new file");
    };
    let read = |path: &str| std::fs::read_to_string(path).unwrap();
    print!(
        "{}",
        answer::answer(Path::new(name), &read(old), &read(new))
    );
}
