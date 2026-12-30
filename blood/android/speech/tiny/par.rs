#![allow(unsafe_code)]

use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};

pub const MIN_WORK: usize = 1 << 19;

static THREADS: AtomicUsize = AtomicUsize::new(1);
static ALONE: AtomicBool = AtomicBool::new(false);

unsafe extern "C" {
    fn tiny_share(n: usize, task: unsafe extern "C" fn(*const c_void, usize), with: *const c_void);
}

pub fn set_threads(n: usize) {
    THREADS.store(n.max(1), Relaxed);
}

pub fn reset() {
    ALONE.store(false, Relaxed);
}

pub fn threads() -> usize {
    if ALONE.load(Relaxed) { 1 } else { THREADS.load(Relaxed) }
}

pub fn block_rows(rows: usize, max: usize) -> usize {
    let t = threads();
    if t < 2 { max } else { rows.div_ceil(4 * t).div_ceil(8).saturating_mul(8).clamp(16, max) }
}

pub fn serial<R>(body: impl FnOnce() -> R) -> R {
    let was = ALONE.swap(true, Relaxed);
    let r = body();
    ALONE.store(was, Relaxed);
    r
}

fn run(n: usize, f: &(dyn Fn(usize) + Sync)) {
    unsafe extern "C" fn task(with: *const c_void, i: usize) {
        unsafe { (*with.cast::<&(dyn Fn(usize) + Sync)>())(i) }
    }
    serial(|| unsafe { tiny_share(n, task, (&raw const f).cast()) });
}

struct Out<T>(*mut T);
unsafe impl<T: Send> Sync for Out<T> {}

impl<T> Out<T> {
    fn at(&self, i: usize) -> *mut T {
        unsafe { self.0.add(i) }
    }
}

pub fn chunks_mut<T: Send>(out: &mut [T], len: usize, work: usize, f: impl Fn(usize, &mut [T]) + Sync) {
    let len = len.max(1);
    if work < MIN_WORK || out.len() <= len || threads() < 2 {
        out.chunks_mut(len).enumerate().for_each(|(i, c)| f(i, c));
        return;
    }
    let (all, to) = (out.len(), Out(out.as_mut_ptr()));
    run(all.div_ceil(len), &|i| f(i, unsafe { core::slice::from_raw_parts_mut(to.at(i * len), len.min(all - i * len)) }));
}

pub fn map<T: Send>(n: usize, work: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    if work < MIN_WORK || n < 2 || threads() < 2 {
        return (0..n).map(f).collect();
    }
    let mut out: Vec<T> = Vec::with_capacity(n);
    let to = Out(out.as_mut_ptr());
    run(n, &|i| unsafe { to.at(i).write(f(i)) });
    unsafe { out.set_len(n) };
    out
}
