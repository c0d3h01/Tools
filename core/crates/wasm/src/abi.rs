//! The functions that WebAssembly exports to JavaScript.
//!
//! JavaScript copies a request into memory from `tc_alloc`, calls `tc_call`,
//! reads the answer at `tc_result_ptr` / `tc_result_len` and clears it, then
//! frees the request. A request is a value list `[operation, arguments]`. `tc_call`
//! returns 0 when the answer is the result and 1 when it is an error map with
//! `kind` and `message`.

use crate::ops;
use crate::value::{self, Answer, Value};
use std::cell::RefCell;

thread_local! {
    static RESULT: RefCell<Option<Answer>> = const { RefCell::new(None) };
}

#[no_mangle]
pub extern "C" fn tc_alloc(len: usize) -> *mut u8 {
    let mut buf = Vec::<u8>::with_capacity(len.max(1));
    let ptr = buf.as_mut_ptr();
    std::mem::forget(buf);
    ptr
}

/// # Safety
/// `ptr` and `len` must come from one earlier `tc_alloc` call.
#[no_mangle]
pub unsafe extern "C" fn tc_free(ptr: *mut u8, len: usize) {
    drop(Vec::from_raw_parts(ptr, 0, len.max(1)));
}

/// # Safety
/// `ptr` must point to `len` readable bytes.
#[no_mangle]
pub unsafe extern "C" fn tc_call(ptr: *const u8, len: usize) -> u32 {
    let request = std::slice::from_raw_parts(ptr, len);
    let (status, answer) = handle(request);
    RESULT.with(|r| *r.borrow_mut() = Some(Answer::new(answer)));
    status
}

#[no_mangle]
pub extern "C" fn tc_result_ptr() -> *const u8 {
    RESULT.with(|r| r.borrow().as_ref().map_or(std::ptr::null(), |a| a.encoded().as_ptr()))
}

#[no_mangle]
pub extern "C" fn tc_result_len() -> usize {
    RESULT.with(|r| r.borrow().as_ref().map_or(0, |a| a.encoded().len()))
}

/// Frees the last answer once JavaScript has copied it.
#[no_mangle]
pub extern "C" fn tc_result_clear() {
    RESULT.with(|r| *r.borrow_mut() = None);
}

/// Decodes a request, runs it and encodes the answer. Public so native tests
/// can drive the same path JavaScript does.
pub fn handle(request: &[u8]) -> (u32, Value<'static>) {
    let parsed = value::decode(request).ok().and_then(|v| match v {
        Value::List(mut items) if items.len() == 2 => {
            let args = items.pop()?;
            match items.pop()? {
                Value::Str(op) => Some((op, args)),
                _ => None,
            }
        }
        _ => None,
    });
    let Some((op, args)) = parsed else {
        return (1, ops::CoreError::new("bad_request", "The request could not be read.").into_value());
    };
    match ops::call(&op, &args) {
        Ok(v) => (0, v),
        Err(e) => (1, e.into_value()),
    }
}
