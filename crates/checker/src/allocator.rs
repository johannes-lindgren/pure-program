//! Memory for each thread. The allocator of WASI has one lock for all threads, which made four threads slower than one, and those of other systems take longer too.
//! This keeps small blocks for each thread, and asks the other one only for large pieces.
//!
//! A block that is freed stays with the thread that freed it, for blocks of the same size. That wastes some memory, which
//! goes back when the process ends.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::ptr::null_mut;

/// Blocks above this size are rare, and come from the other allocator.
const LARGEST: usize = 1 << 15;
const ALIGNMENT: usize = 16;
/// Up to here, sizes are 16 bytes apart. Above, there are four sizes up to each power of two.
const SMALL: usize = 128;
const CLASSES: usize = 40;
/// What a thread takes at once.
const CHUNK: usize = 1 << 18;

/// The start of a block that is free.
struct Free {
    next: *mut Free,
}

struct Local {
    free: [Cell<*mut Free>; CLASSES],
    /// The part of the last chunk that was never used.
    rest: Cell<*mut u8>,
    left: Cell<usize>,
}

thread_local! {
    static LOCAL: Local = const {
        Local {
            free: [const { Cell::new(null_mut()) }; CLASSES],
            rest: Cell::new(null_mut()),
            left: Cell::new(0),
        }
    };
}

/// The number of a class, and the size of its blocks. `None` if this is not for blocks like that.
fn class_of(layout: Layout) -> Option<(usize, usize)> {
    let size = layout.size().max(1);
    if size > LARGEST || layout.align() > ALIGNMENT {
        return None;
    }
    let last = size - 1;
    if size <= SMALL {
        return Some((last / ALIGNMENT, (last / ALIGNMENT + 1) * ALIGNMENT));
    }
    let bits = (usize::BITS - last.leading_zeros()) as usize;
    let step = bits - 3;
    let quarter = last >> step;
    Some((8 + (bits - 8) * 4 + quarter - 4, (quarter + 1) << step))
}

pub struct PerThread;

// SAFETY: a block belongs to one class, which only depends on its layout, and is as large as that class says. Chunks are
// never given back, so all blocks stay valid. Each list is only used by its thread.
unsafe impl GlobalAlloc for PerThread {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let Some((class, size)) = class_of(layout) else {
            // SAFETY: the caller keeps to the same rules.
            return unsafe { System.alloc(layout) };
        };
        LOCAL.with(|local| {
            let first = local.free[class].get();
            if !first.is_null() {
                // SAFETY: only `dealloc` puts blocks here, and it writes this first.
                local.free[class].set(unsafe { (*first).next });
                return first.cast();
            }
            if local.left.get() < size {
                // SAFETY: the layout has a size.
                let chunk = unsafe { System.alloc(Layout::new::<Chunk>()) };
                if chunk.is_null() {
                    return chunk;
                }
                local.rest.set(chunk);
                local.left.set(CHUNK);
            }
            let block = local.rest.get();
            // SAFETY: there is enough left, as was just checked.
            local.rest.set(unsafe { block.add(size) });
            local.left.set(local.left.get() - size);
            block
        })
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if class_of(layout).is_none() {
            // The system has memory that is zero already, and only takes it when something uses it.
            // SAFETY: the caller keeps to the same rules.
            return unsafe { System.alloc_zeroed(layout) };
        }
        // SAFETY: the caller keeps to the same rules, and the block has at least the size of the layout.
        unsafe {
            let block = self.alloc(layout);
            if !block.is_null() {
                block.write_bytes(0, layout.size());
            }
            block
        }
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        let Some((class, _)) = class_of(layout) else {
            // SAFETY: `alloc` got it there, because the layout is the same.
            return unsafe { System.dealloc(block, layout) };
        };
        LOCAL.with(|local| {
            let block = block.cast::<Free>();
            let next = local.free[class].replace(block);
            // SAFETY: nobody uses the block any more, and each has room for this and is aligned.
            unsafe { block.write(Free { next }) };
        });
    }

    unsafe fn realloc(&self, block: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // SAFETY: the caller says that this size is valid.
        let wanted = unsafe { Layout::from_size_align_unchecked(size, layout.align()) };
        match (class_of(layout), class_of(wanted)) {
            // SAFETY: the other allocator has it, and keeps it.
            (None, None) => unsafe { System.realloc(block, layout, size) },
            (Some((old, _)), Some((new, _))) if old == new => block,
            _ => {
                // SAFETY: both blocks are at least as large as what is copied.
                unsafe {
                    let target = self.alloc(wanted);
                    if !target.is_null() {
                        target.copy_from_nonoverlapping(block, size.min(layout.size()));
                        self.dealloc(block, layout);
                    }
                    target
                }
            }
        }
    }
}

#[repr(align(16))]
struct Chunk {
    _bytes: [u8; CHUNK],
}

#[cfg(test)]
mod tests {
    use std::alloc::{GlobalAlloc, Layout};

    use super::{CLASSES, LARGEST, PerThread, class_of};

    #[test]
    fn has_a_class_for_each_size() {
        let mut last = (0, 0);
        for size in 1..=LARGEST {
            let layout = Layout::from_size_align(size, 8).expect("it is valid");
            let (class, room) = class_of(layout).expect("it is small enough");
            assert!(class < CLASSES && room >= size && room % 16 == 0, "{size}");
            // All blocks of a class are equally large.
            assert!(
                (class, room) == last || class == last.0 + usize::from(size > 1) && room > last.1,
                "{size}"
            );
            last = (class, room);
        }
        assert_eq!(last, (CLASSES - 1, LARGEST));
    }

    #[test]
    fn keeps_what_is_in_blocks_apart() {
        let sizes = [1, 16, 17, 200, 5000, LARGEST, LARGEST + 1, 100_000];
        let layout_of = |size| Layout::from_size_align(size, 8).expect("it is valid");
        for round in 0..3_u8 {
            // SAFETY: each block is used with its own layout, and freed once.
            unsafe {
                let blocks: Vec<_> = (0..400)
                    .map(|index| {
                        let size = sizes[index % sizes.len()];
                        let block = PerThread.alloc(layout_of(size));
                        block.write_bytes(index as u8 ^ round, size);
                        (index, size, block)
                    })
                    .collect();
                for (index, size, block) in blocks {
                    let larger = sizes[(index + 3) % sizes.len()];
                    let block = PerThread.realloc(block, layout_of(size), larger);
                    let kept = std::slice::from_raw_parts(block, size.min(larger));
                    assert!(kept.iter().all(|&byte| byte == index as u8 ^ round));
                    PerThread.dealloc(block, layout_of(larger));
                }
            }
        }
    }
}
