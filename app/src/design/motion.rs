use super::model::{DesignDocument, MotionPreset, MotionSpec};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub opacity: f32,
    pub x: f32,
    pub y: f32,
    pub scale: f32,
}

pub const STILL: Pose = Pose { opacity: 1.0, x: 0.0, y: 0.0, scale: 1.0 };
const REST: f32 = 1.4;

impl MotionPreset {
    pub const ALL: [Self; 13] = [
        Self::None,
        Self::FadeIn,
        Self::SlideUp,
        Self::SlideDown,
        Self::SlideLeft,
        Self::SlideRight,
        Self::ScaleSpring,
        Self::Pop,
        Self::ZoomOut,
        Self::HoverLift,
        Self::Float,
        Self::Pulse,
        Self::Sway,
    ];

    pub fn start(self) -> Option<Pose> {
        Some(match self {
            Self::FadeIn => Pose { opacity: 0.0, ..STILL },
            Self::SlideUp => Pose { opacity: 0.0, y: 24.0, ..STILL },
            Self::SlideDown => Pose { opacity: 0.0, y: -24.0, ..STILL },
            Self::SlideLeft => Pose { opacity: 0.0, x: 32.0, ..STILL },
            Self::SlideRight => Pose { opacity: 0.0, x: -32.0, ..STILL },
            Self::ScaleSpring => Pose { opacity: 0.0, scale: 0.9, ..STILL },
            Self::Pop => Pose { opacity: 0.0, scale: 0.6, ..STILL },
            Self::ZoomOut => Pose { opacity: 0.0, scale: 1.15, ..STILL },
            _ => return None,
        })
    }

    pub fn middle(self) -> Option<Pose> {
        Some(match self {
            Self::Float => Pose { y: -10.0, ..STILL },
            Self::Pulse => Pose { scale: 1.05, ..STILL },
            Self::Sway => Pose { x: 10.0, ..STILL },
            _ => return None,
        })
    }

    pub fn springs(self) -> bool {
        matches!(self, Self::ScaleSpring | Self::Pop | Self::HoverLift)
    }

    pub fn css_name(self) -> &'static str {
        match self {
            Self::None | Self::HoverLift => "",
            Self::FadeIn => "fade",
            Self::SlideUp => "rise",
            Self::SlideDown => "drop",
            Self::SlideLeft => "from-right",
            Self::SlideRight => "from-left",
            Self::ScaleSpring => "grow",
            Self::Pop => "pop",
            Self::ZoomOut => "settle",
            Self::Float => "float",
            Self::Pulse => "pulse",
            Self::Sway => "sway",
        }
    }
}

fn css_pose(p: Pose) -> String {
    let mut out = vec![];
    if p.opacity < 1.0 {
        out.push(format!("opacity: {};", p.opacity));
    }
    if p.x != 0.0 || p.y != 0.0 {
        out.push(format!("translate: {} {};", px(p.x), px(p.y)));
    }
    if p.scale != 1.0 {
        out.push(format!("scale: {};", p.scale));
    }
    out.join(" ")
}

fn px(v: f32) -> String {
    if v == 0.0 { "0".into() } else { format!("{v}px") }
}

pub fn keyframes() -> String {
    MotionPreset::ALL
        .into_iter()
        .filter_map(|p| {
            let (at, pose) = p.start().map(|s| ("from", s)).or_else(|| p.middle().map(|m| ("50%", m)))?;
            Some(format!("    @keyframes {} {{ {at} {{ {} }} }}\n", p.css_name(), css_pose(pose)))
        })
        .collect()
}

pub fn round_time(doc: &DesignDocument) -> f32 {
    doc.nodes.iter().filter(|n| n.motion.preset.start().is_some()).map(|n| length(&n.motion)).fold(0.6, f32::max) + REST
}

fn length(m: &MotionSpec) -> f32 {
    (m.delay_ms + m.duration_ms.clamp(50, 5000)) as f32 / 1000.0
}

pub fn pose(m: &MotionSpec, time: f32) -> Pose {
    let dur = m.duration_ms.clamp(50, 5000) as f32 / 1000.0;
    let t = time - m.delay_ms as f32 / 1000.0;
    if let Some(far) = m.preset.middle() {
        let k = 0.5 - 0.5 * (t.max(0.0) / (dur * 4.0).max(0.4) * std::f32::consts::TAU).cos();
        return Pose { opacity: 1.0, x: far.x * k, y: far.y * k, scale: 1.0 + (far.scale - 1.0) * k };
    }
    if m.preset == MotionPreset::HoverLift {
        let (size, up) = m.effective_hover();
        let k = (t / (dur * 2.0)).clamp(0.0, 1.0) * std::f32::consts::PI;
        return Pose { scale: 1.0 + (size - 1.0) * k.sin(), y: up * k.sin(), ..STILL };
    }
    let Some(from) = m.preset.start() else { return STILL };
    let p = (t / dur).clamp(0.0, 1.0);
    let ease = 1.0 - (1.0 - p).powi(3);
    let go = if m.preset.springs() {
        let omega = m.stiffness.max(20.0).sqrt();
        let zeta = (m.damping / (2.0 * omega)).clamp(0.15, 0.98);
        let (ts, wd) = (t.max(0.0), omega * (1.0 - zeta * zeta).sqrt());
        1.0 - (-zeta * omega * ts).exp() * ((wd * ts).cos() + zeta / (1.0 - zeta * zeta).sqrt() * (wd * ts).sin())
    } else {
        ease
    };
    Pose { opacity: ease, x: from.x * (1.0 - go), y: from.y * (1.0 - go), scale: 1.0 + (from.scale - 1.0) * (1.0 - go) }
}

pub fn frozen(doc: &DesignDocument, time: f32) -> DesignDocument {
    let mut out = doc.light();
    let moving: Vec<String> = out.nodes.iter().filter(|n| n.motion.preset != MotionPreset::None).map(|n| n.id.clone()).collect();
    for id in moving {
        let Some(p) = out.node(&id).map(|n| pose(&n.motion, time)) else { continue };
        if (p.scale - 1.0).abs() > 1e-3 {
            out.scale_layer(&id, p.scale);
        }
        if let Some(n) = out.node_mut(&id) {
            n.x += p.x;
            n.y += p.y;
            n.opacity *= p.opacity;
        }
    }
    out
}

impl DesignDocument {
    fn scale_layer(&mut self, id: &str, k: f32) {
        let mut next = vec![id.to_string()];
        while let Some(i) = next.pop() {
            let Some(n) = self.node_mut(&i) else { continue };
            if i == id {
                n.x += n.w * (1.0 - k) * 0.5;
                n.y += n.h * (1.0 - k) * 0.5;
            } else {
                n.x *= k;
                n.y *= k;
            }
            n.w *= k;
            n.h *= k;
            n.radius *= k;
            if let Some(c) = n.more.corners.as_mut() {
                c.iter_mut().for_each(|c| *c *= k);
            }
            if let Some(t) = n.text.as_mut() {
                t.font_size *= k;
            }
            if let Some(s) = n.stroke.as_mut() {
                s.width *= k;
            }
            if let Some(v) = n.vector.as_mut() {
                v.points.iter_mut().for_each(|p| *p = [p[0] * k, p[1] * k]);
            }
            next.extend(n.children.iter().cloned());
        }
    }

    pub fn animate(&mut self, ids: &[String], preset: MotionPreset) -> usize {
        let mut parts: Vec<(String, f32, f32)> = vec![];
        for id in ids {
            let Some(n) = self.node(id) else { continue };
            let kids = if n.parent.is_none() && !n.children.is_empty() { n.children.clone() } else { vec![id.clone()] };
            for k in kids {
                let Some(c) = self.node(&k).filter(|c| c.visible && !c.is_mask) else { continue };
                if c.children.len() > 1 && c.children.len() < 9 && !c.is_component && c.fill.is_none() && c.gradient.is_none() {
                    parts.extend(c.children.iter().filter_map(|g| self.world_rect(g).map(|r| (g.clone(), r.y, r.x))));
                } else if let Some(r) = self.world_rect(&k) {
                    parts.push((k, r.y, r.x));
                }
            }
        }
        parts.sort_by(|a, b| (a.1 / 24.0).round().total_cmp(&(b.1 / 24.0).round()).then(a.2.total_cmp(&b.2)));
        let gap = (900 / parts.len().max(1) as u32).clamp(25, 80);
        for (i, (id, ..)) in parts.iter().enumerate() {
            if let Some(n) = self.node_mut(id) {
                n.motion = MotionSpec { preset, delay_ms: if preset == MotionPreset::None { 0 } else { gap * i as u32 }, duration_ms: 600, ..MotionSpec::default() };
            }
        }
        parts.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_motion_ends_still_and_has_a_name() {
        for p in MotionPreset::ALL {
            assert_eq!(MotionPreset::parse(p.key()), Some(p));
            assert_eq!(MotionPreset::parse(p.label()), Some(p));
            if let Some(from) = p.start() {
                let m = MotionSpec { preset: p, delay_ms: 200, ..MotionSpec::default() };
                let (a, z) = (pose(&m, 0.1), pose(&m, 3.0));
                assert!(a.opacity < 0.01 && (a.x - from.x).abs() < 0.01, "{p:?} {a:?}");
                assert!((z.scale - 1.0).abs() < 0.01 && z.opacity > 0.99 && z.x.abs() + z.y.abs() < 0.1, "{p:?} {z:?}");
            }
        }
        assert!(keyframes().contains("@keyframes rise { from { opacity: 0; translate: 0 24px; } }"));
    }
}
