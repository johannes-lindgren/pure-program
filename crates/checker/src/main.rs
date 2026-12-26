//! `pure-program check` and `pure-program generate`. The config comes as JSON on the standard input, because it is a program that only Node.js can run.

#[cfg(any(target_os = "wasi", test))]
mod allocator;

use std::io::{Read, Write};
use std::process::exit;

use pure_checker::Terminal;

#[cfg(target_os = "wasi")]
#[global_allocator]
static ALLOCATOR: allocator::PerThread = allocator::PerThread;

fn run() -> i32 {
    let mut input = String::new();
    if std::io::stdin().read_to_string(&mut input).is_err() {
        return 2;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut out = std::io::stdout().lock();
    if args == ["--transpile"] {
        // Node.js asks this to read the config.
        let answer = pure_checker::transpile(&input);
        return match answer {
            Ok(answer) => i32::from(writeln!(out, "{answer}").is_err()),
            Err(error) => {
                eprintln!("{error}");
                2
            }
        };
    }
    // Without a reader, as in `| head`, there is nobody to tell.
    let mut print = |line: &str| {
        let _ = writeln!(out, "{line}");
        let _ = out.flush();
    };
    if args == ["--generate"] {
        let (code, outcome) = pure_checker::generate(&input, &mut print);
        eprintln!("{outcome}");
        return code;
    }
    let code = pure_checker::run(&args, &input, Terminal::of_output(), &mut print);
    let _ = out.flush();
    code
}

#[cfg(all(target_os = "wasi", not(target_feature = "atomics")))]
fn main() {
    exit(pure_typescript::run_deep(run));
}

#[cfg(not(all(target_os = "wasi", not(target_feature = "atomics"))))]
fn main() {
    std::thread::scope(|scope| {
        let thread = pure_typescript::spawn_deep(scope, run);
        let code = thread.ok().and_then(|thread| thread.join().ok());
        // The memory goes back with the process, which is faster than piece by piece.
        exit(code.unwrap_or(2));
    });
}
