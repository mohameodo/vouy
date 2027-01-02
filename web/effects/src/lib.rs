#![allow(clippy::missing_safety_doc)]

#[path = "../../../app/src/design/pixels.rs"]
mod pixels;

use pixels::{Packed, Source};

struct Scene {
    look: Packed,
    raw: Vec<u8>,
    size: (usize, usize),
    scale: f32,
    source: Option<Source>,
    out: Vec<u8>,
}

#[unsafe(no_mangle)]
pub extern "C" fn a(len: usize) -> *mut u8 {
    Box::into_raw(vec![0u8; len].into_boxed_slice()).cast()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn o(at: *mut u8, len: usize) -> *mut Scene {
    let raw = unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(at, len)) };
    match Packed::open(&raw) {
        Some(look) => Box::into_raw(Box::new(Scene { look, raw: vec![], size: (0, 0), scale: 1.0, source: None, out: vec![] })),
        None => std::ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn p(s: *mut Scene, w: usize, h: usize, scale: f32) -> *mut u8 {
    let s = unsafe { &mut *s };
    (s.size, s.scale, s.source) = ((w, h), scale, None);
    s.raw = vec![0; w * h * 4];
    s.out = vec![0; w * h * 4];
    s.raw.as_mut_ptr()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn d(s: *mut Scene, time: f32) -> *const u8 {
    let s = unsafe { &mut *s };
    let (w, h) = s.size;
    let first = s.source.get_or_insert_with(|| Source::of(w, h, &s.raw, s.scale));
    let mut from: Option<Source> = None;
    for step in &s.look.steps {
        let src = from.as_ref().unwrap_or(first);
        let start = step.program.start((w as u32, h as u32), &step.values, time, s.scale);
        step.program.rows(src, &start, s.scale, 0, &mut s.out);
        if s.look.steps.len() > 1 {
            from = Some(Source::of(w, h, &s.out, s.scale));
        }
    }
    s.out.as_ptr()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn c(s: *mut Scene) {
    drop(unsafe { Box::from_raw(s) });
}
