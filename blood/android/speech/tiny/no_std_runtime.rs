#![allow(unsafe_code)]

use core::alloc::{GlobalAlloc, Layout};

unsafe extern "C" {
    fn malloc(size: usize) -> *mut u8;
    fn calloc(n: usize, size: usize) -> *mut u8;
    fn realloc(p: *mut u8, size: usize) -> *mut u8;
    fn aligned_alloc(align: usize, size: usize) -> *mut u8;
    fn free(p: *mut u8);
    fn tiny_fail() -> !;
}

struct Host;

unsafe impl GlobalAlloc for Host {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        unsafe { if l.align() <= 16 { malloc(l.size()) } else { aligned_alloc(l.align(), l.pad_to_align().size()) } }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        if l.align() <= 16 {
            return unsafe { calloc(1, l.size()) };
        }
        let p = unsafe { self.alloc(l) };
        if !p.is_null() {
            unsafe { p.write_bytes(0, l.size()) };
        }
        p
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, size: usize) -> *mut u8 {
        if l.align() <= 16 {
            return unsafe { realloc(p, size) };
        }
        let new = unsafe { self.alloc(Layout::from_size_align_unchecked(size, l.align())) };
        if !new.is_null() {
            unsafe {
                p.copy_to_nonoverlapping(new, l.size().min(size));
                free(p);
            }
        }
        new
    }
    unsafe fn dealloc(&self, p: *mut u8, _: Layout) {
        unsafe { free(p) }
    }
}

#[global_allocator]
static HOST: Host = Host;

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    unsafe { tiny_fail() }
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_eh_personality() {}
