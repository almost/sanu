//! Lays out many files in one process, for `bin/format-compare`.
//!
//! Usage: `format-batch LANGUAGE OUTDIR WIDTH...`, with lines of `NAME<TAB>PATH`
//! on standard input. For each file and width it writes `OUTDIR/WIDTH/NAME.out`
//! and prints one line:
//! `NAME<TAB>WIDTH<TAB>STATUS<TAB>TWICE<TAB>MEANING<TAB>INFO`.
//!
//! STATUS is `ok`, `refused` or `panic`. TWICE is `same` or `changed` (whether
//! laying out the output again changes it), MEANING is `ok` or `fail` (the
//! crate's own meaning check), both `-` when there is no output.

use std::fs;
use std::io::{self, BufRead};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use sanu_format::{Language, check, format};

fn one_line(text: &str) -> String {
    text.replace(['\t', '\n', '\r'], " ")
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "audit") {
        let width: u16 = args.get(1).expect("width").parse().expect("a width");
        for line in io::stdin().lock().lines() {
            let line = line.expect("a line");
            if let Some((name, path)) = line.split_once('\t') {
                let source = fs::read_to_string(path).expect("UTF-8 input");
                for overrun in sanu_format::csharp::width::audit(&source, width).expect("audit C# width") {
                    let (line, start, end, reason) = (overrun.line, overrun.bytes.start, overrun.bytes.end, overrun.reason);
                    println!("{name}\t{line}\t{start}\t{end}\t{reason}");
                }
            }
        }
        return;
    }
    if args.len() < 3 {
        eprintln!("usage: format-batch LANGUAGE OUTDIR WIDTH... < NAME<TAB>PATH lines");
        std::process::exit(2);
    }
    let language = match args[0].as_str() {
        "csharp" => Language::CSharp,
        other => {
            eprintln!("format-batch: no language {other}");
            std::process::exit(2);
        }
    };
    let out_dir = Path::new(&args[1]);
    let widths: Vec<u16> = args[2..].iter().map(|w| w.parse().expect("a width")).collect();
    // A panic is reported as a status, so keep the default message quiet.
    std::panic::set_hook(Box::new(|_| {}));

    for line in io::stdin().lock().lines() {
        let line = line.expect("a line");
        let Some((name, path)) = line.split_once('\t') else {
            continue;
        };
        let source = fs::read_to_string(path);
        for &width in &widths {
            let Ok(source) = &source else {
                println!("{name}\t{width}\trefused\t-\t-\tnot UTF-8");
                continue;
            };
            let result = catch_unwind(AssertUnwindSafe(|| format(language, source, width)));
            match result {
                Err(_) => println!("{name}\t{width}\tpanic\t-\t-\ta panic while formatting"),
                Ok(Err(refusal)) => {
                    println!("{name}\t{width}\trefused\t-\t-\t{}", one_line(&refusal.to_string()))
                }
                Ok(Ok(output)) => {
                    let dir = out_dir.join(width.to_string());
                    let target = dir.join(format!("{name}.out"));
                    fs::create_dir_all(target.parent().unwrap()).expect("make the folder");
                    fs::write(&target, &output).expect("write the output");
                    let twice = match catch_unwind(AssertUnwindSafe(|| format(language, &output, width))) {
                        Ok(Ok(again)) if again == output => "same",
                        _ => "changed",
                    };
                    let meaning = catch_unwind(AssertUnwindSafe(|| check::same_meaning(language, source, &output)));
                    let (meaning, info) = match meaning {
                        Ok(Ok(())) => ("ok", String::new()),
                        Ok(Err(why)) => ("fail", one_line(&why)),
                        Err(_) => ("fail", "the check panicked".to_string()),
                    };
                    println!("{name}\t{width}\tok\t{twice}\t{meaning}\t{info}");
                }
            }
        }
    }
}
