//! The host ABI (host API 1), as in `sdk/rust/src/abi.rs`: memory handover between the runtime
//! and Bragnan. Results pack a pointer and a length as `(ptr << 32) | len`.

fn pack(ptr: i32, len: usize) -> i64 {
    ((u64::from(ptr as u32) << 32) | (len as u64 & 0xffff_ffff)) as i64
}

fn unpack(packed: i64) -> (i32, i32) {
    let p = packed as u64;
    ((p >> 32) as i32, (p & 0xffff_ffff) as i32)
}

/// Memory for a message the host writes in (each call runs in a fresh instance: nothing is freed).
pub fn alloc(len: i32) -> i32 {
    let mut buf: Vec<u8> = Vec::with_capacity(len.max(0) as usize);
    let ptr = buf.as_mut_ptr();
    std::mem::forget(buf);
    ptr as usize as i32
}

/// Takes back a buffer from [`alloc`] that the host filled.
pub fn take(ptr: i32, len: i32) -> Vec<u8> {
    let len = len.max(0) as usize;
    // SAFETY: `ptr` comes from `alloc(len)` (capacity `len`) and the host wrote `len` bytes.
    unsafe { Vec::from_raw_parts(ptr as usize as *mut u8, len, len) }
}

/// Hands a result to the host.
pub fn give(out: Vec<u8>) -> i64 {
    let len = out.len();
    let ptr = out.as_ptr() as usize as i32;
    std::mem::forget(out);
    pack(ptr, len)
}

#[cfg(target_arch = "wasm32")]
#[link(wasm_import_module = "bragnan")]
unsafe extern "C" {
    #[link_name = "host"]
    fn raw_host(ptr: i32, len: i32) -> i64;
}

/// Sends one JSON request to the broker and returns its JSON reply.
#[cfg(target_arch = "wasm32")]
pub fn host_call(request: &[u8]) -> Vec<u8> {
    // SAFETY: the host reads `request` during the call and answers through `alloc`.
    let packed = unsafe { raw_host(request.as_ptr() as usize as i32, request.len() as i32) };
    let (ptr, len) = unpack(packed);
    take(ptr, len)
}

/// Outside WebAssembly there is no host (the runtime is only built for wasm32-wasip1).
#[cfg(not(target_arch = "wasm32"))]
pub fn host_call(_request: &[u8]) -> Vec<u8> {
    let _ = unpack;
    br#"{"error":"no host outside WebAssembly"}"#.to_vec()
}
