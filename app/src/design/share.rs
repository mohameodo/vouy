
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use gpui::{AnyElement, ClipboardEntry, ClipboardItem, Context, Image, ImageFormat, SharedString, div, prelude::*, px};
use serde_json::json;

use super::model::{DesignDocument, NodeKind};
use super::{DesignWorkspace, craft, export, figma};
use crate::app::VouyApp;
use crate::i18n::tr;
use crate::theme::Theme;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Format {
    Png(u8),
    Jpg,
    Webp,
    Pdf,
    Svg,
    Html,
    Site,
    React,
    Xml,
    Json,
}

impl Format {
    fn ending(self) -> &'static str {
        match self {
            Format::Png(_) => "png",
            Format::Jpg => "jpg",
            Format::Webp => "webp",
            Format::Pdf => "pdf",
            Format::Svg => "svg",
            Format::Html | Format::Site => "html",
            Format::React => "tsx",
            Format::Xml => "xml",
            Format::Json => "json",
        }
    }
}

pub fn render(doc: &DesignDocument, id: Option<&str>, format: Format) -> Result<Vec<u8>, String> {
    let moving = if matches!(format, Format::Html | Format::Site) { super::looks::moving(doc, 2.0) } else { vec![] };
    let baked = (!matches!(format, Format::Json | Format::Xml)).then(|| super::looks::bake(doc, 2.0, 0.0));
    let doc = baked.as_ref().unwrap_or(doc);
    let still = |scale: f32| craft::picture(doc, id, scale, 8192.0);
    Ok(match format {
        Format::Png(n) => craft::encode(&still(n as f32)?, image::ImageFormat::Png)?,
        Format::Jpg => craft::encode(&still(2.0)?, image::ImageFormat::Jpeg)?,
        Format::Webp => craft::encode(&still(2.0)?, image::ImageFormat::WebP)?,
        Format::Pdf => {
            let mut frames: Vec<&str> = match id {
                Some(id) => vec![id],
                None => doc.root_ids.iter().filter(|i| doc.node(i).is_some_and(|n| n.kind == NodeKind::Frame && n.visible)).map(String::as_str).collect(),
            };
            frames.sort_by(|a, b| doc.node(a).map_or(0.0, |n| n.x).total_cmp(&doc.node(b).map_or(0.0, |n| n.x)));
            let page = |id: Option<&str>| -> Result<(image::RgbaImage, f32, f32), String> {
                let img = craft::picture(doc, id, 2.0, 4096.0)?;
                let (w, h) = match id.and_then(|i| doc.node(i)) {
                    Some(n) => (n.w, n.h),
                    None => doc.content_bounds().map_or((img.width() as f32 / 2.0, img.height() as f32 / 2.0), |b| (b.w, b.h)),
                };
                Ok((img, w, h))
            };
            let pages = if frames.is_empty() { vec![page(None)?] } else { frames.into_iter().map(|f| page(Some(f))).collect::<Result<_, _>>()? };
            craft::pdf(&pages)?
        }
        Format::Svg => export::to_svg_whole(doc, id).into_bytes(),
        Format::Html => export::with_pictures(alive(export::to_html_css(doc, id), &moving), doc).into_bytes(),
        Format::Site => export::with_pictures(alive(export::to_prototype(doc), &moving), doc).into_bytes(),
        Format::React => export::to_framer_motion_tsx(doc, id).into_bytes(),
        Format::Xml => export::to_xml(doc, id).into_bytes(),
        Format::Json => serde_json::to_vec_pretty(&doc.light()).map_err(|e| e.to_string())?,
    })
}

fn alive(mut page: String, all: &[super::looks::Moving]) -> String {
    use base64::Engine as _;
    let code = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
    let mut any = false;
    for m in all {
        let src = format!("src=\"{}\"", m.still);
        if page.contains(&src) {
            any = true;
            page = page.replace(&src, &format!("{src} data-vouy=\"{}\" data-wide=\"{}\" data-from=\"data:image/png;base64,{}\"", code(&m.look), m.wide, code(&m.base)));
        }
    }
    if any {
        let run = include_str!("../../../web/effects/index.js").replace("export async function", "async function");
        let script = format!("<script type=\"module\">\n{run}\nstart(bytes(\"{}\"));\n</script>\n</body>", code(include_bytes!("../../../web/effects/dist/effects.wasm")));
        page = page.replacen("</body>", &script, 1);
    }
    page
}

fn only(doc: &DesignDocument, ids: &HashSet<String>) -> Option<(DesignDocument, String)> {
    let raw = doc.copy_selected_json(ids)?;
    let mut alone = DesignDocument::empty("Copy");
    alone.paste_nodes_json(&raw, None, 0.0, 0.0).ok()?;
    Some((alone, raw))
}

fn pictures_dir() -> PathBuf {
    DesignDocument::storage_dir().join("images")
}

pub(super) fn keep_picture(bytes: &[u8], ending: &str) -> Result<PathBuf, String> {
    use sha2::Digest;
    let name: String = sha2::Sha256::digest(bytes).iter().take(10).map(|b| format!("{b:02x}")).collect();
    let dir = pictures_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("{name}.{ending}"));
    if !path.exists() {
        std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    }
    Ok(path)
}

const NATIVE_PICTURES: [&str; 5] = ["png", "jpg", "jpeg", "webp", "gif"];
const PICTURES: [&str; 18] = [
    "png", "jpg", "jpeg", "webp", "gif", "heic", "heif", "avif", "tiff", "tif", "bmp", "ico", "jfif", "jp2", "jxl", "psd", "tga", "icns",
];

fn normalize_picture(path: &Path) -> PathBuf {
    let ext = ending(path);
    if NATIVE_PICTURES.contains(&ext.as_str()) {
        return path.to_path_buf();
    }
    let dir = pictures_dir();
    let _ = std::fs::create_dir_all(&dir);
    let stem = path.file_stem().map(|s| s.to_string_lossy()).unwrap_or_default();
    let meta = std::fs::metadata(path).ok();
    let stamp = meta.and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    let safe: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).take(32).collect();
    let out = dir.join(format!("{safe}-{stamp}.png"));
    if out.exists() {
        return out;
    }
    if let Ok(img) = image::open(path) && img.save_with_format(&out, image::ImageFormat::Png).is_ok() {
        return out;
    }
    #[cfg(target_os = "macos")]
    {
        let ok = crate::engine::silent_cmd("sips")
            .args(["-s", "format", "png", &path.display().to_string(), "--out", &out.display().to_string()])
            .output()
            .is_ok_and(|o| o.status.success() && out.exists());
        if ok {
            return out;
        }
    }
    path.to_path_buf()
}

fn clipboard_finder_files() -> Vec<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let script = r#"use framework "AppKit"
set pb to current application's NSPasteboard's generalPasteboard()
set urls to pb's readObjectsForClasses:{current application's NSURL} options:(missing value)
if urls is missing value then return ""
set out to ""
repeat with u in urls
    if (u's isFileURL()) as boolean then
        set out to out & (u's |path|() as text) & linefeed
    end if
end repeat
return out"#;
        if let Ok(out) = crate::engine::silent_cmd("osascript").args(["-e", script]).output()
            && out.status.success()
        {
            return String::from_utf8_lossy(&out.stdout)
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(PathBuf::from)
                .filter(|p| p.is_file())
                .collect();
        }
    }
    vec![]
}

fn paths_from_text(text: &str) -> Vec<PathBuf> {
    let paths: Vec<PathBuf> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| l.trim_matches('"').trim_matches('\''))
        .map(|l| l.strip_prefix("file://").unwrap_or(l).replace("%20", " "))
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .collect();
    paths
}

fn ending(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

impl DesignWorkspace {
    pub(super) fn export_scope(&self) -> Option<String> {
        self.single_selected()
    }

    pub(super) fn export_as(&mut self, format: Format, cx: &mut Context<Self>) {
        if self.doc.nodes.is_empty() {
            return self.set_status(tr("There is nothing to export yet"), cx);
        }
        let scope = self.export_scope().filter(|_| !matches!(format, Format::Json | Format::Site));
        let doc = self.doc.light();
        let name = scope.as_deref().and_then(|id| doc.node(id)).map_or(&doc.name, |n| &n.name);
        let times = if let Format::Png(n @ 2..) = format { format!("@{n}x") } else { String::new() };
        let file = format!("{}{times}.{}", name.replace(['/', '\\', ':'], "-"), format.ending());
        let dir = dirs::download_dir().or_else(dirs::home_dir).unwrap_or_default();
        let ask = cx.prompt_for_new_path(&dir, Some(&file));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = ask.await else { return };
            let done = cx
                .background_executor()
                .spawn(async move { render(&doc, scope.as_deref(), format).and_then(|b| std::fs::write(&path, b).map_err(|e| e.to_string())).map(|_| path) })
                .await;
            let _ = this.update(cx, |this, cx| {
                let said = match done {
                    Ok(p) => crate::tf!("Saved {file}", file = p.file_name().unwrap_or_default().to_string_lossy()),
                    Err(e) => crate::tf!("Could not save: {error}", error = e),
                };
                this.set_status(said, cx);
            });
        })
        .detach();
    }

    pub(super) fn open_in_browser(&mut self, cx: &mut Context<Self>) {
        let doc = self.doc.light();
        if figma::slide_frame_ids(&doc).is_empty() {
            return self.set_status(tr("Add a frame to present"), cx);
        }
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_executor()
                .spawn(async move {
                    let dir = DesignDocument::storage_dir().join("preview");
                    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                    let path = dir.join("index.html");
                    render(&doc, None, Format::Site).and_then(|b| std::fs::write(&path, b).map_err(|e| e.to_string())).map(|_| path)
                })
                .await;
            let _ = this.update(cx, |this, cx| match done {
                Ok(path) => cx.open_with_system(&path),
                Err(e) => this.set_status(crate::tf!("Could not save: {error}", error = e), cx),
            });
        })
        .detach();
    }

    pub(super) fn choose_picture(&mut self, cx: &mut Context<Self>) {
        let one = self.single_selected().is_some_and(|i| self.doc.node(&i).is_some_and(|n| n.kind == NodeKind::Image));
        let ask = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: !one, prompt: None });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = ask.await {
                let _ = this.update(cx, |this, cx| this.place_files(&paths, None, cx));
            }
        })
        .detach();
    }

    pub(super) fn copy_picture(&mut self, cx: &mut Context<Self>) {
        let Some((doc, _)) = only(&self.doc, &self.selected).or_else(|| Some((self.doc.light(), String::new()))).filter(|d| !d.0.nodes.is_empty()) else {
            return self.set_status(tr("There is nothing to copy yet"), cx);
        };
        cx.spawn(async move |this, cx| {
            let done = cx.background_executor().spawn(async move { render(&doc, None, Format::Png(2)) }).await;
            let _ = this.update(cx, |this, cx| match done {
                Ok(png) => {
                    cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, png)));
                    this.set_status(tr("Copied as a picture"), cx);
                }
                Err(e) => this.set_status(e, cx),
            });
        })
        .detach();
    }

    pub(super) fn copy_selection_to_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some((alone, raw)) = only(&self.doc, &self.selected) else { return };
        cx.write_to_clipboard(ClipboardItem::new_string_with_metadata(export::to_svg_whole(&super::looks::bake(&alone, 2.0, 0.0), None), raw));
        self.set_status(tr("Copied. Paste it here, in Figma or in Framer."), cx);
    }

    pub(super) fn paste_from_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else {
            let files = clipboard_finder_files();
            if !files.is_empty() {
                return self.place_files(&files, None, cx);
            }
            return;
        };
        for entry in item.entries() {
            match entry {
                ClipboardEntry::Image(img) => {
                    if img.format == ImageFormat::Svg {
                        let svg = String::from_utf8_lossy(&img.bytes);
                        return match figma::import_svg(&svg) {
                            Ok(doc) => {
                                self.doc.push_undo();
                                let ids = self.doc.merge_document(doc);
                                self.pasted(ids, tr("Pasted as layers you can edit"), true, cx);
                            }
                            Err(e) => self.set_status(e, cx),
                        };
                    }
                    let end = match img.format {
                        ImageFormat::Png => "png",
                        ImageFormat::Jpeg => "jpg",
                        ImageFormat::Webp => "webp",
                        ImageFormat::Gif => "gif",
                        ImageFormat::Tiff => "tiff",
                        ImageFormat::Bmp => "bmp",
                        ImageFormat::Ico => "ico",
                        _ => "png",
                    };
                    return match keep_picture(&img.bytes, end) {
                        Ok(path) => {
                            let path = normalize_picture(&path);
                            self.place_pictures(&[path], None, cx);
                        }
                        Err(e) => self.set_status(e, cx),
                    };
                }
                ClipboardEntry::ExternalPaths(paths) if !paths.paths().is_empty() => return self.place_files(paths.paths(), None, cx),
                ClipboardEntry::String(s) => {
                    if let Some(raw) = s.metadata.as_ref().filter(|m| m.contains("vouy_design_nodes"))
                        && let Ok(ids) = self.doc.paste_nodes_json(raw, None, 24.0, 24.0)
                    {
                        return self.pasted(ids, tr("Pasted"), false, cx);
                    }
                }
                _ => {}
            }
        }
        let finder_files = clipboard_finder_files();
        if !finder_files.is_empty() {
            return self.place_files(&finder_files, None, cx);
        }
        let text = item.text().unwrap_or_default();
        let text_files = paths_from_text(&text);
        if !text_files.is_empty() {
            return self.place_files(&text_files, None, cx);
        }
        if let Some(html) = super::figclip::clipboard() {
            return self.paste_figma(html, cx);
        }
        let came: Result<DesignDocument, String> = match figma::detect_clipboard(&text) {
            Some(figma::ClipboardDesign::VouyNodes(raw)) => {
                return match self.doc.paste_nodes_json(&raw, None, 24.0, 24.0) {
                    Ok(ids) => self.pasted(ids, tr("Pasted"), false, cx),
                    Err(e) => self.set_status(e, cx),
                };
            }
            Some(figma::ClipboardDesign::FigmaUrl(url)) => {
                self.pending_figma_url = Some(url);
                return cx.notify();
            }
            Some(figma::ClipboardDesign::DesignXml(xml)) => export::from_xml(&xml),
            Some(figma::ClipboardDesign::Svg(svg)) => figma::import_svg(&svg),
            Some(figma::ClipboardDesign::FigmaJson(json)) => figma::import_figma_json(&json),
            None if text.trim().is_empty() => Err(tr("Figma keeps its own copy to itself. There, choose Copy as SVG, or copy the link.")),
            None => {
                let words: String = text.trim().chars().take(2000).collect();
                let wide = words.chars().count() > 48 || words.contains('\n');
                let mut cmd = json!({"action": "create", "kind": "text", "name": words.lines().next().unwrap_or_default().chars().take(24).collect::<String>(), "text": words, "font_size": 16, "fill": if self.dark_ground(cx) { "#F2F2F2" } else { "#171717" }});
                if wide {
                    cmd["w"] = json!(420);
                }
                let mid = self.middle();
                let mut made = vec![];
                self.run_agent_commands(vec![cmd], &mut made, cx);
                return self.center_on(&made, mid, cx);
            }
        };
        match came {
            Ok(doc) => {
                self.doc.push_undo();
                let ids = self.doc.merge_document(doc);
                self.pasted(ids, tr("Pasted as layers you can edit"), true, cx);
            }
            Err(e) => self.set_status(e, cx),
        }
    }

    fn dark_ground(&self, cx: &Context<Self>) -> bool {
        self.doc.canvas.map_or(Theme::get(cx).canvas, |c| c.to_hsla(1.0)).l < 0.5
    }

    pub(super) fn paste_figma(&mut self, html: String, cx: &mut Context<Self>) {
        self.set_status(tr("Bringing it in from Figma"), cx);
        let mid = self.middle();
        cx.spawn(async move |this, cx| {
            let came = cx.background_executor().spawn(async move { super::figclip::read(&html) }).await;
            let _ = this.update(cx, |this, cx| match came {
                Ok(doc) => {
                    let away = super::figclip::away(&doc).len();
                    this.doc.push_undo();
                    let ids = this.doc.merge_document(doc);
                    this.center_on(&ids, mid, cx);
                    let said = if away == 0 || super::figclip::token().is_some() { tr("Pasted as layers you can edit") } else { crate::tf!("Pasted. {n} pictures are still in Figma", n = away) };
                    this.pasted(ids, said, true, cx);
                    if away > 0 && super::figclip::token().is_some() {
                        this.fetch_figma_pictures(cx);
                    }
                }
                Err(e) => this.set_status(tr(&e), cx),
            });
        })
        .detach();
    }

    pub(super) fn fetch_figma_pictures(&mut self, cx: &mut Context<Self>) {
        let Some(token) = super::figclip::token().filter(|_| !self.fetching) else { return };
        let want = super::figclip::away(&self.doc);
        self.fetching = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let came = cx.background_executor().spawn(async move { super::figclip::fetch(&want, &token) }).await;
            let _ = this.update(cx, |this, cx| {
                this.fetching = false;
                match came {
                    Ok(all) if !all.is_empty() => {
                        this.doc.push_undo();
                        super::figclip::hang(&mut this.doc, &all);
                        this.persist();
                        this.set_status(tr("The pictures are in"), cx);
                    }
                    Ok(_) => this.set_status(tr("Figma did not send the pictures. Check that the token can read this file."), cx),
                    Err(e) => this.set_status(format!("{} {e}", tr("Figma did not send the pictures. Check that the token can read this file.")), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn pasted(&mut self, ids: Vec<String>, said: String, fit: bool, cx: &mut Context<Self>) {
        self.selected = ids.into_iter().collect();
        if fit {
            self.show_all_if_lost(cx);
        }
        self.sync_inspector_inputs(cx);
        self.persist();
        self.set_status(said, cx);
    }

    pub(super) fn middle(&self) -> [f32; 2] {
        self.vp.screen_to_world(self.area.get(), self.area.get().center())
    }

    fn center_on(&mut self, ids: &[String], at: [f32; 2], cx: &mut Context<Self>) {
        let all: Vec<[f32; 4]> = ids.iter().filter_map(|i| self.doc.node(i)).map(|n| [n.x, n.y, n.x + n.w, n.y + n.h]).collect();
        let edge = |k: usize, far: bool| all.iter().map(|b| b[k]).fold(if far { f32::MIN } else { f32::MAX }, if far { f32::max } else { f32::min });
        let by = [0, 1].map(|k| (at[k] - (edge(k, false) + edge(k + 2, true)) * 0.5).round());
        for id in ids {
            if let Some(n) = self.doc.node_mut(id) {
                (n.x, n.y) = (n.x + by[0], n.y + by[1]);
            }
        }
        self.pasted(ids.to_vec(), tr("Pasted"), false, cx);
    }

    fn open_figma_file(&mut self, file: PathBuf, cx: &mut Context<Self>) {
        self.set_status(tr("Bringing it in from Figma"), cx);
        let want = super::figclip::away(&self.doc);
        let mid = self.middle();
        cx.spawn(async move |this, cx| {
            let came = cx
                .background_executor()
                .spawn(async move {
                    let saved = super::figclip::Saved::open(&file)?;
                    let all = saved.pictures(&want);
                    if all.is_empty() { saved.design().map(|d| (Some(d), all)) } else { Ok((None, all)) }
                })
                .await;
            let _ = this.update(cx, |this, cx| match came {
                Ok((Some(doc), _)) => {
                    this.doc.push_undo();
                    let ids = this.doc.merge_document(doc);
                    this.center_on(&ids, mid, cx);
                    this.pasted(ids, tr("Pasted as layers you can edit"), true, cx);
                }
                Ok((None, all)) => {
                    this.doc.push_undo();
                    super::figclip::hang(&mut this.doc, &all);
                    this.persist();
                    this.set_status(tr("The pictures are in"), cx);
                    cx.notify();
                }
                Err(e) => this.set_status(tr(&e), cx),
            });
        })
        .detach();
    }

    pub(super) fn place_files(&mut self, files: &[PathBuf], at: Option<[f32; 2]>, cx: &mut Context<Self>) {
        let (pictures, rest): (Vec<PathBuf>, Vec<PathBuf>) = files.iter().cloned().partition(|p| PICTURES.contains(&ending(p).as_str()));
        let (saved, rest): (Vec<PathBuf>, Vec<PathBuf>) = rest.into_iter().partition(|p| ending(p) == "fig");
        let (models3d, rest): (Vec<PathBuf>, Vec<PathBuf>) = rest.into_iter().partition(|p| matches!(ending(p).as_str(), "glb" | "gltf" | "obj"));
        for file in saved {
            self.open_figma_file(file, cx);
        }
        if !models3d.is_empty() {
            let at = at.unwrap_or_else(|| self.middle());
            let cmds: Vec<_> = models3d
                .iter()
                .enumerate()
                .map(|(i, f)| {
                    let name = f.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "3D Model".into());
                    json!({
                        "action": "create",
                        "kind": "solid",
                        "name": name,
                        "x": (at[0] - 120.0 + i as f32 * 32.0).round(),
                        "y": (at[1] - 120.0 + i as f32 * 32.0).round(),
                        "w": 240,
                        "h": 240,
                        "fill": "#A3A3A3",
                        "solid": {"shape": "gem", "turn": 30, "tilt": 18, "metal": 0.4, "rough": 0.25, "light": 1.1, "shadow": 0.5}
                    })
                })
                .collect();
            let mut made = vec![];
            self.run_agent_commands(cmds, &mut made, cx);
            self.pasted(made, tr("Added 3D model"), false, cx);
        }
        for file in rest {
            let came = std::fs::read_to_string(&file).map_err(|e| e.to_string()).and_then(|text| match figma::detect_clipboard(&text) {
                Some(figma::ClipboardDesign::Svg(svg)) => figma::import_svg(&svg),
                Some(figma::ClipboardDesign::DesignXml(xml)) => export::from_xml(&xml),
                Some(figma::ClipboardDesign::FigmaJson(json)) => figma::import_figma_json(&json),
                _ => Err(tr("Vouy can open pictures, SVG, Figma JSON and design XML here")),
            });
            match came {
                Ok(doc) => {
                    self.doc.push_undo();
                    let ids = self.doc.merge_document(doc);
                    self.pasted(ids, tr("Pasted as layers you can edit"), true, cx);
                }
                Err(e) => self.set_status(e, cx),
            }
        }
        if !pictures.is_empty() {
            let ready: Vec<PathBuf> = pictures.iter().map(|p| normalize_picture(p)).collect();
            self.place_pictures(&ready, at, cx);
        }
    }

    fn place_pictures(&mut self, files: &[PathBuf], at: Option<[f32; 2]>, cx: &mut Context<Self>) {
        if let ([one], None, Some(id)) = (files, at, self.single_selected())
            && self.doc.node(&id).is_some_and(|n| n.kind == NodeKind::Image)
        {
            self.doc.push_undo();
            if let Some(n) = self.doc.node_mut(&id) {
                n.image_src = Some(one.to_string_lossy().into());
            }
            self.persist();
            return cx.notify();
        }
        let at = at.unwrap_or_else(|| self.middle());
        let cmds = files
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let (w, h) = image::image_dimensions(f).unwrap_or((400, 300));
                let k = (640.0 / w.max(h) as f32).min(1.0);
                let (w, h) = (w as f32 * k, h as f32 * k);
                let parent = self.doc.frame_at(at, None);
                let o = self.doc.world_origin(parent.as_deref());
                let name = f.file_stem().map(|n| n.to_string_lossy().to_string()).filter(|_| !f.starts_with(pictures_dir())).unwrap_or_else(|| "Picture".into());
                json!({"action": "create", "kind": "image", "parent": parent, "name": name, "image_src": f.to_string_lossy(),
                    "x": (at[0] - o[0] - w * 0.5 + i as f32 * 24.0).round(), "y": (at[1] - o[1] - h * 0.5 + i as f32 * 24.0).round(), "w": w.round(), "h": h.round()})
            })
            .collect();
        let mut made = vec![];
        self.run_agent_commands(cmds, &mut made, cx);
        self.pasted(made, tr("Added"), false, cx);
    }
}

impl VouyApp {
    pub(super) fn render_export_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let ws = self.design.workspace.read(cx);
        let about = ws.export_scope().and_then(|id| ws.doc.node(&id)).map_or_else(|| tr("Whole page"), |n| n.name.clone());
        const FILES: [(&str, &str, &str, Format); 12] = [
            ("image", "PNG", "1x", Format::Png(1)),
            ("image", "PNG", "2x", Format::Png(2)),
            ("image", "PNG", "3x", Format::Png(3)),
            ("image", "JPG", "2x", Format::Jpg),
            ("image", "WebP", "2x", Format::Webp),
            ("file", "PDF", "A page for each frame", Format::Pdf),
            ("design-pen", "SVG", "Figma, Illustrator", Format::Svg),
            ("browser-window", "HTML", "One page", Format::Html),
            ("globe", "Website", "Every frame, links work", Format::Site),
            ("react", "React", "With motion", Format::React),
            ("code", "XML", "Vouy design", Format::Xml),
            ("braces", "JSON", "Whole file", Format::Json),
        ];
        let row = |id: SharedString, ic: &str, name: String, detail: String, cx: &mut Context<Self>| crate::ui::popover_row(id, ic, name, None, Some(detail.into()), cx).h(px(30.0));
        let mut list = div()
            .id("design-export-menu")
            .w(px(252.0))
            .p(px(5.0))
            .rounded(px(16.0))
            .bg(t.menu)
            .occlude()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.design.export_open = false;
                this.design.export_shut = Some(std::time::Instant::now());
                cx.notify();
            }))
            .child(div().px(px(10.0)).pt(px(6.0)).pb(px(5.0)).truncate().text_size(px(12.0)).text_color(t.muted).child(about));
        for (id, ic, name, detail, to) in [
            ("dx-build", "design-vouy", "Build with Vouy", "In a new chat", super::handoff::To::Vouy),
            ("dx-crew", "users", "Build with the crew", "", super::handoff::To::Crew),
            ("dx-any", "code", "Copy for another app", "", super::handoff::To::Anyone),
        ] {
            if to == super::handoff::To::Crew && !crate::config::crew_beta_enabled() {
                continue;
            }
            let detail = if detail.is_empty() { String::new() } else { tr(detail) };
            list = list.child(row(id.into(), ic, tr(name), detail, cx).on_click(cx.listener(move |this, _, _, cx| {
                this.design.export_open = false;
                this.hand_over(to, cx);
                cx.notify();
            })));
        }
        list = list.child(div().h(px(6.0)));
        for (i, (ic, name, detail, format)) in FILES.into_iter().enumerate() {
            let detail = if matches!(format, Format::Png(_) | Format::Jpg | Format::Webp) { detail.to_string() } else { tr(detail) };
            let name = if format == Format::Site { tr(name) } else { name.into() };
            list = list.child(row(SharedString::from(format!("dx-{i}")), ic, name, detail, cx).on_click(cx.listener(move |this, _, _, cx| {
                this.design.export_open = false;
                this.design.workspace.update(cx, |w, cx| w.export_as(format, cx));
                cx.notify();
            })));
        }
        list = list.child(div().h(px(6.0)));
        list = list.child(row("dx-copy-png".into(), "copy", tr("Copy as picture"), "PNG".into(), cx).on_click(cx.listener(|this, _, _, cx| {
            this.design.export_open = false;
            this.design.workspace.update(cx, |w, cx| w.copy_picture(cx));
            cx.notify();
        })));
        list = list.child(row("dx-copy-svg".into(), "copy", tr("Copy for Figma"), "SVG".into(), cx).on_click(cx.listener(|this, _, _, cx| {
            this.design.export_open = false;
            this.design.workspace.update(cx, |w, cx| {
                let svg = export::to_svg_whole(&w.doc, w.export_scope().as_deref());
                cx.write_to_clipboard(ClipboardItem::new_string(svg));
                w.set_status(tr("Copied. Paste it in Figma, Framer or Illustrator."), cx);
            });
            cx.notify();
        })));
        gpui::deferred(crate::ui::appear("design-export-pop", list, -4.0)).priority(2).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_format_gives_a_real_file() {
        let doc = DesignDocument::starter();
        for (format, starts) in [
            (Format::Png(1), &b"\x89PNG"[..]),
            (Format::Jpg, &[0xff, 0xd8]),
            (Format::Webp, b"RIFF"),
            (Format::Pdf, b"%PDF"),
            (Format::Svg, b"<svg"),
            (Format::Html, b"<!"),
            (Format::Json, b"{"),
        ] {
            let bytes = render(&doc, None, format).unwrap_or_else(|e| panic!("{format:?}: {e}"));
            let head = String::from_utf8_lossy(&bytes[..bytes.len().min(80)]).to_string();
            assert!(bytes.starts_with(starts) || head.contains("<svg"), "{format:?}: {head}");
        }
        assert!(!render(&doc, None, Format::React).unwrap().is_empty());
        assert!(!render(&doc, None, Format::Xml).unwrap().is_empty());
    }

    #[test]
    fn a_moving_effect_keeps_moving_on_the_web() {
        let mut doc = DesignDocument::empty("Live");
        doc.apply_batch(super::super::sketch::commands("frame 'Page' 700x460 fill=#101418 r=0\n  ball 260x260 @60,90 fill=#E4572E fx='Ripple distort:live'\n  frame 'Sky' 300x260 @350,90 r=18 fill=#203040 fx='Aurora:live,Grain'").unwrap(), &mut vec![]);
        let page = String::from_utf8(render(&doc, None, Format::Html).unwrap()).unwrap();
        assert_eq!(page.matches("data-vouy=").count(), 2, "{}", page.len());
        assert!(page.contains("start(bytes(") && !page.contains("fbm(") && !page.contains(&std::env::temp_dir().to_string_lossy().to_string()));
        if let Ok(to) = std::env::var("LIVE_OUT") {
            std::fs::write(to, page).unwrap();
        }
    }

    #[test]
    fn a_copy_can_come_back_as_layers() {
        let doc = DesignDocument::starter();
        let (alone, _) = only(&doc, &doc.root_ids.iter().take(1).cloned().collect()).unwrap();
        let svg = export::to_svg_whole(&alone, None);
        assert!(figma::import_svg(&svg).unwrap().nodes.len() > 1);
    }
}
