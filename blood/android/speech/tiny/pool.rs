#![allow(unsafe_code)]

use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, Ordering};

const LEAST: usize = 16 << 10;
const MOST: usize = 12 << 20;

pub struct Kept<T> {
    free: UnsafeCell<Vec<Vec<T>>>,
    busy: AtomicBool,
}
unsafe impl<T: Send> Sync for Kept<T> {}

impl<T: Copy + Default> Kept<T> {
    const fn new() -> Self {
        Kept { free: UnsafeCell::new(Vec::new()), busy: AtomicBool::new(false) }
    }

    fn with<R>(&self, f: impl FnOnce(&mut Vec<Vec<T>>) -> R) -> R {
        while self.busy.swap(true, Ordering::Acquire) {
            core::hint::spin_loop();
        }
        let r = f(unsafe { &mut *self.free.get() });
        self.busy.store(false, Ordering::Release);
        r
    }

    fn take(&self, n: usize) -> Option<Vec<T>> {
        if n * size_of::<T>() < LEAST {
            return None;
        }
        self.with(|free| {
            let i = (0..free.len()).filter(|&i| (n..=2 * n).contains(&free[i].capacity())).min_by_key(|&i| free[i].capacity())?;
            Some(free.swap_remove(i))
        })
    }

    fn give(&self, v: Vec<T>) {
        let size = |v: &Vec<T>| v.capacity() * size_of::<T>();
        if size(&v) < LEAST {
            return;
        }
        let over = self.with(|free| {
            if free.iter().map(size).sum::<usize>() + size(&v) > MOST || free.try_reserve(1).is_err() {
                return Some(v);
            }
            free.push(v);
            None
        });
        drop(over);
    }

    fn zeros(&self, n: usize) -> Vec<T> {
        match self.take(n) {
            Some(mut v) => {
                v.clear();
                v.resize(n, T::default());
                v
            }
            None => alloc::vec![T::default(); n],
        }
    }

    fn any(&self, n: usize) -> Vec<T> {
        match self.take(n) {
            Some(mut v) => {
                v.resize(n, T::default());
                v
            }
            None => alloc::vec![T::default(); n],
        }
    }

    fn clear(&self) {
        drop(self.with(core::mem::take));
    }

    fn reset(&self) {
        self.busy.store(false, Ordering::Release);
    }
}

static FLOATS: Kept<f32> = Kept::new();
static BYTES: Kept<i8> = Kept::new();

pub fn zeros(n: usize) -> Vec<f32> {
    FLOATS.zeros(n)
}
pub fn any(n: usize) -> Vec<f32> {
    FLOATS.any(n)
}
pub fn copy(x: &[f32]) -> Vec<f32> {
    let mut v = FLOATS.any(x.len());
    v.copy_from_slice(x);
    v
}
pub fn zeros_i8(n: usize) -> Vec<i8> {
    BYTES.zeros(n)
}
pub fn any_i8(n: usize) -> Vec<i8> {
    BYTES.any(n)
}
pub fn give(v: Vec<f32>) {
    FLOATS.give(v)
}
pub fn give_i8(v: Vec<i8>) {
    BYTES.give(v)
}
pub fn clear() {
    FLOATS.clear();
    BYTES.clear();
}
pub fn reset() {
    FLOATS.reset();
    BYTES.reset();
}

pub struct Zeros(UnsafeCell<[f32; 4096]>);
unsafe impl Sync for Zeros {}
impl core::ops::Deref for Zeros {
    type Target = [f32; 4096];
    fn deref(&self) -> &[f32; 4096] {
        unsafe { &*self.0.get() }
    }
}
pub static ZEROS: Zeros = Zeros(UnsafeCell::new([0.0; 4096]));
