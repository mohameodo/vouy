use std::time::Duration;

use gpui::{Context, Window};

use crate::app::VouyApp;

pub(crate) fn watch(window: &mut Window, cx: &mut Context<VouyApp>) {
    settle(Duration::from_secs(8), cx);
    cx.observe_window_activation(window, |app, window, cx| {
        app.resting = (!window.is_window_active()).then(|| rest(cx));
    })
    .detach();
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub(crate) fn keep_small() {
    unsafe extern "C" {
        fn mallopt(what: i32, value: i32) -> i32;
    }
    const TRIM_THRESHOLD: i32 = -1;
    const MMAP_THRESHOLD: i32 = -3;
    const ARENA_MAX: i32 = -8;
    unsafe {
        mallopt(ARENA_MAX, 2);
        mallopt(MMAP_THRESHOLD, 128 * 1024);
        mallopt(TRIM_THRESHOLD, 256 * 1024);
    }
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
pub(crate) fn keep_small() {}

fn settle(after: Duration, cx: &mut Context<VouyApp>) {
    let pool = cx.background_executor().clone();
    cx.background_executor()
        .spawn(async move {
            pool.timer(after).await;
            give_back_free();
        })
        .detach();
}

fn rest(cx: &mut Context<VouyApp>) -> gpui::Task<()> {
    let pool = cx.background_executor().clone();
    cx.background_executor().spawn(async move {
        let mut wait = Duration::from_secs(20);
        loop {
            pool.timer(wait).await;
            give_back_free();
            wait = Duration::from_secs(600);
        }
    })
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn give_back_free() {
    unsafe extern "C" {
        fn malloc_trim(pad: usize) -> i32;
    }
    unsafe { malloc_trim(0) };
}

#[cfg(target_os = "macos")]
fn give_back_free() {
    unsafe extern "C" {
        fn malloc_zone_pressure_relief(zone: *mut std::ffi::c_void, goal: usize) -> usize;
    }
    unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
}

#[cfg(windows)]
fn give_back_free() {
    #[repr(C)]
    struct Optimize {
        version: u32,
        flags: u32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn HeapSetInformation(
            heap: *mut std::ffi::c_void,
            class: i32,
            info: *const Optimize,
            len: usize,
        ) -> i32;
    }
    const OPTIMIZE_RESOURCES: i32 = 3;
    let how = Optimize {
        version: 1,
        flags: 0,
    };
    unsafe {
        HeapSetInformation(
            std::ptr::null_mut(),
            OPTIMIZE_RESOURCES,
            &how,
            size_of::<Optimize>(),
        )
    };
}

#[cfg(not(any(
    all(target_os = "linux", target_env = "gnu"),
    target_os = "macos",
    windows
)))]
fn give_back_free() {}
