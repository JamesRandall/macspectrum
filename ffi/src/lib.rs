//! The C API: see include/sinclair.h.
//!
//! A session isn't thread-safe: whoever has it uses it from one thread at a time.

use sinclair_core::computer::{Model, Roms, INPUT};
use sinclair_core::rewind::THUMB;
use sinclair_core::session::{lone_command, Session};
use sinclair_core::Stop;
use serde_json::{json, Value};
use std::ffi::{c_char, CStr, CString};
use std::slice;

fn string(s: String) -> *mut c_char {
    CString::new(s.replace('\0', "")).unwrap().into_raw()
}

unsafe fn bytes<'a>(p: *const u8, n: usize) -> &'a [u8] {
    if p.is_null() || n == 0 { &[] } else { unsafe { slice::from_raw_parts(p, n) } }
}

unsafe fn word(p: *const c_char) -> String {
    if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() }
}

/// A computer, switched on: `roms` is the folder they're in, `model` one of the ids "models" gives.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zx_new(roms: *const c_char, model: *const c_char, error: *mut *mut c_char) -> *mut Session {
    let (folder, id) = unsafe { (word(roms), word(model)) };
    let made = Model::named(&id).ok_or(format!("“{id}” isn’t a model.")).and_then(|m| Session::new(Roms { folder: folder.into() }, m));
    match made {
        Ok(s) => Box::into_raw(Box::new(s)),
        Err(e) => {
            if !error.is_null() {
                unsafe { *error = string(e) };
            }
            std::ptr::null_mut()
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zx_free(s: *mut Session) {
    if !s.is_null() {
        drop(unsafe { Box::from_raw(s) });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zx_string_free(s: *mut c_char) {
    if !s.is_null() {
        drop(unsafe { CString::from_raw(s) });
    }
}

fn number(s: Stop) -> i32 {
    match s {
        Stop::Done => 0,
        Stop::Frame => 1,
        Stop::Debugger => 2,
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn zx_run(s: &mut Session, cycles: u64) -> i32 {
    number(s.run(cycles))
}
/// Runs several on one network wire, together, for some seconds. `stops` gets what `zx_run` would say of each.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zx_run_together(s: *const *mut Session, count: usize, seconds: f64, stops: *mut i32) {
    let mut l: Vec<&mut Session> = unsafe { slice::from_raw_parts(s, count) }.iter().map(|p| unsafe { &mut **p }).collect();
    for (i, r) in sinclair_core::network::run(&mut l, seconds).into_iter().enumerate() {
        unsafe { *stops.add(i) = number(r) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn zx_now(s: &Session) -> u64 {
    s.c.now()
}
/// The CPU's clock, and how many of its clocks there are in a frame: they're the model's.
#[unsafe(no_mangle)]
pub extern "C" fn zx_hz(s: &Session) -> u64 {
    s.c.hz()
}
#[unsafe(no_mangle)]
pub extern "C" fn zx_frame_cycles(s: &Session) -> u64 {
    s.c.frame_cycles()
}

/// The picture: its size can change when the model does. `aspect` is how wide a pixel is for its height.
#[unsafe(no_mangle)]
pub extern "C" fn zx_frame(s: &Session, number: &mut u64, width: &mut usize, height: &mut usize, aspect: &mut f32) -> *const u32 {
    let p = s.c.picture();
    (*number, *width, *height, *aspect) = (p.number, p.width, p.height, p.aspect);
    p.pixels.as_ptr()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zx_audio(s: &mut Session, out: *mut i16, max: usize) -> usize {
    let o = &mut s.c.sound().output;
    let n = o.len().min(max) & !1;
    unsafe { std::ptr::copy_nonoverlapping(o.as_ptr(), out, n) };
    o.clear();
    n
}

/// How loud each channel's been since last asked, 0 to 1: three of the sound chip's, and the beeper.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zx_levels(s: &mut Session, out: *mut f32) {
    let l = std::mem::take(&mut s.c.sound().levels);
    unsafe { std::ptr::copy_nonoverlapping(l.as_ptr(), out, 4) };
}

/// Keys, joysticks and mouse: ZX_INPUT bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zx_input(s: &mut Session, rows: *const u8) {
    if let Ok(k) = unsafe { bytes(rows, INPUT) }.try_into() {
        s.input(k);
    }
}

/// Bits: 0 the tape's running, 1 it's recording, 2 and 3 the first two drives, 4 writing, 5 typing,
/// 6 a drive's motor, 7 a program's listening to the tape, 8 the network.
#[unsafe(no_mangle)]
pub extern "C" fn zx_lights(s: &mut Session) -> u32 {
    s.c.lights()
}
/// Waiting on something slow that nobody would mind hurrying.
#[unsafe(no_mangle)]
pub extern "C" fn zx_is_loading(s: &Session) -> bool {
    s.c.is_loading()
}

#[unsafe(no_mangle)]
pub extern "C" fn zx_drive_writes(s: &Session, drive: u32) -> u64 {
    s.c.drive_writes(drive as usize)
}
/// The file for what's in a drive, or null. Free it with zx_bytes_free.
#[unsafe(no_mangle)]
pub extern "C" fn zx_drive_image(s: &Session, drive: u32, length: &mut usize) -> *mut u8 {
    match s.c.drive_image(drive as usize) {
        Some(d) => give(d, length),
        None => std::ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn zx_printed(s: &mut Session) -> u64 {
    s.c.printer().total
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zx_command(s: *mut Session, name: *const c_char, arguments: *const c_char) -> *mut c_char {
    let (name, arguments) = unsafe { (word(name), word(arguments)) };
    let a: Value = serde_json::from_str(&arguments).unwrap_or(Value::Null);
    let r = match unsafe { s.as_mut() } {
        Some(s) => s.command(&name, &a),
        None => lone_command(&name, &a),
    };
    string(match r {
        Ok(v) => json!({"ok": v}).to_string(),
        Err(e) => json!({"error": e}).to_string(),
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zx_peek(s: &Session, address: u32, out: *mut u8, length: usize) {
    s.peek(address, unsafe { slice::from_raw_parts_mut(out, length) });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zx_poke(s: &mut Session, address: u32, data: *const u8, length: usize) -> bool {
    s.write(address, unsafe { bytes(data, length) })
}

fn give(v: Vec<u8>, length: &mut usize) -> *mut u8 {
    *length = v.len();
    Box::into_raw(v.into_boxed_slice()) as *mut u8
}

#[unsafe(no_mangle)]
pub extern "C" fn zx_save_state(s: &mut Session, length: &mut usize) -> *mut u8 {
    give(s.save_state(), length)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zx_bytes_free(p: *mut u8, length: usize) {
    if !p.is_null() {
        drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(p, length)) });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zx_load_state(s: &mut Session, data: *const u8, length: usize) -> *mut c_char {
    match s.load_state(unsafe { bytes(data, length) }) {
        Ok(()) => std::ptr::null_mut(),
        Err(e) => string(e),
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn zx_thumbnail(s: &Session, index: usize, out: *mut u32) -> u64 {
    match s.rewind.snapshots.get(index) {
        Some(p) => {
            unsafe { std::ptr::copy_nonoverlapping(p.thumbnail.as_ptr(), out, THUMB.0 * THUMB.1) };
            p.at
        }
        None => 0,
    }
}

/// The screen as text. Free it with zx_string_free.
#[unsafe(no_mangle)]
pub extern "C" fn zx_screen_text(s: &Session) -> *mut c_char {
    string(s.c.screen_text().join("\n"))
}
