#![allow(dead_code)]
//! Test fixture: a 1.80 m T-pose humanoid GLB, facing +Z, Y up.
use grinder::core::export::pack_glb;
use serde_json::json;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq)]
pub enum Naming {
    Standard,
    Mixamo,
    Unreal,
    Gibberish,
}

#[derive(Clone, Copy)]
pub struct Opts {
    pub naming: Naming,
    pub scale: f32,
    pub skin: bool,
    pub toes: bool,
    pub extra_joints: usize,
    /// Parent node rotated 180° about Y (character faces -Z).
    pub flipped: bool,
    /// Drop the head_end joint and make the mesh reach the head top instead.
    pub no_head_end: bool,
    /// Declare compression extensions as required (like a meshopt-optimized game build).
    pub compressed_ext: bool,
    /// One spine bone only: neck and shoulders hang off the spine.
    pub no_chest: bool,
}

impl Default for Opts {
    fn default() -> Self {
        Opts {
            naming: Naming::Standard,
            scale: 1.0,
            skin: true,
            toes: true,
            extra_joints: 0,
            flipped: false,
            no_head_end: false,
            compressed_ext: false,
            no_chest: false,
        }
    }
}

// (standard, mixamo, unreal, parent index, world position)
type Joint = (
    &'static str,
    &'static str,
    &'static str,
    Option<usize>,
    [f32; 3],
);
static J: &[Joint] = &[
    ("hips", "Hips", "pelvis", None, [0.0, 0.95, 0.0]),
    ("spine", "Spine", "spine_01", Some(0), [0.0, 1.05, 0.0]),
    ("chest", "Spine1", "spine_02", Some(1), [0.0, 1.25, 0.0]),
    ("neck", "Neck", "neck_01", Some(2), [0.0, 1.50, 0.0]),
    ("head", "Head", "head", Some(3), [0.0, 1.60, 0.0]),
    (
        "head_end",
        "HeadTop_End",
        "head_end",
        Some(4),
        [0.0, 1.80, 0.0],
    ),
    (
        "l_shoulder",
        "LeftShoulder",
        "clavicle_l",
        Some(2),
        [0.05, 1.45, 0.0],
    ),
    (
        "l_upperarm",
        "LeftArm",
        "upperarm_l",
        Some(6),
        [0.18, 1.45, 0.0],
    ),
    (
        "l_forearm",
        "LeftForeArm",
        "lowerarm_l",
        Some(7),
        [0.45, 1.45, 0.0],
    ),
    ("l_hand", "LeftHand", "hand_l", Some(8), [0.70, 1.45, 0.0]),
    (
        "l_finger1",
        "LeftHandIndex1",
        "index_01_l",
        Some(9),
        [0.78, 1.45, 0.0],
    ),
    (
        "l_finger2",
        "LeftHandIndex2",
        "index_02_l",
        Some(10),
        [0.82, 1.45, 0.0],
    ),
    (
        "r_shoulder",
        "RightShoulder",
        "clavicle_r",
        Some(2),
        [-0.05, 1.45, 0.0],
    ),
    (
        "r_upperarm",
        "RightArm",
        "upperarm_r",
        Some(12),
        [-0.18, 1.45, 0.0],
    ),
    (
        "r_forearm",
        "RightForeArm",
        "lowerarm_r",
        Some(13),
        [-0.45, 1.45, 0.0],
    ),
    (
        "r_hand",
        "RightHand",
        "hand_r",
        Some(14),
        [-0.70, 1.45, 0.0],
    ),
    (
        "l_thigh",
        "LeftUpLeg",
        "thigh_l",
        Some(0),
        [0.10, 0.92, 0.0],
    ),
    ("l_shin", "LeftLeg", "calf_l", Some(16), [0.10, 0.50, 0.0]),
    ("l_foot", "LeftFoot", "foot_l", Some(17), [0.10, 0.08, 0.0]),
    (
        "l_toe",
        "LeftToeBase",
        "ball_l",
        Some(18),
        [0.10, 0.0, 0.14],
    ),
    (
        "r_thigh",
        "RightUpLeg",
        "thigh_r",
        Some(0),
        [-0.10, 0.92, 0.0],
    ),
    ("r_shin", "RightLeg", "calf_r", Some(20), [-0.10, 0.50, 0.0]),
    (
        "r_foot",
        "RightFoot",
        "foot_r",
        Some(21),
        [-0.10, 0.08, 0.0],
    ),
    (
        "r_toe",
        "RightToeBase",
        "ball_r",
        Some(22),
        [-0.10, 0.0, 0.14],
    ),
];

pub fn build(o: Opts) -> Vec<u8> {
    let joints: Vec<_> = J
        .iter()
        .filter(|j| {
            (o.toes || !j.0.ends_with("_toe"))
                && !(o.no_head_end && j.0 == "head_end")
                && !(o.no_chest && j.0 == "chest")
        })
        .collect();
    let idx_of = |orig: usize| joints.iter().position(|j| std::ptr::eq(*j, &J[orig]));
    // nearest kept ancestor
    let parent = |j: &Joint| {
        let mut p = j.3;
        while let Some(pi) = p.filter(|&pi| idx_of(pi).is_none()) {
            p = J[pi].3;
        }
        p
    };
    let k = 1.0 / o.scale;
    let mut nodes = vec![];
    // node 0 = armature parent, node 1 = mesh, joints start at 2
    let mut bin: Vec<u8> = vec![];
    let push = |bin: &mut Vec<u8>, data: &[u8]| {
        let off = bin.len();
        bin.extend_from_slice(data);
        while !bin.len().is_multiple_of(4) {
            bin.push(0)
        }
        (off, data.len())
    };
    for (i, j) in joints.iter().enumerate() {
        let name = match o.naming {
            Naming::Standard => j.0.to_string(),
            Naming::Mixamo => format!("mixamorig:{}", j.1),
            Naming::Unreal => j.2.to_string(),
            Naming::Gibberish => format!("Bone_{i:03}"),
        };
        let pw = parent(j).map_or([0.0; 3], |p| J[p].4);
        let t: Vec<f32> = (0..3).map(|a| (j.4[a] - pw[a]) * k).collect();
        let children: Vec<usize> = joints
            .iter()
            .enumerate()
            .filter(|(_, c)| parent(c).and_then(idx_of) == Some(i))
            .map(|(ci, _)| ci + 2)
            .collect();
        let mut n = json!({"name": name, "translation": t});
        if !children.is_empty() {
            n["children"] = json!(children);
        }
        nodes.push(n);
    }
    let extra_start = joints.len() + 2;
    for e in 0..o.extra_joints {
        nodes.push(json!({"name": format!("extra_{e}"), "translation": [0.0, 0.001, 0.0]}));
    }
    let mut root = json!({"name": "Armature", "children": [2]});
    if o.scale != 1.0 {
        root["scale"] = json!(vec![o.scale; 3]);
    }
    if o.flipped {
        root["rotation"] = json!([0.0, 1.0, 0.0, 0.0]);
    }
    if o.extra_joints > 0 {
        let c = nodes[0]["children"].as_array_mut().unwrap();
        c.extend((extra_start..extra_start + o.extra_joints).map(|n| json!(n)));
    }
    let mut all = vec![root, json!({"name": "Body", "mesh": 0})];
    all.extend(nodes);
    let njoints = joints.len() + o.extra_joints;

    // mesh: one triangle bound to hips
    let top = if o.no_head_end { 1.8 } else { 1.0 };
    let pos: Vec<f32> = vec![0.0, 0.9, 0.0, 0.1, top, 0.0, -0.1, top, 0.0];
    let (po, pl) = push(&mut bin, bytemuck(&pos));
    let jts: Vec<u8> = vec![0; 12];
    let (jo, jl) = push(&mut bin, &jts);
    let w: Vec<f32> = [1.0, 0.0, 0.0, 0.0].repeat(3);
    let (wo, wl) = push(&mut bin, bytemuck(&w));
    // inverse bind matrices: world rest is translation only (T-pose, identity rotations)
    let mut ibm: Vec<f32> = vec![];
    for j in 0..njoints {
        let p = if j < joints.len() {
            joints[j].4
        } else {
            [0.0; 3]
        };
        ibm.extend_from_slice(&[
            1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., -p[0], -p[1], -p[2], 1.,
        ]);
    }
    // skin joints listed in reverse order to exercise parent-first sorting
    let joint_nodes: Vec<usize> = (2..2 + njoints).rev().collect();
    let ibm_rev: Vec<f32> = ibm.chunks(16).rev().flatten().copied().collect();
    let (io2, il2) = push(&mut bin, bytemuck(&ibm_rev));

    let mut doc = json!({
        "asset": {"version": "2.0"},
        "scene": 0,
        "scenes": [{"nodes": [0, 1]}],
        "nodes": all,
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "JOINTS_0": 1, "WEIGHTS_0": 2}}]}],
        "buffers": [{"byteLength": bin.len()}],
        "bufferViews": [
            {"buffer": 0, "byteOffset": po, "byteLength": pl},
            {"buffer": 0, "byteOffset": jo, "byteLength": jl},
            {"buffer": 0, "byteOffset": wo, "byteLength": wl},
            {"buffer": 0, "byteOffset": io2, "byteLength": il2}
        ],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "min": [-0.1, 0.9, 0.0], "max": [0.1, top, 0.0]},
            {"bufferView": 1, "componentType": 5121, "count": 3, "type": "VEC4"},
            {"bufferView": 2, "componentType": 5126, "count": 3, "type": "VEC4"},
            {"bufferView": 3, "componentType": 5126, "count": njoints, "type": "MAT4"}
        ]
    });
    if o.compressed_ext {
        let ext = json!([
            "EXT_meshopt_compression",
            "EXT_texture_webp",
            "KHR_mesh_quantization"
        ]);
        doc["extensionsUsed"] = ext.clone();
        doc["extensionsRequired"] = ext;
        // mark mesh and bind-matrix views as meshopt-compressed (data stays readable for the test)
        for v in doc["bufferViews"].as_array_mut().unwrap() {
            v["extensions"] = json!({"EXT_meshopt_compression": {"buffer": 0, "byteLength": 4, "byteStride": 4, "count": 1, "mode": "ATTRIBUTES"}});
        }
    }
    if o.skin {
        doc["skins"] = json!([{"joints": joint_nodes, "inverseBindMatrices": 3}]);
        doc["nodes"][1]["skin"] = json!(0);
    }
    pack_glb(&serde_json::to_vec(&doc).unwrap(), &bin)
}

fn bytemuck(v: &[f32]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, v.len() * 4) }
}

pub fn write_tmp(bytes: Vec<u8>) -> PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!("grinder-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(format!(
        "m{}.glb",
        N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    ));
    std::fs::write(&p, bytes).unwrap();
    p
}

pub fn load(o: Opts) -> grinder::core::rig::Rig {
    grinder::core::rig::load_glb(&write_tmp(build(o)))
        .map_err(|e| e.to_string())
        .unwrap()
}
