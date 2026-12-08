//! Lays out Rust files with the built-in formatter and checks them, for
//! `bin/format-compare rust`. It lives here because it needs both `sanu-format`
//! and Šanû's own Rust check.
//!
//! Usage: `format_rust_batch OUTDIR WIDTH...`, with lines of `NAME<TAB>PATH` on
//! standard input. For each file and width it writes `OUTDIR/WIDTH/NAME.out` and
//! prints one line:
//! `NAME<TAB>WIDTH<TAB>STATUS<TAB>TWICE<TAB>MEANING<TAB>INFO<TAB>OVERLONG`.
//!
//! STATUS is `ok`, `refused` or `panic`. TWICE is `same` or `changed` (laying the
//! output out again), MEANING is `ok` or `fail` (`rust_keeps_meaning`), or
//! `unreadable` when the check refuses the source given unchanged too (its
//! parser cannot read it, so Šanû shows the file as written), both `-` with
//! no output. INFO is the refusal or the check's reason. OVERLONG lists
//! `LINE:WIDTH:CAUSE` for each line over the width, separated by commas.

use std::fs;
use std::io::{self, BufRead};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use sanu::language::rust_keeps_meaning;
use sanu_format::rust::width::overlong;

fn one_line(text: &str) -> String {
    text.replace(['\t', '\n', '\r'], " ")
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        eprintln!("usage: format_rust_batch OUTDIR WIDTH... < NAME<TAB>PATH lines");
        std::process::exit(2);
    }
    let out_dir = Path::new(&args[0]);
    let widths: Vec<u16> = args[1..].iter().map(|w| w.parse().expect("a width")).collect();
    std::panic::set_hook(Box::new(|_| {}));

    for line in io::stdin().lock().lines() {
        let line = line.expect("a line");
        let Some((name, path)) = line.split_once('\t') else {
            continue;
        };
        let source = fs::read_to_string(path);
        for &width in &widths {
            let Ok(source) = &source else {
                println!("{name}\t{width}\trefused\t-\t-\tnot UTF-8\t");
                continue;
            };
            match catch_unwind(AssertUnwindSafe(|| sanu_format::rust(source, width))) {
                Err(_) => println!("{name}\t{width}\tpanic\t-\t-\ta panic while formatting\t"),
                Ok(Err(refusal)) => {
                    println!("{name}\t{width}\trefused\t-\t-\t{}\t", one_line(&refusal.to_string()))
                }
                Ok(Ok(output)) => {
                    let target = out_dir.join(width.to_string()).join(format!("{name}.out"));
                    fs::create_dir_all(target.parent().unwrap()).expect("make the folder");
                    fs::write(&target, &output).expect("write the output");
                    let twice = match catch_unwind(AssertUnwindSafe(|| sanu_format::rust(&output, width))) {
                        Ok(Ok(again)) if again == output => "same",
                        _ => "changed",
                    };
                    let checked = catch_unwind(AssertUnwindSafe(|| rust_keeps_meaning(source, &output)));
                    let (meaning, info) = match checked {
                        Ok(Ok(())) => ("ok", String::new()),
                        Ok(Err(why)) => {
                            let lines = match (why.from_line, why.to_line) {
                                (Some(a), Some(b)) => format!(" (lines {a} and {b})"),
                                (Some(a), None) | (None, Some(a)) => format!(" (line {a})"),
                                (None, None) => String::new(),
                            };
                            let unreadable = rust_keeps_meaning(source, source).is_err();
                            let meaning = if unreadable { "unreadable" } else { "fail" };
                            (meaning, one_line(&format!("{:?}: {}{lines}", why.problem, why.detail)))
                        }
                        Err(_) => ("fail", "the check panicked".to_string()),
                    };
                    let over = match catch_unwind(AssertUnwindSafe(|| overlong(&output, width))) {
                        Ok(Ok(rows)) => rows
                            .iter()
                            .map(|r| format!("{}:{}:{}", r.line, r.width, r.cause.as_str()))
                            .collect::<Vec<_>>()
                            .join(","),
                        _ => "unread".to_string(),
                    };
                    println!("{name}\t{width}\tok\t{twice}\t{meaning}\t{info}\t{over}");
                }
            }
        }
    }
}
