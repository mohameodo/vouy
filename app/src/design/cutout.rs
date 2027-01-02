use std::path::{Path, PathBuf};

use super::model::DesignDocument;

#[cfg(vouy_preview)]
unsafe extern "C" {
    fn vouy_cutout(from: *const std::ffi::c_char, to: *const std::ffi::c_char) -> i32;
}

pub fn cut(src: &str) -> Result<String, String> {
    let from = PathBuf::from(src.strip_prefix("file://").unwrap_or(src));
    let bytes = std::fs::read(&from).map_err(|_| "This picture could not be opened")?;
    let pic = image::load_from_memory(&bytes).map_err(|_| "This picture could not be opened")?;
    let dir = DesignDocument::storage_dir().join("pictures");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let name: String = <sha2::Sha256 as sha2::Digest>::digest(&bytes).iter().take(10).map(|b| format!("{b:02x}")).collect();
    let to = dir.join(format!("{name}-cut.png"));
    if !to.exists() && !by_system(&from, &to)? {
        let done = by_edges(pic.to_rgba8()).ok_or("No clear subject was found in this picture")?;
        std::fs::write(&to, super::craft::encode(&done, image::ImageFormat::Png)?).map_err(|e| e.to_string())?;
    }
    Ok(to.to_string_lossy().into_owned())
}

#[cfg(vouy_preview)]
fn by_system(from: &Path, to: &Path) -> Result<bool, String> {
    use std::ffi::CString;
    let (Ok(a), Ok(b)) = (CString::new(from.to_string_lossy().as_bytes()), CString::new(to.to_string_lossy().as_bytes())) else { return Ok(false) };
    Ok(unsafe { vouy_cutout(a.as_ptr(), b.as_ptr()) } == 0)
}

#[cfg(not(vouy_preview))]
fn by_system(_: &Path, _: &Path) -> Result<bool, String> {
    Ok(false)
}

fn by_edges(mut pic: image::RgbaImage) -> Option<image::RgbaImage> {
    let (w, h) = (pic.width() as usize, pic.height() as usize);
    if w < 3 || h < 3 {
        return None;
    }
    let far = |a: &[u8; 4], b: &[f32; 3]| (0..3).map(|i| (a[i] as f32 - b[i]).powi(2)).sum::<f32>().sqrt();
    let edge: Vec<usize> = (0..w).flat_map(|x| [x, (h - 1) * w + x]).chain((0..h).flat_map(|y| [y * w, y * w + w - 1])).collect();
    let px: Vec<[u8; 4]> = pic.pixels().map(|p| p.0).collect();
    let middle: [f32; 3] = std::array::from_fn(|i| {
        let mut all: Vec<u8> = edge.iter().map(|&e| px[e][i]).collect();
        all.sort_unstable();
        all[all.len() / 2] as f32
    });
    let like = edge.iter().filter(|&&e| far(&px[e], &middle) < 42.0).count();
    if like * 10 < edge.len() * 6 {
        return None;
    }
    let mut out = vec![false; w * h];
    let mut next: Vec<usize> = edge.into_iter().filter(|&e| far(&px[e], &middle) < 42.0).collect();
    next.iter().for_each(|&e| out[e] = true);
    while let Some(at) = next.pop() {
        let (x, y) = (at % w, at / w);
        let here = [0, 1, 2].map(|i| px[at][i] as f32);
        for to in [(x > 0).then(|| at - 1), (x + 1 < w).then(|| at + 1), (y > 0).then(|| at - w), (y + 1 < h).then(|| at + w)].into_iter().flatten() {
            if !out[to] && far(&px[to], &middle) < 58.0 && far(&px[to], &here) < 26.0 {
                out[to] = true;
                next.push(to);
            }
        }
    }
    let gone = out.iter().filter(|o| **o).count();
    if gone * 50 < w * h || gone * 100 > w * h * 98 {
        return None;
    }
    for y in 0..h {
        for x in 0..w {
            let (mut n, mut all) = (0u32, 0u32);
            for yy in y.saturating_sub(1)..(y + 2).min(h) {
                for xx in x.saturating_sub(1)..(x + 2).min(w) {
                    all += 1;
                    n += !out[yy * w + xx] as u32;
                }
            }
            let keep = if out[y * w + x] { 0 } else { 255 * n / all };
            let p = pic.get_pixel_mut(x as u32, y as u32);
            p.0[3] = (p.0[3] as u32 * keep / 255) as u8;
        }
    }
    Some(pic)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_background_goes_and_the_subject_stays() {
        let pic = image::RgbaImage::from_fn(60, 60, |x, y| image::Rgba(if (x as i32 - 30).pow(2) + (y as i32 - 30).pow(2) < 200 { [200, 40, 30, 255] } else { [240, 240, (236 + y / 20) as u8, 255] }));
        let out = by_edges(pic).unwrap();
        assert_eq!(out.get_pixel(2, 2).0[3], 0);
        assert_eq!(out.get_pixel(30, 30).0[3], 255);
    }

    #[test]
    fn a_busy_picture_is_left_alone() {
        let pic = image::RgbaImage::from_fn(60, 60, |x, y| image::Rgba([(x * 37 % 255) as u8, (y * 91 % 255) as u8, (x * y % 255) as u8, 255]));
        assert!(by_edges(pic).is_none());
    }
}
