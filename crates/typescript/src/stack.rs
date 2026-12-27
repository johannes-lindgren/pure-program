//! Stops what goes too deep, because code can be endless in ways that nobody thought of. A
//! full stack would end the whole program, but a panic is caught where it matters.

use std::cell::Cell;
use std::io;
use std::thread::{Builder, Scope, ScopedJoinHandle};

/// Bytes. Code can have long chains of calls. Only what is used takes memory. In WebAssembly, all threads
/// share 4 GB, and another part of each stack is outside of them: see `STACK_MB` in `packages/checker-wasm`.
const SIZE: usize = if cfg!(target_os = "wasi") {
    1 << 26
} else {
    1 << 29
};
/// What is left for the last step.
const RESERVE: usize = SIZE / 32;

thread_local! {
    /// The lowest address that may be used. Stacks grow down.
    static END: Cell<usize> = const { Cell::new(0) };
}

fn here() -> usize {
    let place = 0_u8;
    &raw const place as usize
}

/// Runs something in a thread of its own, with a large stack.
pub fn spawn_deep<'scope, Answer: Send + 'scope>(
    scope: &'scope Scope<'scope, '_>,
    work: impl FnOnce() -> Answer + Send + 'scope,
) -> io::Result<ScopedJoinHandle<'scope, Answer>> {
    Builder::new().stack_size(SIZE).spawn_scoped(scope, || {
        END.set(here().saturating_sub(SIZE - RESERVE));
        work()
    })
}

/// Runs something on the stack of this thread, for WebAssembly without threads, as in a browser. The program must have been
/// linked with a stack of this size: see `.cargo/config.toml`.
#[cfg(all(target_os = "wasi", not(target_feature = "atomics")))]
pub fn run_deep<Answer>(work: impl FnOnce() -> Answer) -> Answer {
    END.set(here().saturating_sub(SIZE - RESERVE));
    work()
}

/// Panics if the stack is nearly full. Everything that asks TypeScript something comes
/// here, and so does all that looks into a type, since those can contain themselves.
#[inline]
pub(crate) fn check_depth() {
    if here() <= END.get() {
        crate::memory::leave_out();
        // How deep it already was depends on what the thread did before.
        crate::record::give_up();
        panic!("the code goes too deep");
    }
}

#[cfg(test)]
mod tests {
    use super::{check_depth, spawn_deep};

    #[expect(unconditional_recursion)]
    fn endless(depth: usize) -> usize {
        check_depth();
        endless(depth + 1).wrapping_add(std::hint::black_box(depth))
    }

    #[test]
    fn stops_before_the_stack_is_full() {
        let result = std::thread::scope(|scope| {
            let thread = spawn_deep(scope, || std::panic::catch_unwind(|| endless(0)));
            thread.expect("it starts").join()
        });
        assert!(result.expect("the thread lives").is_err());
    }
}
