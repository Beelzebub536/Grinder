//! Viewer edits: drag an effector, turn a bone, pin, retime, and describe a frame fix for the AI.
use crate::core::checks::{com, com_out};
use crate::core::clip::{Clip, Key, Pin};
use crate::core::export::inplace_hips;
use crate::core::ik::{self, Effector, Goal};
use crate::core::rig::Rig;
use crate::core::skeleton::{Pose, Std};
use glam::{Quat, Vec3};
use serde_json::{Value, json};

fn in_clip(clip: &Clip, f: u32) -> Result<(), String> {
    if f > clip.len {
        Err(format!("f{f} past clip end (len {})", clip.len))
    } else {
        Ok(())
    }
}

fn pinned(clip: &Clip, e: Effector, f: u32) -> bool {
    clip.pins
        .iter()
        .any(|p| p.eff == e && (p.from..=p.to).contains(&f))
}

/// Move one effector to `target` (world). Grounded or pinned feet and pinned hands stay put;
/// with `balance`, the hips shift so the body stays over its feet.
pub fn drag(
    rig: &Rig,
    clip: &Clip,
    f: u32,
    eff: Effector,
    target: Vec3,
    balance: bool,
) -> Result<Pose, String> {
    in_clip(clip, f)?;
    let start = clip.sample(rig, f);
    if clip.effector_pos(rig, &start, eff).is_none() {
        return Err(format!("{} is not on this rig", eff.name()));
    }
    let (w, rest) = (rig.world(&start), rig.rest_world());
    let up = |v: Vec3| rig.frame.from_world(v).1;
    let mut goals = vec![Goal::At(eff, target)];
    for e in [
        Effector::LFoot,
        Effector::RFoot,
        Effector::LHand,
        Effector::RHand,
    ] {
        let Some(b) = e.joint().and_then(|s| rig.map.get(s)) else {
            continue;
        };
        let p: Vec3 = w[b].translation.into();
        let grounded = matches!(e, Effector::LFoot | Effector::RFoot)
            && up(p) <= up(rest[b].translation.into()) + 0.02;
        if e != eff && (grounded || pinned(clip, e, f)) {
            goals.push(Goal::At(e, p));
        }
    }
    let mut pose = ik::solve(rig, &start, &goals, clip.weapon.as_ref()).0;
    if balance && eff != Effector::Hips {
        for _ in 0..4 {
            let w = rig.world(&pose);
            let (d, dir) = com_out(rig, &w);
            if d < 0.005 {
                break;
            }
            let back = -dir.normalize_or_zero() * d;
            let parent = rig.skeleton.bones[rig.hips()]
                .parent
                .map_or(rig.skeleton.root_world, |p| w[p]);
            pose.hips_t += parent
                .inverse()
                .transform_vector3(rig.frame.dir(back.x, 0.0, back.y));
            pose = ik::solve(rig, &pose, &goals, clip.weapon.as_ref()).0;
        }
    }
    Ok(pose)
}

/// Store a viewer-made pose as the key at `f`.
pub fn set_key(clip: &mut Clip, f: u32, pose: Pose) {
    let k = clip.keys.entry(f).or_insert(Key {
        pose: pose.clone(),
        goals: vec![],
        edited: true,
    });
    k.pose = pose;
    k.edited = true;
    if k.goals.last().map(String::as_str) != Some("edited in viewer") {
        k.goals.push("edited in viewer".into());
    }
}

/// Pose at `f` with one bone's local rotation replaced (rotate gizmo).
pub fn rotate(rig: &Rig, clip: &Clip, f: u32, std: Std, local: Quat) -> Result<Pose, String> {
    in_clip(clip, f)?;
    let b = rig
        .map
        .get(std)
        .ok_or_else(|| format!("{} is not on this rig", std.name()))?;
    if !local.is_finite() || local.length() < 1e-6 {
        return Err("bad rotation".into());
    }
    let mut p = clip.sample(rig, f);
    p.rot[b] = local.normalize();
    Ok(p)
}

/// Unpin `eff`, or pin it over the whole clip.
pub fn toggle_pin(clip: &mut Clip, eff: Effector) {
    let had = clip.pins.iter().any(|p| p.eff == eff);
    clip.pins.retain(|p| p.eff != eff);
    if !had {
        clip.pins.push(Pin {
            eff,
            from: 0,
            to: clip.len,
        });
    }
}

pub fn retime(clip: &mut Clip, from: u32, to: u32) -> Result<(), String> {
    in_clip(clip, to)?;
    if from == to {
        return Ok(());
    }
    if clip.keys.contains_key(&to) {
        return Err(format!("f{to} already has a key"));
    }
    let k = clip
        .keys
        .remove(&from)
        .ok_or_else(|| format!("no key at f{from}"))?;
    clip.keys.insert(to, k);
    if let Some(e) = clip.eases.remove(&from) {
        clip.eases.insert(to, e);
    }
    Ok(())
}

/// The user's net change to frame `f` versus the AI's version, as lines the AI can act on.
pub fn diff(rig: &Rig, ai: Option<&Clip>, cur: &Clip, f: u32) -> String {
    let now = cur.sample(rig, f);
    let was = ai
        .filter(|a| f <= a.len)
        .map_or_else(|| rig.rest_pose(), |a| a.sample(rig, f));
    let pos = |p: Vec3| {
        let (a, b, c) = rig.frame.from_world(p);
        format!("fwd {a:.2} up {b:.2} right {c:.2}")
    };
    let mut out = vec![];
    for e in Effector::NAMES.iter().filter_map(|n| Effector::parse(n)) {
        if let (Some(a), Some(b)) = (
            cur.effector_pos(rig, &now, e),
            cur.effector_pos(rig, &was, e),
        ) && a.distance(b) > 0.01
        {
            out.push(format!("f{f}: {} at {} (was {})", e.name(), pos(a), pos(b)));
        }
    }
    let wn = rig.world(&now);
    let rot = |a: &glam::Affine3A| a.to_scale_rotation_translation().1;
    for s in [
        Std::Hips,
        Std::Spine,
        Std::Chest,
        Std::Neck,
        Std::Head,
        Std::LHand,
        Std::RHand,
        Std::LFoot,
        Std::RFoot,
    ] {
        let Some(b) = rig.map.get(s) else { continue };
        // compare against the parent, so a hand carried by a moved arm doesn't count as turned
        let (local_axis, ang) = (now.rot[b] * was.rot[b].inverse()).to_axis_angle();
        let parent = rig.skeleton.bones[b]
            .parent
            .map_or(rot(&rig.skeleton.root_world), |p| rot(&wn[p]));
        let axis = parent * local_axis;
        let deg = ang.to_degrees();
        if deg > 8.0 && deg < 352.0 {
            // small-angle split onto the character's axes, same signs as the yaw/pitch/roll commands
            let c = |v: Vec3| (axis.dot(v) * deg).round() as i32;
            let fr = &rig.frame;
            out.push(format!(
                "f{f}: {} turned yaw {} pitch {} roll {} (vs your version)",
                s.name(),
                c(fr.up),
                c(fr.right),
                c(fr.fwd)
            ));
        }
    }
    if out.is_empty() {
        format!("f{f}: no change")
    } else {
        out.join("\n")
    }
}

/// Everything the page needs to draw a clip: per-frame bone rotations, hips (with and without
/// travel), joint positions, weapon tip, centre of mass and how far it is off balance.
pub fn frame_data(rig: &Rig, clip: &Clip) -> Value {
    let poses = clip.sample_all(rig);
    let mapped: Vec<Option<usize>> = Std::ALL.iter().map(|s| rig.map.get(*s)).collect();
    let v3 = |v: Vec3| json!([v.x, v.y, v.z]);
    let worlds: Vec<_> = poses.iter().map(|p| rig.world(p)).collect();
    json!({
        "nodes": mapped.iter().map(|b| b.map_or(-1, |b| rig.bone_node[b] as i64)).collect::<Vec<_>>(),
        "hipsNode": rig.bone_node[rig.hips()],
        "rot": poses.iter().map(|p| mapped.iter().map(|b| b.map(|b| p.rot[b].to_array())).collect::<Vec<_>>()).collect::<Vec<_>>(),
        "hips": poses.iter().map(|p| v3(p.hips_t)).collect::<Vec<_>>(),
        "hipsInPlace": inplace_hips(rig, &poses).into_iter().map(v3).collect::<Vec<_>>(),
        "joints": worlds.iter().map(|w| mapped.iter().map(|b| b.map(|b| v3(w[b].translation.into()))).collect::<Vec<_>>()).collect::<Vec<_>>(),
        "tip": clip.weapon.as_ref().map(|wp| poses.iter().map(|p| v3(ik::weapon_tip(rig, p, wp))).collect::<Vec<_>>()),
        "com": worlds.iter().map(|w| v3(com(rig, w))).collect::<Vec<_>>(),
        "out": worlds.iter().enumerate().map(|(f, w)| if clip.is_airborne(f as u32) { 0.0 } else { com_out(rig, w).0 }).collect::<Vec<_>>(),
    })
}
