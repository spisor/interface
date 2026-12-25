//! Structs that begin with their `size` belong to the caller, who may know a smaller or a larger one than this library
//! does. Only the bytes that `size` covers are read or written, and no reference is ever made to one.

use std::mem::{MaybeUninit, offset_of, size_of};
use std::ptr::{copy_nonoverlapping, from_ref, write_bytes};

use super::table::{Area, Bar, Column, Ending, Field, Options, Program, Put, Refusal, Row};

/// A struct that begins with its `size`, a U32.
///
/// # Safety
///
/// Every byte zero must be a valid value, and `size` must be its first member.
pub unsafe trait Sized32 {
    /// How many bytes the struct held when it was first published, which it never falls below.
    const FIRST_SHAPE: usize;
}

macro_rules! first_shape {
    ($type:ty, $last:ident: $kind:ty) => {
        unsafe impl Sized32 for $type {
            const FIRST_SHAPE: usize = offset_of!($type, $last) + size_of::<$kind>();
        }
    };
}

first_shape!(Options, colour_count: usize);
first_shape!(Refusal, storage: *mut u8);
first_shape!(Ending, signal: u32);
first_shape!(Column, rank: u32);
first_shape!(Row, about: *const u8);
first_shape!(Bar, detail: *const u8);
first_shape!(Field, problem: *const u8);
first_shape!(Area, lines: u32);
first_shape!(Put, is_bold: u32);
first_shape!(Program, draw: usize);

unsafe fn size_of_callers<T>(callers: *const T) -> usize {
    unsafe { callers.cast::<u32>().read() as usize }
}

/// The caller's struct as this library knows it, every byte past its `size` zero; none for NULL and for one below its
/// first shape.
pub unsafe fn read<T: Sized32>(callers: *const T) -> Option<T> {
    if callers.is_null() || unsafe { size_of_callers(callers) } < T::FIRST_SHAPE {
        return None;
    }
    let mut own = MaybeUninit::<T>::zeroed();
    unsafe {
        let held = size_of_callers(callers).min(size_of::<T>());
        copy_nonoverlapping(callers.cast::<u8>(), own.as_mut_ptr().cast::<u8>(), held);
        Some(own.assume_init())
    }
}

/// Fills a struct [`read`] took, as far as its `size` says. The `size` stays, and what the caller knows beyond this
/// library is zeroed.
pub unsafe fn write<T: Sized32>(callers: *mut T, own: &T) {
    const SIZE: usize = size_of::<u32>();
    unsafe {
        let theirs = size_of_callers(callers);
        let held = theirs.min(size_of::<T>());
        let (to, from) = (callers.cast::<u8>(), from_ref(own).cast::<u8>());
        copy_nonoverlapping(from.add(SIZE), to.add(SIZE), held - SIZE);
        write_bytes(to.add(held), 0, theirs - held);
    }
}

#[cfg(test)]
mod tests {
    use super::{Sized32, read, write};
    use std::mem::{offset_of, size_of};

    /// A struct as a later version has it: `added` came after it was first published.
    #[repr(C)]
    struct Grown {
        size: u32,
        first: u64,
        added: u64,
    }

    unsafe impl Sized32 for Grown {
        const FIRST_SHAPE: usize = offset_of!(Grown, added);
    }

    const GUARD: u64 = 0xa5a5_a5a5_a5a5_a5a5;

    /// A caller's struct of `size` bytes, with its own memory behind it.
    fn callers(size: usize) -> [u64; 6] {
        let mut memory = [GUARD; 6];
        memory[..size / 8].fill(7);
        // The struct's first member is a U32 at its beginning.
        unsafe { memory.as_mut_ptr().cast::<u32>().write(size as u32) };
        memory
    }

    const OURS: Grown = Grown {
        size: 0,
        first: 1,
        added: 2,
    };

    #[test]
    fn a_caller_built_before_the_struct_grew_is_served_and_nothing_behind_it_is_touched() {
        let mut memory = callers(Grown::FIRST_SHAPE);
        let its = memory.as_mut_ptr().cast::<Grown>();
        let seen = unsafe { read(its) }.expect("the first shape is enough");
        assert_eq!((seen.first, seen.added), (7, 0));
        unsafe { write(its, &OURS) };
        assert_eq!(memory[1..], [1, GUARD, GUARD, GUARD, GUARD]);
    }

    #[test]
    fn a_caller_that_knows_more_keeps_its_size_and_finds_the_rest_empty() {
        let size = size_of::<Grown>() + 16;
        let mut memory = callers(size);
        let its = memory.as_mut_ptr().cast::<Grown>();
        unsafe { write(its, &OURS) };
        assert_eq!(unsafe { its.cast::<u32>().read() }, size as u32);
        assert_eq!(memory[1..], [1, 2, 0, 0, GUARD]);
    }

    #[test]
    fn a_struct_below_its_first_shape_is_not_read() {
        let mut memory = callers(Grown::FIRST_SHAPE - 8);
        assert!(unsafe { read(memory.as_mut_ptr().cast::<Grown>()) }.is_none());
    }
}
