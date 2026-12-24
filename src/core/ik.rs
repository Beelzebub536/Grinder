use crate::core::rig::Rig;
use crate::core::skeleton::{Pose, Std};
use glam::{Affine3A, Quat, Vec3};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Effector {
    Hips,
    Chest,
    Head,
    LHand,
    RHand,
    LFoot,
    RFoot,
    WeaponTip,
}

const EFF: [(&str, Effector); 8] = [
    ("hips", Effector::Hips),
    ("chest", Effector::Chest),
    ("head", Effector::Head),
    ("lhand", Effector::LHand),
    ("rhand", Effector::RHand),
    ("lfoot", Effector::LFoot),
    ("rfoot", Effector::RFoot),
    ("weapon_tip", Effector::WeaponTip),
];

impl Effector {
    pub const NAMES: [&str; 8] = [
        "hips",
        "chest",
        "head",
        "lhand",
        "rhand",
        "lfoot",
        "rfoot",
        "weapon_tip",
    ];
    pub fn parse(s: &str) -> Option<Effector> {
        EFF.iter().find(|e| e.0 == s).map(|e| e.1)
    }
    pub fn name(self) -> &'static str {
        EFF.iter().find(|e| e.1 == self).unwrap().0
    }
    /// The standard joint whose position is this effector (None for the weapon tip).
    pub fn joint(self) -> Option<Std> {
        Some(match self {
            Effector::Hips => Std::Hips,
            Effector::Chest => Std::Chest,
            Effector::Head => Std::Head,
            Effector::LHand => Std::LHand,
            Effector::RHand => Std::RHand,
            Effector::LFoot => Std::LFoot,
            Effector::RFoot => Std::RFoot,
            Effector::WeaponTip => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Side {
    L,
    R,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Weapon {
    pub hand: Side,
    pub length: f32,
}

#[derive(Clone, Debug)]
pub enum Goal {
    At(Effector, Vec3),
    /// Bend direction (world) for LShin/RShin/LForeArm/RForeArm.
    Pole(Std, Vec3),
    /// Point the hand (knuckles) in a world direction.
    Face(Side, Vec3),
    WeaponAim(Vec3),
    /// Rotation about character axes, relative to the parent, replacing the bone's rest rotation.
    Rot(Std, Quat),
}

fn rot_of(a: &Affine3A) -> Quat {
    a.to_scale_rotation_translation().1
}
fn pos(w: &[Affine3A], i: usize) -> Vec3 {
    w[i].translation.into()
}

/// Rotate bone `b` by a world-space delta `q`.
fn rotate_world(rig: &Rig, pose: &mut Pose, b: usize, q: Quat) {
    let w = rig.world(pose);
    let pw = rig.skeleton.bones[b]
        .parent
        .map_or(rot_of(&rig.skeleton.root_world), |p| rot_of(&w[p]));
    pose.rot[b] = (pw.inverse() * q * pw * pose.rot[b]).normalize();
}

/// Rotate bone `b` so the point `from` (child of it) moves toward `to`, about b's joint.
fn aim(rig: &Rig, pose: &mut Pose, b: usize, from: Vec3, to: Vec3) {
    let o = pos(&rig.world(pose), b);
    if let (Some(a), Some(c)) = ((from - o).try_normalize(), (to - o).try_normalize()) {
        rotate_world(rig, pose, b, Quat::from_rotation_arc(a, c));
    }
}

/// The hand's pointing axis (toward its fingers in rest, else along the forearm), carried by the hand's rotation.
pub fn hand_dir(rig: &Rig, w: &[Affine3A], side: Side) -> Vec3 {
    let (h, f) = match side {
        Side::L => (Std::LHand, Std::LForeArm),
        Side::R => (Std::RHand, Std::RForeArm),
    };
    let (Some(h), Some(f)) = (rig.map.get(h), rig.map.get(f)) else {
        return rig.frame.fwd;
    };
    let rest = rig.rest_world();
    let kids: Vec<Vec3> = rig
        .skeleton
        .bones
        .iter()
        .enumerate()
        .filter(|(_, b)| b.parent == Some(h))
        .map(|(i, _)| pos(&rest, i))
        .collect();
    let d = if kids.is_empty() {
        pos(&rest, h) - pos(&rest, f)
    } else {
        kids.iter().sum::<Vec3>() / kids.len() as f32 - pos(&rest, h)
    };
    let local = rot_of(&rest[h]).inverse() * d;
    (rot_of(&w[h]) * local)
        .try_normalize()
        .unwrap_or(rig.frame.fwd)
}

pub fn weapon_tip(rig: &Rig, pose: &Pose, wpn: &Weapon) -> Vec3 {
    let w = rig.world(pose);
    let h = rig
        .map
        .get(if wpn.hand == Side::L {
            Std::LHand
        } else {
            Std::RHand
        })
        .unwrap_or(0);
    pos(&w, h) + hand_dir(rig, &w, wpn.hand) * wpn.length
}

fn limb(e: Effector) -> Option<[Std; 3]> {
    Some(match e {
        Effector::LHand => [Std::LUpperArm, Std::LForeArm, Std::LHand],
        Effector::RHand => [Std::RUpperArm, Std::RForeArm, Std::RHand],
        Effector::LFoot => [Std::LThigh, Std::LShin, Std::LFoot],
        Effector::RFoot => [Std::RThigh, Std::RShin, Std::RFoot],
        _ => return None,
    })
}

/// Analytic two-bone IK. Returns how far out of reach the target is (0 if reachable).
/// `end` gives the chain's current end point (the wrist/ankle, or a weapon tip rigid to the forearm).
fn two_bone(
    rig: &Rig,
    pose: &mut Pose,
    [a, b]: [usize; 2],
    end: &dyn Fn(&Pose) -> Vec3,
    t: Vec3,
    pole: Vec3,
) -> f32 {
    let w = rig.world(pose);
    let (pa, pb, pc) = (pos(&w, a), pos(&w, b), end(pose));
    let (l1, l2) = (pa.distance(pb), pb.distance(pc));
    let to = t - pa;
    let dist = to.length();
    let miss = (dist - (l1 + l2)).max(0.0);
    let d = dist.max((l1 - l2).abs() + 1e-4).min(l1 + l2 - 1e-4);
    let dir = to.try_normalize().unwrap_or(rig.frame.fwd);
    let bend = (pole - dir * pole.dot(dir))
        .try_normalize()
        .or_else(|| {
            let cur = pb - pa;
            (cur - dir * cur.dot(dir)).try_normalize()
        })
        .unwrap_or(dir.any_orthonormal_vector());
    let cos_a = ((l1 * l1 + d * d - l2 * l2) / (2.0 * l1 * d)).clamp(-1.0, 1.0);
    let mid = pa + dir * (l1 * cos_a) + bend * (l1 * (1.0 - cos_a * cos_a).sqrt());
    let goal = pa + dir * d;
    aim(rig, pose, a, pb, mid);
    // twist the upper bone about its own axis so the joint bends about its natural hinge
    let axis = (mid - pa).normalize();
    if let (Some(h), Some(n)) = (
        hinge_now(rig, pose, a),
        (mid - pa).cross(goal - mid).try_normalize(),
    ) {
        let (hp, np) = (
            (h - axis * h.dot(axis)).try_normalize(),
            (n - axis * n.dot(axis)).try_normalize(),
        );
        if let (Some(hp), Some(np)) = (hp, np) {
            let ang = hp.cross(np).dot(axis).atan2(hp.dot(np));
            rotate_world(rig, pose, a, Quat::from_axis_angle(axis, ang));
        }
    }
    let pc_now = end(pose);
    aim(rig, pose, b, pc_now, goal);
    miss
}

/// Natural bend axis of a limb's upper bone (rest, character frame) carried by its current rotation.
/// Positive bend about it = knee/elbow flexing the natural way.
pub fn hinge_rest(rig: &Rig, upper: usize) -> Option<Vec3> {
    let f = &rig.frame;
    let s = rig.map.std_of(upper)?;
    Some(match s {
        Std::LThigh | Std::RThigh => -f.right,
        Std::LUpperArm => -f.up,
        Std::RUpperArm => f.up,
        _ => return None,
    })
}

pub fn hinge_now(rig: &Rig, pose: &Pose, upper: usize) -> Option<Vec3> {
    let h = hinge_rest(rig, upper)?;
    let (rest, w) = (rig.rest_world(), rig.world(pose));
    Some(rot_of(&w[upper]) * rot_of(&rest[upper]).inverse() * h)
}

/// Set bone `b`'s world rotation to `q`.
pub fn set_world_rot(rig: &Rig, pose: &mut Pose, b: usize, q: Quat) {
    let cur = rot_of(&rig.world(pose)[b]);
    rotate_world(rig, pose, b, q * cur.inverse());
}

pub fn world_rot(rig: &Rig, pose: &Pose, b: usize) -> Quat {
    rot_of(&rig.world(pose)[b])
}

pub fn solve(
    rig: &Rig,
    start: &Pose,
    goals: &[Goal],
    weapon: Option<&Weapon>,
) -> (Pose, Vec<String>) {
    let mut p = start.clone();
    let mut warn = vec![];
    let bone = |s: Std| rig.map.get(s);
    let rest = rig.rest_world();
    let f = &rig.frame;

    for g in goals {
        let missing = match g {
            Goal::Rot(s, _) | Goal::Pole(s, _) => bone(*s).is_none().then_some(*s),
            Goal::At(Effector::Chest, _) => [Std::Spine, Std::Chest]
                .into_iter()
                .find(|s| bone(*s).is_none()),
            Goal::At(Effector::Head, _) => [Std::Neck, Std::Head]
                .into_iter()
                .find(|s| bone(*s).is_none()),
            _ => None,
        };
        if let Some(s) = missing {
            warn.push(format!("{} is not on this rig, goal ignored", s.name()));
        }
        if let Goal::Rot(s, q) = g
            && let Some(b) = bone(*s)
        {
            let pw = rig.skeleton.bones[b]
                .parent
                .map_or(rot_of(&rig.skeleton.root_world), |pi| rot_of(&rest[pi]));
            p.rot[b] = (pw.inverse() * *q * pw * rig.skeleton.bones[b].rest.r).normalize();
        }
    }
    for g in goals {
        let Goal::At(e, t) = *g else { continue };
        match e {
            Effector::Hips => {
                let h = rig.hips();
                let w = rig.world(&p);
                let pw = rig.skeleton.bones[h]
                    .parent
                    .map_or(rig.skeleton.root_world, |pi| w[pi]);
                p.hips_t = pw.inverse().transform_point3(t);
            }
            Effector::Chest | Effector::Head => {
                let (root, j) = if e == Effector::Chest {
                    (Std::Spine, Std::Chest)
                } else {
                    (Std::Neck, Std::Head)
                };
                if let (Some(r), Some(j)) = (bone(root), bone(j)) {
                    let cur = pos(&rig.world(&p), j);
                    aim(rig, &mut p, r, cur, t);
                }
            }
            _ => {}
        }
    }
    let pole_of = |s: Std| {
        goals.iter().find_map(|g| match g {
            Goal::Pole(ps, d) if *ps == s => Some(*d),
            _ => None,
        })
    };
    let face_of = |side: Side| {
        goals.iter().find_map(|g| match g {
            Goal::Face(s, d) if *s == side => Some(*d),
            Goal::WeaponAim(d) if weapon.is_some_and(|w| w.hand == side) => Some(*d),
            _ => None,
        })
    };
    let set_face = |p: &mut Pose, side: Side, d: Vec3| {
        let h = bone(if side == Side::L {
            Std::LHand
        } else {
            Std::RHand
        });
        if let (Some(h), Some(d)) = (h, d.try_normalize()) {
            let cur = hand_dir(rig, &rig.world(p), side);
            rotate_world(rig, p, h, Quat::from_rotation_arc(cur, d));
        }
    };
    for g in goals {
        let Goal::At(e, t) = *g else { continue };
        let (chain_e, side) = match e {
            Effector::WeaponTip => match weapon {
                Some(w) => (
                    if w.hand == Side::L {
                        Effector::LHand
                    } else {
                        Effector::RHand
                    },
                    Some(w.hand),
                ),
                None => {
                    warn.push("weapon_tip needs a weapon (weapon rhand <length>)".into());
                    continue;
                }
            },
            _ => (e, None),
        };
        let Some(stds) = limb(chain_e) else { continue };
        let Some(ids) = stds.iter().map(|s| bone(*s)).collect::<Option<Vec<_>>>() else {
            warn.push(format!("{} has no mapped limb", e.name()));
            continue;
        };
        let default_pole = match stds[1] {
            Std::LShin | Std::RShin => f.fwd,
            _ => (f.up * -0.5 - f.fwd * 0.5).normalize(),
        };
        let pole = pole_of(stds[1]).unwrap_or(default_pole);
        let ids = [ids[0], ids[1], ids[2]];
        let miss = match (e, weapon, side) {
            (Effector::WeaponTip, Some(w), Some(side)) => {
                match face_of(side).and_then(|d| d.try_normalize()) {
                    // blade direction given: the hand goes to tip - blade, then the wrist turns the blade
                    Some(d) => {
                        let c = ids[2];
                        two_bone(
                            rig,
                            &mut p,
                            [ids[0], ids[1]],
                            &|q: &Pose| pos(&rig.world(q), c),
                            t - d * w.length,
                            pole,
                        )
                    }
                    // otherwise the blade is rigid to the forearm, so it is the chain's second segment
                    None => two_bone(
                        rig,
                        &mut p,
                        [ids[0], ids[1]],
                        &|q: &Pose| weapon_tip(rig, q, w),
                        t,
                        pole,
                    ),
                }
            }
            _ => {
                let c = ids[2];
                two_bone(
                    rig,
                    &mut p,
                    [ids[0], ids[1]],
                    &|q: &Pose| pos(&rig.world(q), c),
                    t,
                    pole,
                )
            }
        };
        if miss > 0.005 {
            warn.push(format!("{} out of reach by {:.2}m", e.name(), miss))
        }
    }
    for side in [Side::L, Side::R] {
        if let Some(d) = face_of(side) {
            set_face(&mut p, side, d)
        }
    }
    (p, warn)
}
