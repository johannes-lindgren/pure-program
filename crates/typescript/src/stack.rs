//! Stops what goes too deep, because code can be endless in ways that nobody thought of. A
//! full stack would end the whole program, but a panic is caught where it matters.

use std::cell::Cell;
use std::io;
use std::thread::{Builder, Scope, ScopedJoinHandle};

/// Bytes. Code can have long chains of calls. Only what is used takes memory.
const SIZE: usize = 1 << 29;
/// What is left for the last step.
const RESERVE: usize = 1 << 24;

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

/// Panics if the stack is nearly full. Everything that asks TypeScript something comes
/// here, and so does all that looks into a type, since those can contain themselves.
#[inline]
pub(crate) fn check_depth() {
    if here() <= END.get() {
        crate::memory::leave_out();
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
