//! Takt's core for the web app: the same Rust every other client links,
//! compiled to WebAssembly (`wasm32-wasip1`, for its SQLite) and reached
//! through one call that takes and returns JSON.
//!
//! Nothing about tasks or sync is decided here or in the browser's code. A
//! write is the core's own, so it goes through the core's triggers into the
//! sync outbox; push bodies are made, stamped and acknowledged, and pulled
//! pages merged, by `takt_core::sync`, as on the Mac and the phones. The
//! browser moves bytes (`web/src/worker/sync.ts`) and draws what
//! [`views`] hands it. `cli/src/remote/accounts.rs` is the other client
//! shaped like this.
//!
//! The browser can't call UniFFI's exports: its bindings are for Swift and
//! Kotlin. [`Engine::call`] is the whole boundary instead.

mod app;
mod details;
mod engine;
mod focus;
mod lists;
mod outside;
mod views;

pub use engine::{Engine, Fail};

use std::cell::RefCell;

thread_local! {
    static ENGINE: RefCell<Engine> = RefCell::new(Engine::default());
}

/// A buffer for the caller to write a request into.
#[unsafe(no_mangle)]
pub extern "C" fn takt_alloc(len: usize) -> *mut u8 {
    Box::into_raw(vec![0u8; len].into_boxed_slice()).cast()
}

/// Frees a buffer from [`takt_alloc`] or [`takt_call`].
///
/// # Safety
/// `ptr` and `len` are exactly those of a buffer this module handed out, not
/// yet freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn takt_free(ptr: *mut u8, len: usize) {
    drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)) });
}

/// Runs the request `{"method", "args"}` at `ptr`, and returns the answer's
/// address and length packed as `address << 32 | length`: `{"ok": …}` or
/// `{"error": {"code", "message"}}`. The request stays the caller's to free,
/// and so does the answer.
///
/// # Safety
/// `ptr` points at `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn takt_call(ptr: *const u8, len: usize) -> u64 {
    let request = unsafe { std::slice::from_raw_parts(ptr, len) };
    let answer = ENGINE.with(|engine| engine.borrow_mut().answer(request));
    let bytes = answer.into_bytes().into_boxed_slice();
    let length = bytes.len() as u64;
    let address = Box::into_raw(bytes).cast::<u8>() as usize as u64;
    (address << 32) | length
}
