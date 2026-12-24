use glam::{Affine3A, Quat, Vec3};
use serde::{Deserialize, Serialize};

/// Standard humanoid joints every rig is mapped onto.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Std {
    Hips,
    Spine,
    Chest,
    Neck,
    Head,
    LShoulder,
    LUpperArm,
    LForeArm,
    LHand,
    RShoulder,
    RUpperArm,
    RForeArm,
    RHand,
    LThigh,
    LShin,
    LFoot,
    LToe,
    RThigh,
    RShin,
    RFoot,
    RToe,
}

const NAMES: [&str; 21] = [
    "hips",
    "spine",
    "chest",
    "neck",
    "head",
    "l_shoulder",
    "l_upperarm",
    "l_forearm",
    "l_hand",
    "r_shoulder",
    "r_upperarm",
    "r_forearm",
    "r_hand",
    "l_thigh",
    "l_shin",
    "l_foot",
    "l_toe",
    "r_thigh",
    "r_shin",
    "r_foot",
    "r_toe",
];

impl Std {
    pub const ALL: [Std; 21] = {
        use Std::*;
        [
            Hips, Spine, Chest, Neck, Head, LShoulder, LUpperArm, LForeArm, LHand, RShoulder,
            RUpperArm, RForeArm, RHand, LThigh, LShin, LFoot, LToe, RThigh, RShin, RFoot, RToe,
        ]
    };

    pub fn idx(self) -> usize {
        self as usize
    }
    pub fn name(self) -> &'static str {
        NAMES[self.idx()]
    }
    pub fn parse(s: &str) -> Option<Std> {
        NAMES.iter().position(|n| *n == s).map(|i| Std::ALL[i])
    }

    pub fn parent(self) -> Option<Std> {
        use Std::*;
        Some(match self {
            Hips => return None,
            Spine | LThigh | RThigh => Hips,
            Chest => Spine,
            Neck | LShoulder | RShoulder => Chest,
            Head => Neck,
            LUpperArm => LShoulder,
            LForeArm => LUpperArm,
            LHand => LForeArm,
            RUpperArm => RShoulder,
            RForeArm => RUpperArm,
            RHand => RForeArm,
            LShin => LThigh,
            LFoot => LShin,
            LToe => LFoot,
            RShin => RThigh,
            RFoot => RShin,
            RToe => RFoot,
        })
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Transform {
    pub t: Vec3,
    pub r: Quat,
    pub s: Vec3,
}

impl Transform {
    pub const IDENTITY: Transform = Transform {
        t: Vec3::ZERO,
        r: Quat::IDENTITY,
        s: Vec3::ONE,
    };
    pub fn to_affine(&self) -> Affine3A {
        Affine3A::from_scale_rotation_translation(self.s, self.r, self.t)
    }
}

#[derive(Clone, Debug)]
pub struct Bone {
    pub name: String,
    pub parent: Option<usize>,
    pub rest: Transform,
}

/// Bones are ordered parent-first. `root_world` carries the armature's parent transform (incl. scale).
#[derive(Clone, Debug)]
pub struct Skeleton {
    pub bones: Vec<Bone>,
    pub root_world: Affine3A,
}

impl Skeleton {
    pub fn rest_rot(&self) -> Vec<Quat> {
        self.bones.iter().map(|b| b.rest.r).collect()
    }

    pub fn world(&self, local_rot: &[Quat], hips_t: Option<(usize, Vec3)>) -> Vec<Affine3A> {
        let mut w: Vec<Affine3A> = Vec::with_capacity(self.bones.len());
        for (i, b) in self.bones.iter().enumerate() {
            let mut l = b.rest;
            l.r = local_rot[i];
            if let Some((h, t)) = hips_t
                && h == i
            {
                l.t = t;
            }
            let parent = b.parent.map_or(self.root_world, |p| w[p]);
            w.push(parent * l.to_affine());
        }
        w
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Pose {
    pub rot: Vec<Quat>,
    pub hips_t: Vec3,
}
