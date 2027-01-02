
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::time::Instant;

use gpui::{App, Bounds, Corners, Pixels, RenderImage, Window, px, size};

use super::canvas::Viewport;
use super::model::{DesignDocument, DesignNode, NodeKind, Rect2};
use super::{craft, export, kit, looks};

struct Snap {
    key: u64,
    shown: Option<(Arc<RenderImage>, Rect2)>,
    busy: bool,
    used: Instant,
    rev: (u64, u32),
    size: [f32; 2],
}

thread_local!(static SNAPS: RefCell<HashMap<String, Snap>> = Default::default());

const MOST_BYTES: u64 = 160 << 20;

fn slim(all: &mut HashMap<String, Snap>, now: Instant) {
    let weight = |s: &Snap| s.shown.as_ref().map_or(0, |(i, _)| { let z = i.size(0); z.width.0 as u64 * z.height.0 as u64 * 4 });
    if all.len() > 64 || all.values().map(weight).sum::<u64>() > MOST_BYTES {
        all.retain(|_, s| s.busy || now.duration_since(s.used).as_secs() < 3);
    }
}

pub fn needed(n: &DesignNode) -> bool {
    n.blur > 0.1 || (n.more.radial && n.gradient.is_some()) || (n.rotation.abs() > 0.1 && matches!(n.kind, NodeKind::Text | NodeKind::Image))
}

pub fn paint(n: &DesignNode, world: Rect2, opacity: f32, vp: Viewport, area: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let pic = match (&n.image_src, n.kind) {
        (Some(src), NodeKind::Image) => match super::canvas::load(src, window, cx) {
            Some(p) => Some(p),
            None => return,
        },
        _ => None,
    };
    let (svg, seen) = export::svg_alone(n, (opacity * 20.0).round() / 20.0);
    let scale = 2f32.powf(((vp.zoom * window.scale_factor()).log2() * 2.0).ceil() / 2.0).clamp(0.1, 8.0);
    let mut hash = std::hash::DefaultHasher::new();
    (&svg, scale.to_bits()).hash(&mut hash);
    let key = hash.finish();
    let now = Instant::now();
    let (shown, start) = SNAPS.with_borrow_mut(|all| {
        slim(all, now);
        let s = all.entry(n.id.clone()).or_insert(Snap { key: 0, shown: None, busy: false, used: now, rev: (0, 0), size: [1.0; 2] });
        s.used = now;
        let start = s.key != key && !s.busy;
        s.busy |= start;
        (s.shown.clone(), start)
    });
    if let Some((img, b)) = shown {
        let mid = world.center();
        let at = vp.world_to_screen(area, [mid[0] + b.x, mid[1] + b.y]);
        let to = Bounds::new(at, size(px(b.w * vp.zoom), px(b.h * vp.zoom)));
        let _ = window.paint_image(to, to, Corners::default(), img, 0, false);
    }
    if !start {
        return;
    }
    let (id, src) = (n.id.clone(), n.image_src.clone());
    let job = cx.background_executor().spawn(async move {
        let svg = match (pic.as_deref().and_then(as_png), src) {
            (Some(png), Some(src)) => export::put_picture(&svg, &src, "png", &png),
            _ => svg,
        };
        craft::draw(&svg, scale, 2400.0).ok().map(|p| rimmed(&p, seen))
    });
    cx.spawn(async move |cx| {
        let img = job.await;
        let _ = cx.update(|cx| {
            let old = SNAPS.with_borrow_mut(|all| {
                let s = all.get_mut(&id)?;
                (s.key, s.busy) = (key, false);
                std::mem::replace(&mut s.shown, img)
            });
            if let Some((old, _)) = old {
                cx.drop_image(old, None);
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

fn rimmed(pic: &image::RgbaImage, b: Rect2) -> (Arc<RenderImage>, Rect2) {
    let (w, h) = pic.dimensions();
    let mut out = image::RgbaImage::from_fn(w + 2, h + 2, |x, y| {
        let mut p = *pic.get_pixel(x.saturating_sub(1).min(w - 1), y.saturating_sub(1).min(h - 1));
        if x == 0 || y == 0 || x > w || y > h {
            p.0[3] = 0;
        }
        p
    });
    let hard = out.clone();
    for (x, y, p) in out.enumerate_pixels_mut().filter(|(.., p)| p.0[3] < 64) {
        let (mut sum, mut all) = ([0u32; 3], 0u32);
        for (i, j) in (y.saturating_sub(1)..(y + 2).min(h + 2)).flat_map(|j| (x.saturating_sub(1)..(x + 2).min(w + 2)).map(move |i| (i, j))) {
            let q = hard.get_pixel(i, j).0;
            all += q[3] as u32;
            (0..3).for_each(|k| sum[k] += q[k] as u32 * q[3] as u32);
        }
        if all > 0 {
            (0..3).for_each(|k| p.0[k] = (sum[k] / all) as u8);
        }
    }
    let (kx, ky) = (b.w / w as f32, b.h / h as f32);
    (kit::on_screen(&mut out), Rect2 { x: b.x - kx, y: b.y - ky, w: b.w + kx * 2.0, h: b.h + ky * 2.0 })
}

fn as_png(img: &RenderImage) -> Option<Vec<u8>> {
    craft::encode(&as_picture(img)?, image::ImageFormat::Png).ok()
}

#[allow(clippy::too_many_arguments)]
pub fn paint_look(doc: &DesignDocument, n: &DesignNode, world: Rect2, opacity: f32, vp: Viewport, area: Bounds<Pixels>, moving: Option<f32>, window: &mut Window, cx: &mut App) {
    let live = moving.filter(|_| n.more.looks.iter().any(|l| l.live && !l.off) || n.more.form.is_some_and(|f| f.spin != 0.0));
    let scale = 2f32.powf(((vp.zoom * window.scale_factor()).log2() * 2.0).ceil() / 2.0).clamp(0.1, 4.0);
    let scale = if live.is_none() && n.w * n.h < 300_000.0 { scale.max((scale * 2.0).min(2.0)) } else { scale };
    let quick = n.more.form.is_some() && super::solid::QUICK.load(std::sync::atomic::Ordering::Relaxed);
    let beat = if quick { u32::MAX } else { live.map_or(0, |t| (t * if n.more.form.is_some() { 30.0 } else { 15.0 }) as u32) };
    let (rev, now, name) = ((doc.rev(), beat), Instant::now(), format!("{}/{}", doc.id, n.id));
    let (shown, natural, look) = SNAPS.with_borrow_mut(|all| {
        slim(all, now);
        let s = all.entry(name.clone()).or_insert(Snap { key: 0, shown: None, busy: false, used: now, rev: (0, 0), size: [1.0; 2] });
        s.used = now;
        let fresh = (s.rev != rev || s.key == 0) && !s.busy && (live.is_some() || moving.is_none() || s.shown.is_none());
        (s.shown.clone(), s.size, fresh)
    });
    if let Some((img, b)) = shown {
        let (kx, ky) = (world.w / natural[0].max(0.1), world.h / natural[1].max(0.1));
        let at = vp.world_to_screen(area, [world.x + b.x * kx, world.y + b.y * ky]);
        let to = Bounds::new(at, size(px(b.w * kx * vp.zoom), px(b.h * ky * vp.zoom)));
        if n.rotation.abs() > 0.1 || opacity < 0.99 {
            turned(&img, to, n.rotation, opacity, window);
        } else {
            let _ = window.paint_image(to, to, Corners::default(), img, 0, false);
        }
    }
    if live.is_some() {
        window.request_animation_frame();
    }
    if !look {
        return;
    }
    let Some(mut alone) = looks::alone(doc, &n.id) else { return };
    let mut back = looks::wants_behind(doc, n).then(|| looks::behind(doc, &n.id)).flatten();
    let mut hash = std::hash::DefaultHasher::new();
    (serde_json::to_string(&alone.nodes).unwrap_or_default(), serde_json::to_string(&alone.effects).unwrap_or_default(), scale.to_bits(), beat, back.as_ref().map(|b| serde_json::to_string(&b.doc.nodes).unwrap_or_default())).hash(&mut hash);
    let key = hash.finish().max(1);
    let done = SNAPS.with_borrow_mut(|all| {
        let Some(s) = all.get_mut(&name) else { return true };
        s.rev = rev;
        s.busy = s.key != key;
        !s.busy
    });
    if done {
        return;
    }
    let mut came = vec![];
    for src in alone.nodes.iter().chain(back.iter().flat_map(|b| &b.doc.nodes)).filter_map(|n| n.image_src.clone()).filter(|s| s.starts_with("http")) {
        match super::canvas::load(&src, window, cx) {
            Some(p) => came.push((src, p)),
            None => {
                SNAPS.with_borrow_mut(|all| all.get_mut(&name).map(|s| (s.busy, s.key, s.rev) = (false, 0, (0, 0))));
                return;
            }
        }
    }
    let natural = [n.w, n.h];
    let time = live.unwrap_or(0.0);
    let job = cx.background_executor().spawn(async move {
        for (src, pic) in came {
            let Some(path) = as_picture(&pic).and_then(|p| looks::keep_baked(&p)) else { continue };
            alone.nodes.iter_mut().chain(back.iter_mut().flat_map(|b| &mut b.doc.nodes)).filter(|n| n.image_src.as_ref() == Some(&src)).for_each(|n| n.image_src = Some(path.clone()));
        }
        looks::paint(alone, back, scale, if quick || live.is_some() { 560.0 } else { 1800.0 }, time).ok().map(|(p, b)| rimmed(&p, b))
    });
    cx.spawn(async move |cx| {
        let made = job.await;
        let _ = cx.update(|cx| {
            let old = SNAPS.with_borrow_mut(|all| {
                let s = all.get_mut(&name)?;
                (s.key, s.busy, s.size) = (key, false, natural);
                std::mem::replace(&mut s.shown, made)
            });
            if let Some((old, _)) = old {
                cx.drop_image(old, None);
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

fn turned(img: &Arc<RenderImage>, to: Bounds<Pixels>, turn: f32, opacity: f32, window: &mut Window) {
    type Turned = HashMap<(gpui::ImageId, i32, u8), Arc<RenderImage>>;
    thread_local!(static TURNED: RefCell<Turned> = Default::default());
    let key = (img.id, (turn * 10.0) as i32, (opacity * 16.0).round() as u8);
    let (sin, cos) = turn.to_radians().sin_cos();
    let now = TURNED.with_borrow_mut(|all| {
        if all.len() > 48 {
            all.clear();
        }
        if !all.contains_key(&key)
            && let Some(mut pic) = as_raw(img)
        {
            if turn.abs() > 0.1 {
                let (w, h) = (pic.width() as f32, pic.height() as f32);
                let (nw, nh) = ((w * cos.abs() + h * sin.abs()).ceil(), (w * sin.abs() + h * cos.abs()).ceil());
                pic = image::RgbaImage::from_fn(nw as u32, nh as u32, |x, y| {
                    let (dx, dy) = (x as f32 + 0.5 - nw * 0.5, y as f32 + 0.5 - nh * 0.5);
                    let (sx, sy) = (dx * cos + dy * sin + w * 0.5 - 0.5, dy * cos - dx * sin + h * 0.5 - 0.5);
                    image::imageops::interpolate_bilinear(&pic, sx, sy).unwrap_or(image::Rgba([0; 4]))
                });
            }
            if key.2 < 16 {
                pic.pixels_mut().for_each(|p| p.0[3] = (p.0[3] as u16 * key.2 as u16 / 16) as u8);
            }
            all.insert(key, Arc::new(RenderImage::new([image::Frame::new(pic)])));
        }
        all.get(&key).cloned()
    });
    let Some(now) = now else { return };
    let (w, h) = (f32::from(to.size.width), f32::from(to.size.height));
    let (nw, nh) = (px(w * cos.abs() + h * sin.abs()), px(w * sin.abs() + h * cos.abs()));
    let b = Bounds::new(to.center() - gpui::point(nw * 0.5, nh * 0.5), size(nw, nh));
    let _ = window.paint_image(b, b, Corners::default(), now, 0, false);
}

fn as_raw(img: &RenderImage) -> Option<image::RgbaImage> {
    let s = img.size(0);
    image::RgbaImage::from_raw(s.width.0 as u32, s.height.0 as u32, img.as_bytes(0)?.to_vec())
}

fn as_picture(img: &RenderImage) -> Option<image::RgbaImage> {
    let mut pic = as_raw(img)?;
    pic.pixels_mut().for_each(|p| p.0.swap(0, 2));
    Some(pic)
}
