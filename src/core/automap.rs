use crate::core::rig::Rig;
use crate::core::skeleton::{Skeleton, Std};
use glam::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mapping {
    pub by_std: [Option<usize>; 21],
}

impl Mapping {
    pub fn get(&self, s: Std) -> Option<usize> {
        self.by_std[s.idx()]
    }
    pub fn set(&mut self, s: Std, bone: usize) {
        self.by_std[s.idx()] = Some(bone)
    }
    pub fn unmapped(&self) -> Vec<Std> {
        Std::ALL
            .into_iter()
            .filter(|s| self.get(*s).is_none())
            .collect()
    }
    pub fn std_of(&self, bone: usize) -> Option<Std> {
        Std::ALL.into_iter().find(|s| self.get(*s) == Some(bone))
    }
}

use Std::*;
type Rules = &'static [(Std, &'static [&'static str])];

const MIXAMO: Rules = &[
    (Hips, &["hips"]),
    (Spine, &["spine"]),
    (Chest, &["spine2", "spine1"]),
    (Neck, &["neck"]),
    (Head, &["head"]),
    (LShoulder, &["leftshoulder"]),
    (LUpperArm, &["leftarm"]),
    (LForeArm, &["leftforearm"]),
    (LHand, &["lefthand"]),
    (RShoulder, &["rightshoulder"]),
    (RUpperArm, &["rightarm"]),
    (RForeArm, &["rightforearm"]),
    (RHand, &["righthand"]),
    (LThigh, &["leftupleg"]),
    (LShin, &["leftleg"]),
    (LFoot, &["leftfoot"]),
    (LToe, &["lefttoebase"]),
    (RThigh, &["rightupleg"]),
    (RShin, &["rightleg"]),
    (RFoot, &["rightfoot"]),
    (RToe, &["righttoebase"]),
];
const UNREAL: Rules = &[
    (Hips, &["pelvis"]),
    (Spine, &["spine_01"]),
    (Chest, &["spine_05", "spine_04", "spine_03", "spine_02"]),
    (Neck, &["neck_01", "neck"]),
    (Head, &["head"]),
    (LShoulder, &["clavicle_l"]),
    (LUpperArm, &["upperarm_l"]),
    (LForeArm, &["lowerarm_l"]),
    (LHand, &["hand_l"]),
    (RShoulder, &["clavicle_r"]),
    (RUpperArm, &["upperarm_r"]),
    (RForeArm, &["lowerarm_r"]),
    (RHand, &["hand_r"]),
    (LThigh, &["thigh_l"]),
    (LShin, &["calf_l"]),
    (LFoot, &["foot_l"]),
    (LToe, &["ball_l"]),
    (RThigh, &["thigh_r"]),
    (RShin, &["calf_r"]),
    (RFoot, &["foot_r"]),
    (RToe, &["ball_r"]),
];
const RIGIFY: Rules = &[
    (Hips, &["def-spine"]),
    (Spine, &["def-spine.001"]),
    (Chest, &["def-spine.003", "def-spine.002"]),
    (Neck, &["def-spine.004"]),
    (Head, &["def-spine.006", "def-spine.005"]),
    (LShoulder, &["def-shoulder.l"]),
    (LUpperArm, &["def-upper_arm.l"]),
    (LForeArm, &["def-forearm.l"]),
    (LHand, &["def-hand.l"]),
    (RShoulder, &["def-shoulder.r"]),
    (RUpperArm, &["def-upper_arm.r"]),
    (RForeArm, &["def-forearm.r"]),
    (RHand, &["def-hand.r"]),
    (LThigh, &["def-thigh.l"]),
    (LShin, &["def-shin.l"]),
    (LFoot, &["def-foot.l"]),
    (LToe, &["def-toe.l"]),
    (RThigh, &["def-thigh.r"]),
    (RShin, &["def-shin.r"]),
    (RFoot, &["def-foot.r"]),
    (RToe, &["def-toe.r"]),
];
const VRM: [&str; 21] = [
    "hips",
    "spine",
    "chest",
    "neck",
    "head",
    "leftShoulder",
    "leftUpperArm",
    "leftLowerArm",
    "leftHand",
    "rightShoulder",
    "rightUpperArm",
    "rightLowerArm",
    "rightHand",
    "leftUpperLeg",
    "leftLowerLeg",
    "leftFoot",
    "leftToes",
    "rightUpperLeg",
    "rightLowerLeg",
    "rightFoot",
    "rightToes",
];

fn norm(name: &str) -> String {
    name.rsplit(':').next().unwrap_or(name).to_lowercase()
}

pub fn automap(sk: &Skeleton, doc: &serde_json::Value, bone_node: &[usize]) -> Mapping {
    let mut m = vrm(doc, bone_node).unwrap_or_default();
    if m.unmapped().len() == 21 {
        let names: Vec<String> = sk.bones.iter().map(|b| norm(&b.name)).collect();
        let find = |cands: &[&str]| cands.iter().find_map(|c| names.iter().position(|n| n == c));
        let standard: Vec<(Std, Vec<&str>)> =
            Std::ALL.iter().map(|s| (*s, vec![s.name()])).collect();
        let sets: Vec<Vec<(Std, Option<usize>)>> = [MIXAMO, UNREAL, RIGIFY]
            .iter()
            .map(|r| r.iter().map(|(s, c)| (*s, find(c))).collect())
            .chain([standard.iter().map(|(s, c)| (*s, find(c))).collect()])
            .collect();
        if let Some(best) = sets
            .into_iter()
            .max_by_key(|s| s.iter().filter(|x| x.1.is_some()).count())
            && best.iter().filter(|x| x.1.is_some()).count() >= 12
        {
            for (s, b) in best {
                if let Some(b) = b {
                    m.set(s, b)
                }
            }
        }
    }
    by_position(sk, &mut m);
    m
}

fn vrm(doc: &serde_json::Value, bone_node: &[usize]) -> Option<Mapping> {
    let ext = doc.get("extensions")?;
    let bone_of = |node: &serde_json::Value| {
        node.as_u64()
            .and_then(|n| bone_node.iter().position(|&b| b == n as usize))
    };
    let mut m = Mapping::default();
    if let Some(hb) = ext
        .pointer("/VRMC_vrm/humanoid/humanBones")
        .and_then(|v| v.as_object())
    {
        for (i, name) in VRM.iter().enumerate() {
            if let Some(b) = hb.get(*name).and_then(|v| bone_of(&v["node"])) {
                m.by_std[i] = Some(b)
            }
        }
    } else {
        let hb = ext
            .pointer("/VRM/humanoid/humanBones")
            .and_then(|v| v.as_array())?;
        for e in hb {
            if let Some(i) = VRM.iter().position(|n| e["bone"] == *n)
                && let Some(b) = bone_of(&e["node"])
            {
                m.by_std[i] = Some(b)
            }
        }
    }
    Some(m)
}

/// Fill unmapped joints from skeleton shape: hips branch into legs (down) and spine (up);
/// chest branches into arms (sideways) and neck (up). Limb bones are the two longest consecutive segments.
fn by_position(sk: &Skeleton, m: &mut Mapping) {
    if m.unmapped().is_empty() {
        return;
    }
    let n = sk.bones.len();
    let pos: Vec<Vec3> = sk
        .world(&sk.rest_rot(), None)
        .iter()
        .map(|a| a.translation.into())
        .collect();
    let mut kids = vec![vec![]; n];
    for (i, b) in sk.bones.iter().enumerate() {
        if let Some(p) = b.parent {
            kids[p].push(i)
        }
    }
    let mut size = vec![1usize; n];
    for i in (0..n).rev() {
        if let Some(p) = sk.bones[i].parent {
            size[p] += size[i]
        }
    }
    let sub_min_y = |i: usize| {
        let mut best = pos[i].y;
        let mut st = vec![i];
        while let Some(x) = st.pop() {
            best = best.min(pos[x].y);
            st.extend(&kids[x]);
        }
        best
    };
    let sub_max_y = |i: usize| {
        let mut best = pos[i].y;
        let mut st = vec![i];
        while let Some(x) = st.pop() {
            best = best.max(pos[x].y);
            st.extend(&kids[x]);
        }
        best
    };
    // follow the heaviest child
    let chain = |start: usize| {
        let mut c = vec![start];
        let mut x = start;
        while let Some(&k) = kids[x].iter().max_by_key(|&&k| size[k]) {
            c.push(k);
            x = k;
        }
        c
    };
    let seg = |c: &[usize], i: usize| pos[c[i]].distance(pos[c[i + 1]]);
    // index of the bone starting the two longest consecutive segments
    let limb_start = |c: &[usize]| {
        (0..c.len().saturating_sub(2))
            .max_by(|&a, &b| (seg(c, a) + seg(c, a + 1)).total_cmp(&(seg(c, b) + seg(c, b + 1))))
    };

    let hips = m
        .get(Hips)
        .unwrap_or_else(|| (0..n).find(|&i| kids[i].len() >= 3).unwrap_or(0));
    let height = pos.iter().map(|p| p.y).fold(f32::MIN, f32::max)
        - pos.iter().map(|p| p.y).fold(f32::MAX, f32::min);
    let legs: Vec<usize> = kids[hips]
        .iter()
        .copied()
        .filter(|&k| sub_min_y(k) < pos[hips].y - 0.3 * height)
        .collect();
    let up = kids[hips]
        .iter()
        .copied()
        .filter(|k| !legs.contains(k))
        .max_by(|&a, &b| sub_max_y(a).total_cmp(&sub_max_y(b)));

    // forward estimate from feet→toes, else glTF +Z; right = fwd × up
    let leg_chains: Vec<Vec<usize>> = legs.iter().map(|&l| chain(l)).collect();
    let mut fwd = Vec3::ZERO;
    for c in &leg_chains {
        if let Some(s) = limb_start(c)
            && c.len() > s + 3
        {
            fwd += pos[c[s + 3]] - pos[c[s + 2]]
        }
    }
    fwd.y = 0.0;
    let fwd = fwd.try_normalize().unwrap_or(Vec3::Z);
    let right = fwd.cross(Vec3::Y);
    let side_r = |i: usize| (pos[i] - pos[hips]).dot(right);

    let put = |m: &mut Mapping, s: Std, b: Option<usize>| {
        // one bone per slot: a short spine must not map one bone to both spine and chest
        if m.get(s).is_none()
            && let Some(b) = b
            && m.std_of(b).is_none()
        {
            m.set(s, b)
        }
    };
    put(m, Hips, Some(hips));
    for c in &leg_chains {
        let Some(s) = limb_start(c) else { continue };
        let r = side_r(c[s]) > 0.0;
        let [t, sh, f, toe] = if r {
            [RThigh, RShin, RFoot, RToe]
        } else {
            [LThigh, LShin, LFoot, LToe]
        };
        put(m, t, Some(c[s]));
        put(m, sh, Some(c[s + 1]));
        put(m, f, Some(c[s + 2]));
        put(m, toe, c.get(s + 3).copied());
    }
    let Some(up) = up else { return };
    // spine chain up to the first branching bone (chest)
    let mut x = up;
    let mut spine_chain = vec![x];
    while kids[x].len() == 1 {
        x = kids[x][0];
        spine_chain.push(x);
    }
    let chest = x;
    put(m, Spine, Some(spine_chain[0]));
    put(m, Chest, Some(chest));
    let neck = kids[chest]
        .iter()
        .copied()
        .filter(|&k| (pos[k] - pos[chest]).dot(right).abs() < 0.05 * height)
        .max_by(|&a, &b| sub_max_y(a).total_cmp(&sub_max_y(b)));
    if let Some(nk) = neck {
        put(m, Neck, Some(nk));
        put(m, Head, kids[nk].iter().copied().max_by_key(|&k| size[k]));
    }
    for &a in kids[chest].iter().filter(|&&k| Some(k) != neck) {
        let c = chain(a);
        let Some(s) = limb_start(&c) else { continue };
        let r = side_r(c[s + 2]) > 0.0;
        let [sh, ua, fa, h] = if r {
            [RShoulder, RUpperArm, RForeArm, RHand]
        } else {
            [LShoulder, LUpperArm, LForeArm, LHand]
        };
        if s > 0 {
            put(m, sh, Some(c[s - 1]))
        }
        put(m, ua, Some(c[s]));
        put(m, fa, Some(c[s + 1]));
        put(m, h, Some(c[s + 2]));
    }
}

/// Unmapped skeleton bones that could be standard joints, as text for the agent.
pub fn describe_unmapped(rig: &Rig) -> String {
    if rig.map.unmapped().is_empty() {
        return String::new();
    }
    let sk = &rig.skeleton;
    let w = rig.rest_world();
    // skip bones under mapped hands/head (fingers, head ends)
    let leafy = |mut i: usize| loop {
        if let Some(LHand | RHand | Head) = rig.map.std_of(i) {
            return true;
        }
        match sk.bones[i].parent {
            Some(p) => i = p,
            None => return false,
        }
    };
    let mut out = String::new();
    for (i, b) in sk.bones.iter().enumerate() {
        if rig.map.std_of(i).is_some() || leafy(i) {
            continue;
        }
        let (f, u, r) = rig.frame.from_world(w[i].translation.into());
        let parent = b.parent.map_or("none", |p| sk.bones[p].name.as_str());
        out += &format!(
            "? {} ({:.0},{:.0},{:.0} cm) parent {}\n",
            b.name,
            f * 100.0,
            u * 100.0,
            r * 100.0,
            parent
        );
    }
    out
}
