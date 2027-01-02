use std::collections::HashSet;
use std::time::{Duration, Instant};

use gpui::Context;
use serde_json::{Map, Value};

use super::DesignWorkspace;
use super::model::DesignDocument;
use crate::app::VouyApp;

struct Reader<'a> {
    text: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn space(&mut self) -> Option<u8> {
        while self.text.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
        self.text.get(self.at).copied()
    }

    fn string(&mut self) -> Option<(String, bool)> {
        let from = self.at;
        self.at += 1;
        while let Some(c) = self.text.get(self.at) {
            match c {
                b'\\' => self.at += 2,
                b'"' => {
                    self.at += 1;
                    return serde_json::from_slice(&self.text[from..self.at]).ok().map(|s| (s, true));
                }
                _ => self.at += 1,
            }
        }
        self.at = self.text.len();
        let mut cut = std::str::from_utf8(&self.text[from..]).ok()?.to_string();
        for _ in 0..8 {
            if let Ok(s) = serde_json::from_str(&format!("{cut}\"")) {
                return Some((s, false));
            }
            cut.pop();
        }
        None
    }

    fn value(&mut self, depth: usize) -> Option<(Value, bool)> {
        if depth > 48 {
            return None;
        }
        match self.space()? {
            b'"' => self.string().map(|(s, whole)| (Value::String(s), whole)),
            b'[' => {
                self.at += 1;
                let mut all = vec![];
                loop {
                    match self.space() {
                        None => return Some((Value::Array(all), false)),
                        Some(b']') => {
                            self.at += 1;
                            return Some((Value::Array(all), true));
                        }
                        Some(b',') => self.at += 1,
                        _ => {
                            let Some((v, whole)) = self.value(depth + 1) else { return Some((Value::Array(all), false)) };
                            if whole || ready(&v) {
                                all.push(v);
                            }
                            if !whole {
                                return Some((Value::Array(all), false));
                            }
                        }
                    }
                }
            }
            b'{' => {
                self.at += 1;
                let mut all = Map::new();
                loop {
                    match self.space() {
                        None => return Some((Value::Object(all), false)),
                        Some(b'}') => {
                            self.at += 1;
                            return Some((Value::Object(all), true));
                        }
                        Some(b',') => self.at += 1,
                        Some(b'"') => {
                            let Some((key, true)) = self.string() else { return Some((Value::Object(all), false)) };
                            if self.space() != Some(b':') {
                                return Some((Value::Object(all), false));
                            }
                            self.at += 1;
                            let Some((v, whole)) = self.value(depth + 1) else { return Some((Value::Object(all), false)) };
                            if whole || matches!(key.as_str(), "commands" | "children" | "points" | "args" | "text" | "draw") {
                                all.insert(key, v);
                            }
                            if !whole {
                                return Some((Value::Object(all), false));
                            }
                        }
                        _ => return Some((Value::Object(all), false)),
                    }
                }
            }
            _ => {
                let from = self.at;
                while self.text.get(self.at).is_some_and(|c| !matches!(c, b',' | b'}' | b']') && !c.is_ascii_whitespace()) {
                    self.at += 1;
                }
                let whole = self.at < self.text.len();
                let v = serde_json::from_slice(&self.text[from..self.at]).ok()?;
                whole.then_some((v, true))
            }
        }
    }
}

fn ready(v: &Value) -> bool {
    let has = |k: &str| !v[k].is_null();
    has("kind") && (has("children") || has("text") || has("points") || has("w") && has("h") && (has("fill") || has("gradient") || has("stroke") || has("image_src")))
}

fn read(name: &str, arguments: &str) -> Option<Value> {
    let (mut v, _) = Reader { text: arguments.as_bytes(), at: 0 }.value(0)?;
    match name {
        "canvas_edit" => Some(v),
        crate::toolkit::GATEWAY if v["tool"] == "canvas_edit" => Some(if v["args"].is_object() { v["args"].take() } else { v }),
        _ => None,
    }
}

pub fn so_far(name: &str, arguments: &str) -> Option<Vec<Value>> {
    let v = read(name, arguments)?;
    let mut all = v["draw"].as_str().map(|d| super::sketch::so_far(&format!("{d}{}", if v["commands"].is_null() { "" } else { "\n" }))).unwrap_or_default();
    all.extend(v["commands"].as_array().into_iter().flatten().cloned());
    (!all.is_empty()).then_some(all)
}

pub fn head(name: &str, arguments: &str) -> Value {
    read(name, arguments).map_or(Value::Null, |mut v| {
        v.as_object_mut().map(|o| (o.remove("commands"), o.remove("draw")));
        v
    })
}

pub fn drawn(doc: &DesignDocument, mut commands: Vec<Value>) -> (DesignDocument, Vec<String>) {
    let mut ghost = doc.light();
    let before: HashSet<String> = ghost.nodes.iter().map(|n| n.id.clone()).collect();
    super::arrange::bring_home(doc, &mut commands, 0);
    ghost.apply_batch(commands, &mut vec![]);
    let fresh = ghost.nodes.iter().filter(|n| !before.contains(&n.id)).map(|n| n.id.clone()).collect();
    (ghost, fresh)
}

impl DesignWorkspace {
    pub(super) fn draw_ahead(&mut self, commands: Vec<Value>, cx: &mut Context<Self>) {
        let (ghost, fresh) = drawn(&self.doc, commands);
        let now = Instant::now();
        for (i, id) in fresh.into_iter().filter(|id| !self.born.contains_key(id)).collect::<Vec<_>>().into_iter().enumerate() {
            self.born.insert(id, now + Duration::from_millis(40 * i.min(12) as u64));
        }
        if self.doc.nodes.is_empty() && let Some(all) = ghost.content_bounds() {
            let area = self.area.get();
            if f32::from(area.size.width) > 40.0 && all.w > 1.0 {
                self.vp.fit_rect(area, all);
                self.placed = true;
                self.fitted = Some((self.vp, f32::from(area.size.width), f32::from(area.size.height)));
            }
        }
        self.ghost = Some(ghost);
        cx.notify();
    }

    pub(super) fn stop_ahead(&mut self, cx: &mut Context<Self>) {
        if self.ghost.take().is_some() {
            cx.notify();
        }
    }
}

impl VouyApp {
    pub(crate) fn design_draft(&mut self, name: &str, arguments: &str, cx: &mut Context<Self>) {
        let Some(commands) = so_far(name, arguments) else { return };
        self.design.workspace.update(cx, |w, cx| w.draw_ahead(commands, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHOLE: &str = r##"{"note":"hero","commands":[{"action":"create","kind":"frame","name":"Hero","x":0,"y":0,"w":800,"h":500,"fill":"#FFFFFF","children":[{"kind":"text","text":"Slow \"good\" mornings é","x":40,"y":40,"font_size":60},{"kind":"rect","x":40,"y":200,"w":100,"h":80,"fill":"#AA3300"}]},{"action":"update","id":"$0","radius":20}]}"##;

    #[test]
    fn layers_arrive_while_the_words_are_written() {
        let doc = DesignDocument::empty("Live");
        let mut most = 0;
        for end in (1..=WHOLE.len()).filter(|i| WHOLE.is_char_boundary(*i)) {
            let n = so_far("canvas_edit", &WHOLE[..end]).map_or(0, |c| drawn(&doc, c).0.nodes.len());
            assert!(n >= most, "a layer went away at {end}");
            most = n;
        }
        assert_eq!(most, 3);
        let half = WHOLE.find("good").unwrap() + 2;
        let (ghost, _) = drawn(&doc, so_far("canvas_edit", &WHOLE[..half]).unwrap());
        assert!(ghost.nodes.iter().any(|n| n.text.as_ref().is_some_and(|t| t.content.starts_with("Slow"))));
        assert!(doc.nodes.is_empty());
    }

    #[test]
    fn the_same_layers_get_the_same_names_when_it_is_done() {
        let mut doc = DesignDocument::empty("Live");
        let commands = so_far("canvas_edit", WHOLE).unwrap();
        let (ghost, _) = drawn(&doc, commands.clone());
        doc.apply_batch(commands, &mut vec![]);
        let ids = |d: &DesignDocument| d.nodes.iter().map(|n| n.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&ghost), ids(&doc));
    }

    #[test]
    fn the_main_chat_is_read_too() {
        let wrapped = format!(r#"{{"tool":"canvas_edit","args":{WHOLE}"#);
        assert_eq!(so_far("app_tools", &wrapped).unwrap().len(), 2);
        assert!(so_far("app_tools", r#"{"tool":"folio","args":{"commands":[{}]}}"#).is_none());
        assert!(so_far("shell", WHOLE).is_none());
    }
}
