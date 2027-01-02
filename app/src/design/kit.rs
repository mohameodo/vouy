
use std::sync::{Arc, OnceLock};

use gpui::{Context, RenderImage};
use serde_json::{Value, json};

use super::DesignWorkspace;
use super::craft;
use super::model::{DesignDocument, NodeKind};
use crate::app::VouyApp;

pub struct Part {
    pub group: String,
    pub name: String,
    pub detail: String,
    node: Value,
}

pub fn parts() -> &'static [Part] {
    static PARTS: OnceLock<Vec<Part>> = OnceLock::new();
    PARTS.get_or_init(|| {
        let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
        let all: Value = serde_json::from_str(include_str!("kit.json")).unwrap_or_default();
        all.as_array()
            .into_iter()
            .flatten()
            .flat_map(|g| g["items"].as_array().into_iter().flatten().map(|i| Part { group: text(&g["title"]), name: text(&i["name"]), detail: text(&i["detail"]), node: i["node"].clone() }))
            .collect()
    })
}

impl Part {
    fn command(&self, dark: bool) -> Value {
        let mut cmd = self.node.clone();
        cmd["action"] = json!("create");
        cmd["name"] = json!(self.name);
        if cmd["fill"] == "ink" {
            cmd["fill"] = json!(if dark { "#F5F5F5" } else { "#171717" });
        }
        cmd
    }

    fn thumb(&self) -> Option<Arc<RenderImage>> {
        let mut doc = DesignDocument::empty("Part");
        doc.apply_agent_command(&self.command(false)).ok()?;
        let b = doc.content_bounds()?;
        let mut img = craft::picture(&doc, None, (480.0 / b.w).min(300.0 / b.h).min(2.5), 480.0).ok()?;
        Some(on_screen(&mut img))
    }
}

pub(super) fn on_screen(img: &mut image::RgbaImage) -> Arc<RenderImage> {
    for p in img.pixels_mut() {
        p.0.swap(0, 2);
    }
    Arc::new(RenderImage::new([image::Frame::new(std::mem::take(img))]))
}

pub(super) fn fitted(pic: &Arc<RenderImage>, w: f32, h: f32) -> gpui::Img {
    use gpui::Styled;
    let size = pic.size(0);
    let (pw, ph) = (i32::from(size.width).max(1) as f32, i32::from(size.height).max(1) as f32);
    let k = (w / pw).min(h / ph).min(1.0);
    gpui::img(gpui::ImageSource::Render(pic.clone())).flex_none().w(gpui::px(pw * k)).h(gpui::px(ph * k))
}

impl DesignWorkspace {
    pub(super) fn add_part(&mut self, part: &Part, cx: &mut Context<Self>) {
        let mid = self.vp.screen_to_world(self.area.get(), self.area.get().center());
        let parent = self.single_selected().filter(|id| self.doc.node(id).is_some_and(|n| n.kind == NodeKind::Frame)).or_else(|| self.doc.frame_at(mid, None));
        let back = parent.as_deref().and_then(|p| self.doc.node(p)).and_then(|n| n.fill).map(|c| c.rgb);
        let mut cmd = part.command(back.is_none_or(|c| craft::contrast(c, 0xFFFFFF) > craft::contrast(c, 0x000000)));
        if let Some(p) = &parent {
            cmd["parent"] = json!(p);
        }
        let mut made = vec![];
        let Some(Ok(_)) = self.run_agent_commands(vec![cmd], &mut made, cx).pop() else { return };
        let id = made[0].clone();
        let free = parent.as_deref().and_then(|p| self.doc.node(p)).is_none_or(|n| n.layout.mode == super::model::LayoutMode::Free);
        if free {
            let seen = parent.as_deref().and_then(|p| self.doc.world_rect(p));
            let o = self.doc.world_origin(parent.as_deref());
            if let Some(n) = self.doc.node_mut(&id) {
                let place = |mid: f32, size: f32, room: Option<f32>| {
                    let at = mid - size * 0.5;
                    room.filter(|r| *r >= size).map_or(at, |r| at.clamp(0.0, r - size)).round()
                };
                n.x = place(mid[0] - o[0], n.w, seen.map(|r| r.w));
                n.y = place(mid[1] - o[1], n.h, seen.map(|r| r.h));
            }
        }
        self.selected = [id].into();
        self.sync_inspector_inputs(cx);
        self.persist();
        cx.notify();
    }
}

impl VouyApp {
    pub(super) fn load_kit(&mut self, cx: &mut Context<Self>) {
        if self.design.kit_asked {
            return;
        }
        self.design.kit_asked = true;
        cx.spawn(async move |this, cx| {
            let done = cx.background_executor().spawn(async { parts().iter().map(Part::thumb).collect::<Vec<_>>() }).await;
            let _ = this.update(cx, |this, cx| {
                this.design.kit = done;
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_part_can_be_placed_and_has_nothing_to_fix() {
        assert!(parts().len() > 12);
        for p in parts() {
            let mut doc = DesignDocument::empty("Part");
            doc.apply_agent_command(&p.command(true)).unwrap_or_else(|e| panic!("{}: {e}", p.name));
            let said: Vec<String> = craft::audit(&doc).into_iter().filter(|s| !s.contains("without image_src")).collect();
            assert!(said.is_empty(), "{}: {said:?}", p.name);
            assert!(p.thumb().is_some(), "{}", p.name);
        }
    }
}
