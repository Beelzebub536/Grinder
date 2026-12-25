use crate::core::ik::{self, Effector, Goal, Weapon};
use crate::core::rig::Rig;
use crate::core::skeleton::{Pose, Std};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Ease {
    #[default]
    InOut,
    In,
    Out,
    Linear,
    Step,
}

impl Ease {
    pub fn apply(self, t: f32) -> f32 {
        match self {
            Ease::Linear => t,
            Ease::In => t * t,
            Ease::Out => 1.0 - (1.0 - t) * (1.0 - t),
            Ease::InOut => t * t * (3.0 - 2.0 * t),
            Ease::Step => {
                if t >= 1.0 {
                    1.0
                } else {
                    0.0
                }
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Key {
    pub pose: Pose,
    pub edited: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Pin {
    pub eff: Effector,
    pub from: u32,
    pub to: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Clip {
    pub name: String,
    pub fps: u32,
    /// Last frame index; frames are 0..=len.
    pub len: u32,
    pub keys: BTreeMap<u32, Key>,
    /// Ease of the segment starting at that key frame.
    pub eases: BTreeMap<u32, Ease>,
    pub pins: Vec<Pin>,
    pub events: Vec<(String, u32)>,
    pub airborne: Vec<(u32, u32)>,
    pub weapon: Option<Weapon>,
}

impl Clip {
    pub fn new(name: &str, len: u32, fps: u32) -> Clip {
        Clip {
            name: name.into(),
            fps,
            len,
            keys: BTreeMap::new(),
            eases: BTreeMap::new(),
            pins: vec![],
            events: vec![],
            airborne: vec![],
            weapon: None,
        }
    }

    pub fn check_frame(&self, f: u32) -> Result<(), String> {
        if f > self.len {
            Err(format!("f{f} past clip end (len {})", self.len))
        } else {
            Ok(())
        }
    }

    pub fn pinned(&self, e: Effector, f: u32) -> bool {
        self.pins
            .iter()
            .any(|p| p.eff == e && (p.from..=p.to).contains(&f))
    }

    /// Interpolated pose without pins.
    pub fn sample_raw(&self, rig: &Rig, frame: u32) -> Pose {
        let before = self.keys.range(..=frame).next_back();
        let after = self.keys.range(frame..).next();
        match (before, after) {
            (None, None) => rig.rest_pose(),
            (Some((_, k)), None) | (None, Some((_, k))) => k.pose.clone(),
            (Some((&a, ka)), Some((&b, kb))) => {
                if a == b {
                    return ka.pose.clone();
                }
                let t = self
                    .eases
                    .get(&a)
                    .copied()
                    .unwrap_or_default()
                    .apply((frame - a) as f32 / (b - a) as f32);
                let rot = ka
                    .pose
                    .rot
                    .iter()
                    .zip(&kb.pose.rot)
                    .map(|(q0, q1)| {
                        let q1 = if q0.dot(*q1) < 0.0 { -*q1 } else { *q1 };
                        q0.slerp(q1, t).normalize()
                    })
                    .collect();
                Pose {
                    rot,
                    hips_t: ka.pose.hips_t.lerp(kb.pose.hips_t, t),
                }
            }
        }
    }

    pub fn effector_pos(&self, rig: &Rig, pose: &Pose, e: Effector) -> Option<Vec3> {
        match e.joint() {
            Some(s) => rig
                .map
                .get(s)
                .map(|b| rig.world(pose)[b].translation.into()),
            None => self.weapon.as_ref().map(|w| ik::weapon_tip(rig, pose, w)),
        }
    }

    pub fn sample(&self, rig: &Rig, frame: u32) -> Pose {
        let mut p = self.sample_raw(rig, frame);
        let goals: Vec<Goal> = self
            .pins
            .iter()
            .filter(|pin| (pin.from..=pin.to).contains(&frame))
            .filter_map(|pin| {
                self.effector_pos(rig, &self.sample_raw(rig, pin.from), pin.eff)
                    .map(|t| Goal::At(pin.eff, t))
            })
            .collect();
        if goals.is_empty() {
            return p;
        }
        p = ik::solve(rig, &p, &goals, self.weapon.as_ref()).0;
        // a planted foot keeps its orientation too, so toes don't dip into the floor
        for pin in self
            .pins
            .iter()
            .filter(|pin| (pin.from..=pin.to).contains(&frame))
        {
            let foot = match pin.eff {
                Effector::LFoot => Std::LFoot,
                Effector::RFoot => Std::RFoot,
                _ => continue,
            };
            if let Some(b) = rig.map.get(foot) {
                let q = ik::world_rot(rig, &self.sample_raw(rig, pin.from), b);
                ik::set_world_rot(rig, &mut p, b, q);
            }
        }
        p
    }

    pub fn sample_all(&self, rig: &Rig) -> Vec<Pose> {
        (0..=self.len).map(|f| self.sample(rig, f)).collect()
    }

    pub fn is_airborne(&self, f: u32) -> bool {
        self.airborne.iter().any(|(a, b)| (*a..=*b).contains(&f))
    }
}
