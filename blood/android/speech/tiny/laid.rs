#![allow(unsafe_code)]

use super::{Lay, Path, Quant, QuantF, path, place};
use crate::model::{Ints, TensorMeta, Tensors};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU8, Ordering::Relaxed};

pub struct Bytes {
    at: *const u8,
    n: usize,
    _own: Vec<u8>,
}
unsafe impl Send for Bytes {}
unsafe impl Sync for Bytes {}

impl From<Vec<u8>> for Bytes {
    fn from(own: Vec<u8>) -> Bytes {
        Bytes { at: own.as_ptr(), n: own.len(), _own: own }
    }
}

impl core::ops::Deref for Bytes {
    type Target = [u8];
    #[inline(always)]
    fn deref(&self) -> &[u8] {
        unsafe { core::slice::from_raw_parts(self.at, self.n) }
    }
}

static FILE: AtomicU8 = AtomicU8::new(0);

pub fn mine() -> u8 {
    if path() == Path::Dot { 1 } else { 2 }
}

pub fn expect(lay: u8) {
    FILE.store(lay, Relaxed);
}

fn fits(dims: &[usize], bits: u8, group: usize, row: usize) -> bool {
    bits == 4 && dims.len() == 2 && dims[0] % 8 == 0 && row == dims[1] && group % 16 == 0
}

pub(crate) fn of(dims: &[usize], bits: u8, group: usize, row: usize) -> u8 {
    if fits(dims, bits, group, row) { FILE.load(Relaxed) } else { 0 }
}

fn lay(of: u8) -> Lay {
    if of == 1 { Lay::Dot4 } else { Lay::Pair }
}

#[inline(never)]
fn turn<const U: usize>(row: &[u8], int4: bool, panel: &mut [u8], o: usize) {
    for (from, to) in row.chunks_exact(U).zip(panel.chunks_exact_mut(8 * U)) {
        let to = &mut to[o * U..(o + 1) * U];
        if int4 {
            for i in 0..U / 2 {
                let (a, b) = (from[i] ^ 0x88, from[i + U / 2] ^ 0x88);
                to[2 * i] = a & 15 | b << 4;
                to[2 * i + 1] = a >> 4 | b & 0xf0;
            }
        } else {
            to.copy_from_slice(from);
        }
    }
}

fn put(row: &[u8], int4: bool, panel: &mut [u8], o: usize) {
    if mine() == 1 { turn::<4>(row, int4, panel, o) } else { turn::<8>(row, int4, panel, o) }
}

pub fn lay_out(file: &mut [u8]) -> Option<()> {
    expect(0);
    let mut all = Vec::new();
    for (dims, meta) in Tensors::parse(file).ok()?.t.values() {
        if let TensorMeta::Int { bits, group, row, raw_off, raw_len, .. } = meta {
            if fits(dims, *bits, *group, *row) {
                all.push((*raw_off as usize, *raw_len, row / 2));
            }
        }
    }
    let mut rows = Vec::new();
    for (at, n, row) in all {
        for panel in file.get_mut(at..at + n)?.chunks_exact_mut(8 * row) {
            rows.clear();
            rows.extend_from_slice(panel);
            for (o, r) in rows.chunks_exact(row).enumerate() {
                put(r, true, panel, o);
            }
        }
    }
    Some(())
}

impl Ints<'_> {
    pub(crate) fn bytes(&self, r: usize) -> &[u8] {
        let n = if self.bits == 4 { self.row / 2 } else { self.row };
        &self.raw[r * n..(r + 1) * n]
    }

    #[cold]
    pub(crate) fn laid_code(&self, r: usize, c: usize) -> i8 {
        let (b, high) = place(lay(self.laid), true, r % 8, c);
        let b = self.raw[r / 8 * self.row * 4 + b];
        ((if high { b & 0xf0 } else { b << 4 }) as i8) >> 4
    }
}

impl Quant {
    pub(crate) fn from_rows<'a>(n: usize, k: usize, group: usize, int4: bool, row: impl Fn(usize) -> &'a [u8], scale: impl Fn(usize, usize) -> f32) -> Quant {
        let size = 8 * if int4 { k / 2 } else { k };
        let mut w = alloc::vec![0; n.div_ceil(8) * size];
        for j in 0..n {
            put(&row(j)[..size / 8], int4, &mut w[j / 8 * size..][..size], j % 8);
        }
        Quant::holding(n, k, group, int4, w.into(), scale)
    }

    pub(crate) fn from_ints(n: usize, k: usize, q: &Ints) -> Quant {
        let scale = |j: usize, c: usize| q.scale(j, c * q.group);
        if q.laid == 0 {
            return Quant::from_rows(n, k, q.group, q.bits == 4, |j| q.bytes(j), scale);
        }
        if q.laid != mine() {
            return Quant::new(n, k, q.group, true, |j, p| q.code(j, p), scale);
        }
        Quant::holding(n, k, q.group, true, Bytes { at: q.raw.as_ptr(), n: q.raw.len(), _own: Vec::new() }, scale)
    }

    fn holding(n: usize, k: usize, group: usize, int4: bool, w: Bytes, scale: impl Fn(usize, usize) -> f32) -> Quant {
        let groups = k / group;
        let part = if int4 { 1.0 / 16.0 } else { 1.0 };
        let mut s = alloc::vec![0.0; n.div_ceil(8) * groups * 8];
        for j in 0..n {
            for c in 0..groups {
                s[(j / 8 * groups + c) * 8 + j % 8] = scale(j, c) * part;
            }
        }
        Quant { n, k, group, int4, lay: lay(mine()), w, s }
    }
}

impl QuantF {
    pub(crate) fn from_rows<'a>(n: usize, k: usize, row: impl Fn(usize) -> &'a [u8], scale: impl Fn(usize) -> f32) -> QuantF {
        if cfg!(target_arch = "aarch64") && k % 16 == 0 {
            return QuantF { n, k, q: Vec::new(), s: Vec::new(), wide: Some(Quant::from_rows(n, k, k, false, row, |j, _| scale(j))) };
        }
        QuantF::new(n, k, |j, p| row(j)[p] as i8, scale)
    }
}
