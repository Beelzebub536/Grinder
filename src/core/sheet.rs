use crate::core::checks::com;
use crate::core::clip::Clip;
use crate::core::ik;
use crate::core::rig::Rig;
use crate::core::skeleton::Std;
use glam::Vec3;
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum View {
    Side,
    Front,
    Top,
}

const CELL: u32 = 128;
const MAX_FRAMES: usize = 18;

fn paint(hex: u32) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(Color::from_rgba8(
        (hex >> 16) as u8,
        (hex >> 8) as u8,
        hex as u8,
        255,
    ));
    p.anti_alias = true;
    p
}

/// Stick figures of the given frames tiled into one PNG; caption lists the cell order.
pub fn contact_sheet(
    rig: &Rig,
    clip: &Clip,
    frames: &[u32],
    view: View,
) -> Result<(Vec<u8>, String), String> {
    if frames.is_empty() || frames.len() > MAX_FRAMES {
        return Err(format!("give 1..{MAX_FRAMES} frames"));
    }
    if let Some(f) = frames.iter().find(|&&f| f > clip.len) {
        return Err(format!("f{f} past clip end (len {})", clip.len));
    }
    let cols = frames.len().min(6) as u32;
    let rows = (frames.len() as u32).div_ceil(6);
    let mut pm = Pixmap::new(cols * CELL, rows * CELL).ok_or("bad image size")?;
    pm.fill(Color::WHITE);
    // scale so the tallest drawn point (raised hands, weapon tip) still fits
    let top = frames
        .iter()
        .map(|&f| {
            let pose = clip.sample(rig, f);
            let mut t = rig
                .world(&pose)
                .iter()
                .map(|a| rig.frame.from_world(a.translation.into()).1)
                .fold(rig.height, f32::max);
            if let Some(w) = &clip.weapon {
                t = t.max(rig.frame.from_world(ik::weapon_tip(rig, &pose, w)).1)
            }
            t
        })
        .fold(rig.height, f32::max);
    let s = 0.85 * CELL as f32 / top;
    let stroke = Stroke {
        width: 3.0,
        ..Stroke::default()
    };
    for (i, &f) in frames.iter().enumerate() {
        let (ox, oy) = ((i as u32 % 6 * CELL) as f32, (i as u32 / 6 * CELL) as f32);
        let to2d = |p: Vec3| {
            let (fw, up, r) = rig.frame.from_world(p);
            match view {
                View::Side => (ox + 64.0 + fw * s, oy + CELL as f32 * 0.93 - up * s),
                View::Front => (ox + 64.0 + r * s, oy + CELL as f32 * 0.93 - up * s),
                View::Top => (ox + 64.0 + r * s, oy + 64.0 - fw * s),
            }
        };
        let line = |pm: &mut Pixmap, a: Vec3, b: Vec3, color: u32| {
            let mut pb = PathBuilder::new();
            let ((x0, y0), (x1, y1)) = (to2d(a), to2d(b));
            pb.move_to(x0, y0);
            pb.line_to(x1, y1);
            if let Some(path) = pb.finish() {
                pm.stroke_path(&path, &paint(color), &stroke, Transform::identity(), None)
            }
        };
        if view != View::Top {
            let y = oy + CELL as f32 * 0.93;
            let mut pb = PathBuilder::new();
            pb.move_to(ox, y);
            pb.line_to(ox + CELL as f32, y);
            if let Some(path) = pb.finish() {
                pm.stroke_path(
                    &path,
                    &paint(0xd1d5db),
                    &Stroke {
                        width: 1.0,
                        ..Stroke::default()
                    },
                    Transform::identity(),
                    None,
                )
            }
        }
        let pose = clip.sample(rig, f);
        let w = rig.world(&pose);
        let at = |s: Std| rig.map.get(s).map(|b| Vec3::from(w[b].translation));
        for s in Std::ALL {
            let (Some(par), Some(b)) = (s.parent().and_then(at), at(s)) else {
                continue;
            };
            let color = if s.name().starts_with("l_") {
                0x3b82f6
            } else if s.name().starts_with("r_") {
                0xef4444
            } else {
                0x6b7280
            };
            line(&mut pm, par, b, color);
        }
        if let Some(h) = at(Std::Head) {
            line(&mut pm, h, h + rig.frame.up * 0.1 * rig.height, 0x6b7280)
        }
        if let Some(wpn) = &clip.weapon {
            let hand = at(if wpn.hand == ik::Side::L {
                Std::LHand
            } else {
                Std::RHand
            });
            if let Some(hand) = hand {
                line(&mut pm, hand, ik::weapon_tip(rig, &pose, wpn), 0xeab308)
            }
        }
        let (cx, cy) = to2d(com(rig, &w));
        if let Some(c) = PathBuilder::from_circle(cx, cy, 3.0) {
            pm.fill_path(
                &c,
                &paint(0x16a34a),
                FillRule::Winding,
                Transform::identity(),
                None,
            )
        }
    }
    let png = pm.encode_png().map_err(|e| e.to_string())?;
    let cap = format!(
        "cells L→R, top→bottom: {}",
        frames
            .iter()
            .map(|f| format!("f{f}"))
            .collect::<Vec<_>>()
            .join(" ")
    );
    Ok((png, cap))
}
