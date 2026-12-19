mod dispatch;
mod registry;

#[cfg(test)]
mod tests;

use crate::{DataError, Result};
use serde_json::Value;
use std::{
    ffi::{CStr, CString, c_char},
    panic::{AssertUnwindSafe, catch_unwind},
    sync::OnceLock,
};

const MAX_BYTES: usize = 8 * 1024 * 1024;

fn runtime() -> Result<&'static tokio::runtime::Runtime> {
    static RUNTIME: OnceLock<Result<tokio::runtime::Runtime>> = OnceLock::new();
    RUNTIME
        .get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .map_err(|_| {
                    DataError::new(
                        "internal_error",
                        "The native storage runtime could not be initialized",
                    )
                })
        })
        .as_ref()
        .map_err(Clone::clone)
}

unsafe fn request(pointer: *const c_char) -> Result<Value> {
    if pointer.is_null() {
        return Err(DataError::invalid("Request JSON cannot be null"));
    }
    // The C contract requires a valid NUL-terminated allocation owned by the caller.
    let bytes = unsafe { CStr::from_ptr(pointer) }.to_bytes();
    if bytes.len() > MAX_BYTES {
        return Err(DataError::invalid("Request JSON exceeds 8 MiB"));
    }
    let value: Value = serde_json::from_slice(bytes)?;
    if !value.is_object() {
        return Err(DataError::invalid("Request JSON must be an object"));
    }
    Ok(value)
}

fn response(action: impl FnOnce() -> Result<Value>) -> *mut c_char {
    let result = catch_unwind(AssertUnwindSafe(action));
    let envelope = match result {
        Ok(Ok(data)) => serde_json::json!({"ok":true,"data":data}),
        Ok(Err(error)) => {
            serde_json::json!({"ok":false,"error":{"code":error.code,"message":error.message}})
        }
        Err(_) => {
            serde_json::json!({"ok":false,"error":{"code":"internal_error","message":"The native storage operation failed"}})
        }
    };
    match CString::new(envelope.to_string()) {
        Ok(response) => response.into_raw(),
        Err(_) => c"{\"ok\":false,\"error\":{\"code\":\"internal_error\",\"message\":\"Response serialization failed\"}}".to_owned().into_raw(),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn sonatry_data_abi_version() -> u32 {
    1
}

/// Executes one JSON operation. The caller must supply valid NUL-terminated UTF-8.
///
/// # Safety
/// `request_json` must be null or point to a readable NUL-terminated allocation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sonatry_data_call(request_json: *const c_char) -> *mut c_char {
    response(|| runtime()?.block_on(dispatch::call(unsafe { request(request_json)? })))
}

/// Releases exactly one response previously returned by this library.
///
/// # Safety
/// The pointer must be null or an unfreed response allocated by this library.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sonatry_data_free(response_json: *mut c_char) {
    if !response_json.is_null() {
        drop(unsafe { CString::from_raw(response_json) });
    }
}

/// Appends complete PCM16 little-endian frames without encoding them as JSON.
///
/// # Safety
/// The JSON pointer must follow `sonatry_data_call`'s contract. `pcm` must point
/// to `byte_length` readable bytes for the duration of this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sonatry_data_audio_append(
    request_json: *const c_char,
    pcm: *const u8,
    byte_length: usize,
) -> *mut c_char {
    response(|| {
        if pcm.is_null() || byte_length == 0 || byte_length > MAX_BYTES {
            return Err(DataError::invalid(
                "Audio buffer must contain 1 byte to 8 MiB",
            ));
        }
        let request = unsafe { request(request_json)? };
        let bytes = unsafe { std::slice::from_raw_parts(pcm, byte_length) };
        runtime()?.block_on(dispatch::append(request, bytes))
    })
}

/// Reads committed PCM into a caller-owned allocation; errors leave it untouched.
///
/// # Safety
/// The JSON pointer must follow `sonatry_data_call`'s contract. `output` must
/// point to `capacity` writable bytes and must not alias request memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sonatry_data_audio_read(
    request_json: *const c_char,
    output: *mut u8,
    capacity: usize,
) -> *mut c_char {
    response(|| {
        if capacity > MAX_BYTES || (output.is_null() && capacity != 0) {
            return Err(DataError::invalid(
                "Audio output must be a valid buffer up to 8 MiB",
            ));
        }
        let (receipt, bytes) =
            runtime()?.block_on(dispatch::read(unsafe { request(request_json)? }))?;
        if bytes.len() > capacity {
            return Err(DataError::new(
                "buffer_too_small",
                "The output buffer cannot hold the requested audio range",
            ));
        }
        if !bytes.is_empty() {
            if output.is_null() {
                return Err(DataError::new(
                    "buffer_too_small",
                    "The output buffer cannot hold the requested audio range",
                ));
            }
            unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), output, bytes.len()) };
        }
        Ok(serde_json::to_value(receipt)?)
    })
}
