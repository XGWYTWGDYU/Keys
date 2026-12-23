//! C 接口，见 include/keys.h
use crate::api::Shared;
use std::{ffi::{c_char, c_void, CStr, CString}, panic::{catch_unwind, AssertUnwindSafe}, sync::Arc};

pub struct KeysHandle(Arc<Shared>);
struct Ctx(*mut c_void);
// 客户端保证 ctx 在句柄存活期间有效，且回调可在任意线程执行
unsafe impl Send for Ctx {}
unsafe impl Sync for Ctx {}
impl Ctx {
    fn get(&self) -> *mut c_void {
        self.0
    }
}

fn give(s: String) -> *mut c_char {
    CString::new(s).unwrap_or_default().into_raw()
}

#[no_mangle]
pub unsafe extern "C" fn keys_open(dir: *const c_char) -> *mut KeysHandle {
    if dir.is_null() {
        return std::ptr::null_mut();
    }
    let dir = CStr::from_ptr(dir).to_string_lossy().into_owned();
    catch_unwind(|| Shared::open(dir)).ok().and_then(Result::ok).map_or(std::ptr::null_mut(), |s| Box::into_raw(Box::new(KeysHandle(s))))
}
#[no_mangle]
pub unsafe extern "C" fn keys_call(h: *const KeysHandle, req: *const c_char) -> *mut c_char {
    if h.is_null() || req.is_null() {
        return std::ptr::null_mut();
    }
    let req = CStr::from_ptr(req).to_string_lossy();
    let r = catch_unwind(AssertUnwindSafe(|| (*h).0.call(&req)));
    give(r.unwrap_or_else(|_| r#"{"error":{"code":"panic","msg":"内部错误"}}"#.into()))
}
#[no_mangle]
pub unsafe extern "C" fn keys_free(s: *mut c_char) {
    if !s.is_null() {
        // 返回值里可能有明文，释放前抹掉
        zeroize::Zeroize::zeroize(&mut CString::from_raw(s).into_bytes_with_nul());
    }
}
#[no_mangle]
pub unsafe extern "C" fn keys_on_event(h: *const KeysHandle, cb: Option<extern "C" fn(*mut c_void, *const c_char)>, ctx: *mut c_void) {
    if h.is_null() {
        return;
    }
    let ctx = Ctx(ctx);
    (*h).0.on_event(cb.map(|cb| {
        Box::new(move |s: &str| {
            if let Ok(c) = CString::new(s) {
                cb(ctx.get(), c.as_ptr())
            }
        }) as Box<dyn Fn(&str) + Send + Sync>
    }));
}
#[no_mangle]
pub unsafe extern "C" fn keys_close(h: *mut KeysHandle) {
    if !h.is_null() {
        drop(Box::from_raw(h));
    }
}
