use crate::core::automap::Mapping;
use crate::core::skeleton::Std;
use glam::{Affine3A, Quat, Vec3};
use serde::{Deserialize, Serialize};

/// The character's own axes in world space (unit vectors) and its ground origin.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct CharFrame {
    pub fwd: Vec3,
    pub up: Vec3,
    pub right: Vec3,
    pub origin: Vec3,
}

impl CharFrame {
    pub fn to_world(&self, fwd: f32, up: f32, right: f32) -> Vec3 {
        self.origin + self.fwd * fwd + self.up * up + self.right * right
    }
    pub fn dir(&self, fwd: f32, up: f32, right: f32) -> Vec3 {
        self.fwd * fwd + self.up * up + self.right * right
    }
    pub fn from_world(&self, p: Vec3) -> (f32, f32, f32) {
        let d = p - self.origin;
        (d.dot(self.fwd), d.dot(self.up), d.dot(self.right))
    }
    /// Degrees. yaw+ turns left (about up); pitch+ (about right) swings a hanging limb forward but tilts an upright spine back; roll+ about fwd.
    pub fn rot(&self, yaw: f32, pitch: f32, roll: f32) -> Quat {
        Quat::from_axis_angle(self.up, yaw.to_radians())
            * Quat::from_axis_angle(self.right, pitch.to_radians())
            * Quat::from_axis_angle(self.fwd, roll.to_radians())
    }
}

pub fn detect(rest: &[Affine3A], map: &Mapping) -> CharFrame {
    let p = |s: Std| map.get(s).map(|i| Vec3::from(rest[i].translation));
    let mut fwd = Vec3::ZERO;
    for (f, t) in [(Std::LFoot, Std::LToe), (Std::RFoot, Std::RToe)] {
        if let (Some(f), Some(t)) = (p(f), p(t)) {
            fwd += t - f
        }
    }
    fwd.y = 0.0;
    let fwd = fwd.try_normalize().unwrap_or(Vec3::Z);
    let up = Vec3::Y;
    let floor = [Std::LFoot, Std::LToe, Std::RFoot, Std::RToe]
        .iter()
        .filter_map(|s| p(*s))
        .map(|v| v.y)
        .fold(f32::MAX, f32::min);
    let floor = if floor == f32::MAX {
        rest.iter()
            .map(|a| a.translation.y)
            .fold(f32::MAX, f32::min)
    } else {
        floor
    };
    let mid = match (p(Std::LFoot), p(Std::RFoot)) {
        (Some(a), Some(b)) => (a + b) * 0.5,
        _ => p(Std::Hips).unwrap_or(Vec3::ZERO),
    };
    CharFrame {
        fwd,
        up,
        right: fwd.cross(up),
        origin: Vec3::new(mid.x, floor, mid.z),
    }
}
