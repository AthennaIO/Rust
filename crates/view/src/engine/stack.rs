//! How much of the stack of its thread a render takes: running its expressions, its
//! blocks and its includes, and reading the templates it includes. One measure for all of
//! it, so a deep template stops with an error before it fills the stack, whatever the
//! build and the size of each frame.

use std::cell::Cell;
use std::marker::PhantomData;

/// The most of the stack a render may use, in bytes.
pub(crate) const MAX_STACK: usize = 512 * 1024;

thread_local! {
    /// Where the stack was when the measure of this thread started, `0` without one.
    static START: Cell<usize> = const { Cell::new(0) };
}

/// Measures the stack of its thread from where it is made until it is dropped. Made
/// inside another one, it counts from where that one started, so a render that reads a
/// template or runs another render shares one measure.
#[derive(Debug)]
pub(crate) struct Stack {
    /// Where this measure counts from.
    start: usize,
    /// Whether this one started the measure of its thread, and ends it when dropped.
    owner: bool,
    /// The measure belongs to its thread.
    _thread: PhantomData<*const ()>,
}

impl Stack {
    /// Start measuring, or join the measure this thread already has.
    pub(crate) fn measure() -> Stack {
        let here = address();
        let (start, owner) = START.with(|start| match start.get() {
            0 => {
                start.set(here);
                (here, true)
            }
            started => (started, false),
        });

        Stack {
            start,
            owner,
            _thread: PhantomData,
        }
    }

    /// Whether the stack went past [`MAX_STACK`] since the measure started.
    #[inline(always)]
    pub(crate) fn exhausted(&self) -> bool {
        exhausted_from(self.start)
    }
}

impl Drop for Stack {
    fn drop(&mut self) {
        if self.owner {
            START.with(|start| start.set(0));
        }
    }
}

/// Whether the stack of this thread went past [`MAX_STACK`] since its measure started.
/// Without a measure, it never did.
pub(crate) fn exhausted() -> bool {
    exhausted_from(START.with(Cell::get))
}

#[inline(always)]
fn exhausted_from(start: usize) -> bool {
    start != 0 && start.abs_diff(address()) > MAX_STACK
}

/// Where the stack of this thread is now.
#[inline(always)]
fn address() -> usize {
    let marker = 0_u8;

    std::hint::black_box(std::ptr::from_ref(&marker)).addr()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shares_one_measure_per_thread() {
        assert!(!exhausted());

        let outer = Stack::measure();
        let inner = Stack::measure();

        assert_eq!(outer.start, inner.start);
        assert!(!inner.owner);

        drop(inner);
        assert_ne!(START.with(Cell::get), 0);

        drop(outer);
        assert_eq!(START.with(Cell::get), 0);
    }

    #[test]
    fn tells_when_the_stack_went_past_its_limit() {
        #[inline(never)]
        fn deeper(levels: usize) -> bool {
            let room = std::hint::black_box([0_u8; 4096]);

            if exhausted() {
                return true;
            }

            levels > 0 && deeper(levels - 1) && room[0] == 0
        }

        let thread = std::thread::Builder::new()
            .stack_size(1024 * 1024)
            .spawn(|| {
                let _stack = Stack::measure();

                deeper(1000)
            });

        assert!(thread.unwrap().join().unwrap());
    }
}
