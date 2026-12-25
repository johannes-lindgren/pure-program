//! `pure-program check`. The config comes as JSON on the standard input, because it is a program that only Node.js can run.

use std::io::{Read, Write};
use std::process::exit;

fn run() -> i32 {
    let mut input = String::new();
    if std::io::stdin().read_to_string(&mut input).is_err() {
        return 2;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut out = std::io::stdout().lock();
    // Without a reader, as in `| head`, there is nobody to tell.
    let code = pure_checker::run(&args, &input, &mut |line| {
        let _ = writeln!(out, "{line}");
    });
    let _ = out.flush();
    code
}

fn main() {
    std::thread::scope(|scope| {
        let thread = pure_typescript::spawn_deep(scope, run);
        let code = thread.ok().and_then(|thread| thread.join().ok());
        // The memory goes back with the process, which is faster than piece by piece.
        exit(code.unwrap_or(2));
    });
}
