//! `pure-program check`. The config comes as JSON on the standard input, because it is a program that only Node.js can run.

use std::io::{Read, Write};
use std::process::exit;

/// The analysis follows calls, and code can have long chains of them. Only what is used takes memory.
const STACK: usize = 1 << 29;

fn main() {
    let work = || {
        let mut input = String::new();
        let args: Vec<String> = std::env::args().skip(1).collect();
        std::io::stdin().read_to_string(&mut input).map_or(2, |_| {
            let mut out = std::io::stdout().lock();
            // Without a reader, as in `| head`, there is nobody to tell.
            let code = pure_checker::run(&args, &input, &mut |line| {
                let _ = writeln!(out, "{line}");
            });
            let _ = out.flush();
            code
        })
    };
    let thread = std::thread::Builder::new().stack_size(STACK).spawn(work);
    // The memory goes back with the process, which is faster than piece by piece.
    exit(
        thread
            .ok()
            .and_then(|thread| thread.join().ok())
            .unwrap_or(2),
    );
}
