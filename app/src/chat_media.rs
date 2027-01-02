use std::{collections::HashSet, path::{Path, PathBuf}, sync::{Arc, Mutex, OnceLock}};

use gpui::{AnyElement, App, IntoElement, RenderImage, RenderOnce, SharedString, Styled, Task, Window, div, prelude::*, px};

use crate::{markdown, theme::Theme};

static FAILED_URLS: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

fn is_failed_url(url: &str) -> bool {
    FAILED_URLS
        .get_or_init(|| Mutex::new(HashSet::new()))
        .lock()
        .map(|s| s.contains(url))
        .unwrap_or(false)
}

fn mark_failed_url(url: String) {
    if let Ok(mut set) = FAILED_URLS.get_or_init(|| Mutex::new(HashSet::new())).lock() {
        if set.len() >= 256 {
            set.clear();
        }
        set.insert(url);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind { Image, Video }

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Source { Local(PathBuf), Remote(String) }

fn classify(url: &str, explicit_image: bool, cwd: &Path) -> Option<(Kind, Source)> {
    let remote = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"));
    let (extension_path, source) = if let Some(rest) = remote {
        let head = rest.split(['/', '?', '#']).next()?;
        if head.is_empty() || head.contains('@') || url.contains(['\r', '\n', '\0']) { return None; }
        let path = rest.split(['?', '#']).next()?.split_once('/').map_or("", |(_, path)| path);
        (PathBuf::from(path), Source::Remote(url.to_string()))
    } else {
        let decoded = if url.starts_with("file://") {
            markdown::local_file_path(url)?
        } else {
            if url.starts_with("//") || url.contains("://") { return None; }
            markdown::decode_file_uri_path(url).unwrap_or_else(|| url.to_string())
        };
        let path = PathBuf::from(decoded);
        let full = if path.is_absolute() { path.clone() } else {
            if !cwd.is_absolute() || path.components().any(|c| matches!(c, std::path::Component::ParentDir | std::path::Component::Prefix(_))) { return None; }
            cwd.join(&path)
        };
        (path, Source::Local(full))
    };
    let extension = extension_path.extension().and_then(|s| s.to_str()).unwrap_or_default().to_ascii_lowercase();
    let kind = match extension.as_str() {
        "mp4" | "m4v" | "webm" | "ogv" | "mov" => Kind::Video,
        "png" | "jpg" | "jpeg" | "gif" | "webp" => Kind::Image,
        _ if explicit_image && matches!(source, Source::Remote(_)) => Kind::Image,
        _ => return None,
    };
    if let Source::Local(path) = &source {
        let meta = path.metadata().ok()?;
        if !meta.is_file() || meta.len() == 0 { return None; }
        if !extension_path.is_absolute() && !path.canonicalize().ok()?.starts_with(cwd.canonicalize().ok()?) { return None; }
    }
    Some((kind, source))
}

pub fn preview(url: &str, _label: &str, explicitly_image: bool, cwd: &Path, index: usize, theme: Theme) -> Option<AnyElement> {
    use std::hash::{Hash, Hasher};
    let (kind, source) = classify(url, explicitly_image, cwd)?;
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    source.hash(&mut hash);
    let key = SharedString::from(format!("reply-media-{index}-{:x}", hash.finish()));
    Some(MediaCard { kind, source, key, theme, max_w: 500., max_h: 360. }.into_any_element())
}

/// Renders a local video file as an inline player directly inside a chat message.
pub fn inline_video(path: PathBuf, key: SharedString, max_w: f32, max_h: f32, theme: Theme) -> AnyElement {
    MediaCard { kind: Kind::Video, source: Source::Local(path), key, theme, max_w, max_h }.into_any_element()
}

#[derive(IntoElement)]
struct MediaCard { kind: Kind, source: Source, key: SharedString, theme: Theme, max_w: f32, max_h: f32 }

#[derive(Default)]
struct MediaState {
    task: Option<Task<()>>,
    poster_task: Option<Task<()>>,
    poster: Option<PathBuf>,
    frame: Option<Arc<RenderImage>>,
    player: Option<crate::media_viewer::FramePlayer>,
    error: Option<&'static str>,
    #[cfg(all(target_os = "linux", not(vouy_preview)))]
    video_id: Option<i64>,
}

fn format_clock(frames: u64, fps: u64) -> String {
    let secs = frames / fps.max(1);
    format!("{}:{:02}", secs / 60, secs % 60)
}

impl RenderOnce for MediaCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { kind, source, key, theme, max_w, max_h } = self;
        let auto_source = source.clone();
        let state = window.use_keyed_state(key.clone(), cx, |_, cx| {
            cx.on_release(|state: &mut MediaState, cx| {
                state.player = None;
                state.task = None;
                state.poster_task = None;
                if let Some(frame) = state.frame.take() { cx.drop_image(frame, None); }
            }).detach();
            let mut st = MediaState::default();
            if kind == Kind::Image
                && let Source::Remote(ref url) = auto_source
            {
                if is_failed_url(url) {
                    st.error = Some("Image unavailable");
                } else {
                    let src = auto_source.clone();
                    let failed_key = url.clone();
                    st.task = Some(cx.spawn(async move |weak, cx| {
                        let frame = cx.background_executor().spawn(async move { fetch_image(src) }).await;
                        if frame.is_err() {
                            mark_failed_url(failed_key);
                        }
                        let _ = weak.update(cx, |s, cx| {
                            match frame {
                                Ok(frame) => s.frame = Some(frame),
                                Err(error) => s.error = Some(error),
                            }
                            s.task = None;
                            cx.notify();
                        });
                    }));
                }
            } else if kind == Kind::Video
                && let Source::Local(ref path) = auto_source
            {
                let (poster, build) = crate::media_viewer::poster(path);
                st.poster = poster;
                if build {
                    let p = path.clone();
                    st.poster_task = Some(cx.spawn(async move |weak, cx| {
                        let built = cx.background_executor().spawn(async move {
                            crate::media_viewer::build_poster(p.clone());
                            crate::media_viewer::poster(&p).0
                        }).await;
                        let _ = weak.update(cx, |s, cx| {
                            s.poster = built;
                            s.poster_task = None;
                            cx.notify();
                        });
                    }));
                }
            }
            st
        });

        let current = state.read(cx);
        let running = current.task.is_some();
        let frame = current.frame.clone();
        let poster = current.poster.clone();
        let error = current.error;
        let playing = current.player.as_ref().is_some_and(|p| p.playing);
        let ended = current.player.as_ref().is_some_and(|p| p.ended);
        let frames_shown = current.player.as_ref().map_or(0, |p| p.frames_shown);
        let local_image = match &source { Source::Local(p) if kind == Kind::Image => Some(p.clone()), _ => None };
        let has_ffmpeg = crate::media_viewer::ffmpeg().is_some();
        let qt_inline = cfg!(all(target_os = "linux", not(vouy_preview)));
        let inline_video = has_ffmpeg || qt_inline;
        let current_key = key.clone();

        let fit = |ar: f32| -> (f32, f32) {
            let ar = ar.clamp(0.42, 2.6);
            if ar >= max_w / max_h {
                (max_w, (max_w / ar).max(120.))
            } else {
                ((max_h * ar).max(120.), max_h)
            }
        };

        if let Some(path) = local_image {
            let (w, h) = fit(crate::media_viewer::aspect(&path));
            return div()
                .id(key)
                .w(px(w))
                .h(px(h))
                .rounded(px(16.))
                .overflow_hidden()
                .child(gpui::img(crate::pictures::file(path, w, h, crate::pictures::Fit::Cover)).size_full().object_fit(gpui::ObjectFit::Cover));
        }

        if kind == Kind::Video {
            let (w, h) = if let Some(ref f) = frame {
                let sz = f.size(0);
                let ar = if sz.height.0 > 0 { sz.width.0 as f32 / sz.height.0 as f32 } else { 16. / 9. };
                fit(ar)
            } else if let Some(ref p) = poster {
                fit(crate::media_viewer::aspect(p))
            } else {
                fit(16. / 9.)
            };
            let group = SharedString::from(format!("vid-{}", current_key));
            let loader = state.clone();
            let toggle_loader = state.clone();
            let play_source = source.clone();
            let toggle_source = source.clone();
            let ext_source = source.clone();
            let has_started = frame.is_some() || playing || ended;
            let elapsed = format_clock(frames_shown, crate::media_viewer::INLINE_FPS);

            let surface: gpui::AnyElement = if let Some(frame) = frame {
                let viewport = div()
                    .id("media-viewport")
                    .w(px(w))
                    .h(px(h))
                    .child(gpui::img(frame).size_full().object_fit(gpui::ObjectFit::Contain));
                #[cfg(all(target_os = "linux", not(vouy_preview)))]
                let viewport = if let Some(id) = current.video_id {
                    let bounds = std::rc::Rc::new(std::cell::Cell::new(gpui::Bounds::<gpui::Pixels>::default()));
                    let measured = bounds.clone();
                    viewport.relative().cursor_pointer()
                        .child(div().absolute().inset_0().child(gpui::canvas(move |bounds, _, _| measured.set(bounds), |_, _, _, _| {}).size_full()))
                        .on_mouse_down(gpui::MouseButton::Left, move |ev, _, _| {
                            let b = bounds.get();
                            let x = f32::from(ev.position.x - b.origin.x) / f32::from(b.size.width);
                            let y = f32::from(ev.position.y - b.origin.y) / f32::from(b.size.height);
                            if x.is_finite() && y.is_finite() { for phase in ["move", "down", "up"] {
                                crate::preview::input(id, serde_json::json!({"op": "mouse", "phase": phase, "button": "left", "x": x * 640., "y": y * 360.}));
                            } }
                        })
                } else { viewport };
                viewport.into_any_element()
            } else if let Some(p) = poster {
                gpui::img(crate::pictures::file(p, w, h, crate::pictures::Fit::Cover))
                    .w(px(w))
                    .h(px(h))
                    .object_fit(gpui::ObjectFit::Cover)
                    .into_any_element()
            } else {
                div().w(px(w)).h(px(h)).bg(gpui::hsla(0., 0., 0.08, 1.)).into_any_element()
            };

            return div()
                .id(key)
                .group(group.clone())
                .relative()
                .w(px(w))
                .h(px(h))
                .rounded(px(16.))
                .overflow_hidden()
                .bg(gpui::hsla(0., 0., 0.06, 1.))
                .cursor_pointer()
                .on_click(move |_, win, cx| {
                    if inline_video {
                        loader.update(cx, |s, cx| {
                            toggle_inline_video(s, &play_source, win, cx);
                            cx.notify();
                        });
                    } else {
                        open_source_external(&play_source, cx);
                    }
                })
                .child(surface)
                .when(!playing, |d| {
                    d.child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .size(px(44.))
                                    .rounded_full()
                                    .bg(gpui::hsla(0., 0., 0., 0.56))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(crate::ui::icon("play", 18., gpui::white())),
                            )
                            .when_some(error, |d, err| {
                                d.child(
                                    div()
                                        .px(px(10.))
                                        .py(px(4.))
                                        .rounded_full()
                                        .bg(gpui::hsla(0., 0., 0., 0.65))
                                        .text_size(px(11.5))
                                        .text_color(gpui::white())
                                        .child(err),
                                )
                            }),
                    )
                })
                .child(
                    div()
                        .absolute()
                        .left(px(10.))
                        .right(px(10.))
                        .bottom(px(10.))
                        .h(px(30.))
                        .px(px(8.))
                        .rounded_full()
                        .bg(gpui::hsla(0., 0., 0., 0.56))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .invisible()
                        .group_hover(group, |s| s.visible())
                        .child(
                            div()
                                .id(SharedString::from(format!("{}-pp", current_key)))
                                .size(px(22.))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(|s| s.bg(gpui::hsla(0., 0., 1., 0.16)))
                                .child(crate::ui::icon(if playing { "pause" } else { "play" }, 12., gpui::white()))
                                .on_click(move |_, win, cx| {
                                    cx.stop_propagation();
                                    if inline_video {
                                        toggle_loader.update(cx, |s, cx| {
                                            toggle_inline_video(s, &toggle_source, win, cx);
                                            cx.notify();
                                        });
                                    } else {
                                        open_source_external(&toggle_source, cx);
                                    }
                                }),
                        )
                        .when(has_started, |d| {
                            d.child(div().text_size(px(11.5)).text_color(gpui::white()).child(elapsed))
                        })
                        .child(div().flex_1())
                        .child(
                            div()
                                .id(SharedString::from(format!("{}-ext", current_key)))
                                .size(px(22.))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(|s| s.bg(gpui::hsla(0., 0., 1., 0.16)))
                                .child(crate::ui::icon("external", 12., gpui::white()))
                                .on_click(move |_, _, cx| {
                                    cx.stop_propagation();
                                    open_source_external(&ext_source, cx);
                                }),
                        ),
                );
        }

        if let Some(frame) = frame {
            let sz = frame.size(0);
            let ar = if sz.height.0 > 0 { sz.width.0 as f32 / sz.height.0 as f32 } else { 16. / 9. };
            let (w, h) = fit(ar);
            return div()
                .id(key)
                .w(px(w))
                .h(px(h))
                .rounded(px(16.))
                .overflow_hidden()
                .child(gpui::img(frame).size_full().object_fit(gpui::ObjectFit::Cover));
        }

        let status = error.or(running.then_some("Loading image…")).unwrap_or("Image unavailable");
        div()
            .id(SharedString::from(format!("{}-status", current_key)))
            .py(px(4.))
            .text_size(px(12.))
            .text_color(theme.muted)
            .child(status)
    }
}

fn open_source_external(source: &Source, cx: &mut App) {
    match source {
        Source::Local(path) => crate::media_viewer::open_external(path),
        Source::Remote(url) => cx.open_url(url),
    }
}

fn toggle_inline_video(state: &mut MediaState, source: &Source, window: &Window, cx: &mut gpui::Context<MediaState>) {
    if let Some(p) = state.player.as_mut() {
        if !p.ended && !p.failed {
            p.playing = !p.playing;
            return;
        }
    }
    state.error = None;
    start_video(state, source, window, cx);
}

fn render_image(mut rgba: image::RgbaImage) -> Arc<RenderImage> {
    for pixel in rgba.pixels_mut() { pixel.0.swap(0, 2); }
    Arc::new(RenderImage::new([image::Frame::new(rgba)]))
}

fn fetch_image(source: Source) -> Result<Arc<RenderImage>, &'static str> {
    let Source::Remote(url) = source else { return Err("Image unavailable"); };
    const MAX_BYTES: usize = 12 * 1024 * 1024;
    let download = crate::engine::silent_cmd("curl")
        .args(["-q", "--globoff", "-fsSL", "--max-redirs", "4", "--max-time", "20", "--max-filesize", "12582912",
            "--proto", "=http,https", "--proto-redir", "=http,https", "--", &url])
        .output().map_err(|_| "Could not load image")?;
    if !download.status.success() || download.stdout.is_empty() { return Err("Image unavailable"); }
    if download.stdout.len() > MAX_BYTES { return Err("Image too large (12 MB limit)"); }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(download.stdout)).with_guessed_format().map_err(|_| "Invalid image")?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(80 * 1024 * 1024);
    reader.limits(limits);
    let img = reader.decode().map_err(|_| "Unsupported or oversized image")?;
    Ok(render_image(img.thumbnail(1120, 520).into_rgba8()))
}

fn start_video(state: &mut MediaState, source: &Source, window: &Window, cx: &mut gpui::Context<MediaState>) {
    let input = match source {
        Source::Local(path) => path.to_string_lossy().to_string(),
        Source::Remote(url) => url.clone(),
    };
    if let Some(mut player) = crate::media_viewer::FramePlayer::start_sized(
        &input,
        crate::media_viewer::INLINE_W,
        crate::media_viewer::INLINE_H,
        crate::media_viewer::INLINE_FPS,
    ) {
        if let Some(rx) = player.rx.take() {
            let period = std::time::Duration::from_millis(1000 / crate::media_viewer::INLINE_FPS);
            state.player = Some(player);
            state.task = Some(cx.spawn_in(window, async move |weak, cx| {
                loop {
                    cx.background_executor().timer(period).await;
                    let playing = cx.update(|_, cx| weak.update(cx, |s, _| s.player.as_ref().map(|p| p.playing)));
                    match playing {
                        Ok(Ok(Some(true))) => {}
                        Ok(Ok(Some(false))) => continue,
                        _ => return,
                    }
                    let next = match rx.try_recv() {
                        Ok(buf) => Some(buf),
                        Err(std::sync::mpsc::TryRecvError::Empty) => continue,
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => None,
                    };
                    let ended = next.is_none();
                    let image = next.and_then(|buf| {
                        crate::media_viewer::frame_image_sized(buf, crate::media_viewer::INLINE_W, crate::media_viewer::INLINE_H)
                    });
                    let alive = cx.update(|window, cx| weak.update(cx, |s, cx| {
                        let Some(p) = s.player.as_mut() else { return false };
                        if ended {
                            p.ended = true;
                            p.playing = false;
                            p.failed = p.frames_shown == 0;
                            if p.failed {
                                s.error = Some("Video unavailable. Open externally to play.");
                            }
                            s.task = None;
                        } else if let Some(image) = image {
                            if let Some(old) = s.frame.replace(image) {
                                cx.drop_image(old, Some(window));
                            }
                            p.frames_shown += 1;
                        }
                        cx.notify();
                        !ended
                    }));
                    if !matches!(alive, Ok(Ok(true))) {
                        return;
                    }
                }
            }));
            return;
        }
    }
    #[cfg(all(target_os = "linux", not(vouy_preview)))]
    {
        use crate::preview;
        let Some(id) = preview::create_video() else {
            state.error = Some("Install ffmpeg to play videos inline.");
            return;
        };
        struct Player(i64);
        impl Drop for Player { fn drop(&mut self) { preview::destroy(self.0); } }
        let player = Player(id);
        let url = match source { Source::Local(path) => crate::app::local_file_uri(path), Source::Remote(url) => url.clone() };
        preview::sync_frame(id, Some(window), Some(gpui::Bounds::new(gpui::point(px(0.), px(0.)), gpui::size(px(640.), px(360.)))), true);
        preview::load_video(id, &url);
        state.video_id = Some(id);
        state.task = Some(cx.spawn_in(window, async move |weak, cx| {
            let _player = player;
            let mut version = 0;
            let start = std::time::Instant::now();
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(16)).await;
                let next = preview::frame_version(id);
                if next == 0 && (version != 0 || start.elapsed().as_secs() >= 8) { break; }
                if next == version { continue; }
                let Some(frame) = preview::live_image(id) else { continue };
                version = next;
                if !cx.update(|window, cx| weak.update(cx, |s, cx| {
                    if let Some(old) = s.frame.replace(frame) { cx.drop_image(old, Some(window)); }
                    cx.notify();
                }).is_ok()).unwrap_or(false) { return; }
            }
            let _ = cx.update(|window, cx| weak.update(cx, |s, cx| {
                s.video_id = None;
                if let Some(frame) = s.frame.take() { cx.drop_image(frame, Some(window)); }
                s.error = Some("The inline player stopped. Try opening the video externally.");
                s.task = None;
                cx.notify();
            }));
        }));
        return;
    }
    #[cfg(not(all(target_os = "linux", not(vouy_preview))))]
    {
        let _ = (window, cx);
        state.error = Some("Install ffmpeg to play videos inline.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_direct_media_without_promoting_web_pages() {
        let root = Path::new("/");
        assert_eq!(classify("https://example.com/a.WEBM?token=abc#start", false, root).unwrap().0, Kind::Video);
        assert_eq!(classify("https://example.com/a.png?size=full", false, root).unwrap().0, Kind::Image);
        assert!(classify("https://example.com/watch?v=abc.mp4", false, root).is_none());
        assert!(classify("https://example.com/generated?id=7", true, root).is_some());
        assert!(classify("file://other/a.png", true, root).is_none());
        assert!(classify("https://example.com.png", false, root).is_none());
    }

    #[test]
    fn resolves_workspace_media_and_rejects_traversal() {
        let root = std::env::temp_dir().join(format!("vouy-media-tests-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("test image.png");
        std::fs::write(&file, b"fixture").unwrap();
        assert_eq!(classify("test%20image.png", false, &root), Some((Kind::Image, Source::Local(file))));
        assert!(classify("../outside.png", false, &root).is_none());
        assert!(classify("missing.webm", false, &root).is_none());
        std::fs::remove_dir_all(root).unwrap();
    }
}
