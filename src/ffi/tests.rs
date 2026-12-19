use super::*;
use serde_json::json;

fn take(pointer: *mut c_char) -> Value {
    assert!(!pointer.is_null());
    // SAFETY: This test consumes exactly one response from this library.
    let value = serde_json::from_slice(unsafe { CStr::from_ptr(pointer) }.to_bytes()).unwrap();
    unsafe { sonatry_data_free(pointer) };
    value
}

fn call(value: Value) -> Value {
    let request = CString::new(value.to_string()).unwrap();
    // SAFETY: CString keeps the request alive until the native call returns.
    take(unsafe { sonatry_data_call(request.as_ptr()) })
}

#[test]
fn native_json_and_binary_buffers_obey_the_c_contract() {
    assert_eq!(sonatry_data_abi_version(), 1);
    // SAFETY: Null is an explicitly handled invalid request and a valid free no-op.
    assert_eq!(
        take(unsafe { sonatry_data_call(std::ptr::null()) })["error"]["code"],
        "invalid_input"
    );
    unsafe { sonatry_data_free(std::ptr::null_mut()) };
    let invalid = c"not JSON";
    // SAFETY: The static C literal is valid for the duration of the call.
    assert_eq!(
        take(unsafe { sonatry_data_call(invalid.as_ptr()) })["ok"],
        false
    );
    let directory = tempfile::tempdir().unwrap();
    let opened = call(json!({"op":"store.open","path":directory.path().join("native.db")}));
    assert_eq!(opened["ok"], true);
    let id = opened["data"]["storeId"].as_u64().unwrap();
    let session_id = uuid::Uuid::new_v4().to_string();
    assert_eq!(
        call(
            json!({"op":"session.put","storeId":id,"session":{"id":session_id,"title":"Synthetic"}})
        )["ok"],
        true
    );
    assert_eq!(
        call(
            json!({"op":"track.put","storeId":id,"track":{"sessionId":session_id,"id":"audio","sampleRate":16000,"channels":1}})
        )["ok"],
        true
    );
    let pcm = [0_u8, 0, 255, 127, 0, 128, 10, 0];
    let append = CString::new(
        json!({"storeId":id,"sessionId":session_id,"trackId":"audio","expectedFrames":0})
            .to_string(),
    )
    .unwrap();
    // SAFETY: Both input allocations remain alive and have the declared length.
    assert_eq!(
        take(unsafe { sonatry_data_audio_append(append.as_ptr(), pcm.as_ptr(), pcm.len()) })["data"]
            ["frameCount"],
        4
    );
    let read = CString::new(json!({"storeId":id,"sessionId":session_id,"trackId":"audio","startFrame":1,"frameCount":2}).to_string()).unwrap();
    let mut output = [0xAB_u8; 4];
    // SAFETY: The output allocation has at least the capacity passed to the API.
    assert_eq!(
        take(unsafe { sonatry_data_audio_read(read.as_ptr(), output.as_mut_ptr(), 2) })["error"]["code"],
        "buffer_too_small"
    );
    assert_eq!(output, [0xAB; 4]);
    let receipt =
        take(unsafe { sonatry_data_audio_read(read.as_ptr(), output.as_mut_ptr(), output.len()) });
    assert_eq!(receipt["data"]["byteLength"], 4);
    assert_eq!(output, pcm[2..6]);
    assert_eq!(call(json!({"op":"store.close","storeId":id}))["ok"], true);
    assert_eq!(
        call(json!({"op":"store.info","storeId":id}))["error"]["code"],
        "store_closed"
    );
}
