use crate::core::automap::Mapping;
use crate::core::frame::CharFrame;
use crate::core::skeleton::{Bone, Pose, Skeleton, Transform};
use anyhow::{Context, bail};
use glam::{Affine3A, Quat, Vec3};
use std::path::{Path, PathBuf};

const MAX_FILE: u64 = 256 * 1024 * 1024;
const MAX_BONES: usize = 1024;

pub struct Rig {
    pub skeleton: Skeleton,
    pub map: Mapping,
    pub frame: CharFrame,
    pub height: f32,
    pub source: PathBuf,
    pub doc: serde_json::Value,
    pub bin: Vec<u8>,
    pub bone_node: Vec<usize>,
}

impl Rig {
    pub fn rest_world(&self) -> Vec<Affine3A> {
        self.skeleton.world(&self.skeleton.rest_rot(), None)
    }
    /// Hips bone index (bone 0 when unmapped: the skeleton root).
    pub fn hips(&self) -> usize {
        self.map.get(crate::core::skeleton::Std::Hips).unwrap_or(0)
    }
    pub fn rest_pose(&self) -> Pose {
        Pose {
            rot: self.skeleton.rest_rot(),
            hips_t: self.skeleton.bones[self.hips()].rest.t,
        }
    }
    pub fn world(&self, p: &Pose) -> Vec<Affine3A> {
        self.skeleton.world(&p.rot, Some((self.hips(), p.hips_t)))
    }
}

pub fn load_glb(path: &Path) -> anyhow::Result<Rig> {
    // unvalidated parsing (compressed game builds) may hit indexing panics on broken files
    std::panic::catch_unwind(|| load_inner(path))
        .unwrap_or_else(|_| bail!("not a valid glTF/GLB file"))
}

fn load_inner(path: &Path) -> anyhow::Result<Rig> {
    let size = std::fs::metadata(path)
        .with_context(|| format!("can't read {}", path.display()))?
        .len();
    if size > MAX_FILE {
        bail!("file too large ({} MiB, max 256)", size >> 20);
    }
    let bytes = std::fs::read(path)?;
    // keep the raw JSON so unknown extensions (VRM, materials) survive export
    let json: serde_json::Value = if bytes.starts_with(b"glTF") && bytes.len() >= 20 {
        let n = u32::from_le_bytes(bytes[12..16].try_into()?) as usize;
        serde_json::from_slice(bytes.get(20..20 + n).context("truncated GLB")?)?
    } else {
        serde_json::from_slice(&bytes).context("not a valid glTF/GLB file")?
    };
    // game builds often require meshopt/webp/quantization; the skeleton is plain JSON, so read it anyway
    let compressed = json["extensionsRequired"]
        .as_array()
        .is_some_and(|a| !a.is_empty());
    let g = match gltf::Gltf::from_slice(&bytes) {
        Ok(g) => g,
        Err(_) if compressed => gltf::Gltf::from_slice_without_validation(&bytes)
            .context("not a valid glTF/GLB file")?,
        Err(_) => bail!("not a valid glTF/GLB file"),
    };
    let doc = &g.document;

    let skin = doc
        .skins()
        .max_by_key(|s| s.joints().count())
        .context("model has no skeleton — rig it first (e.g. Mesh2Motion)")?;
    let joints: Vec<usize> = skin.joints().map(|n| n.index()).collect();
    if joints.is_empty() {
        bail!("model has no skeleton — rig it first (e.g. Mesh2Motion)");
    }
    if joints.len() > MAX_BONES {
        bail!("too many bones ({}, max {MAX_BONES})", joints.len());
    }

    let n = doc.nodes().count();
    let mut parent = vec![None; n];
    for node in doc.nodes() {
        for c in node.children() {
            if parent[c.index()].replace(node.index()).is_some() {
                bail!("invalid node tree (node {} has two parents)", c.index());
            }
        }
    }
    // a cycle would make every walk up the tree loop forever
    for start in 0..n {
        let (mut i, mut steps) = (start, 0);
        while let Some(p) = parent[i] {
            i = p;
            steps += 1;
            if steps > n {
                bail!("invalid node tree (cycle)");
            }
        }
    }
    let local: Vec<Transform> = doc
        .nodes()
        .map(|node| {
            let (t, r, s) = node.transform().decomposed();
            Transform {
                t: Vec3::from(t),
                r: Some(Quat::from_array(r).normalize())
                    .filter(|q| q.is_finite())
                    .unwrap_or(Quat::IDENTITY),
                s: Vec3::from(s),
            }
        })
        .collect();
    let world_of = |mut i: usize| {
        let mut m = Affine3A::IDENTITY;
        loop {
            m = local[i].to_affine() * m;
            match parent[i] {
                Some(p) => i = p,
                None => return m,
            }
        }
    };
    let depth = |mut i: usize| {
        let mut d = 0;
        while let Some(p) = parent[i] {
            d += 1;
            i = p;
        }
        d
    };

    // parent-first order: sort skin joints by depth in the node tree
    let mut order = joints.clone();
    order.sort_by_key(|&j| (depth(j), j));
    let bone_of = |node: usize| order.iter().position(|&j| j == node);
    let bones: Vec<Bone> = order
        .iter()
        .map(|&j| {
            let mut p = parent[j];
            while let Some(pi) = p {
                if bone_of(pi).is_some() {
                    break;
                }
                p = parent[pi];
            }
            Bone {
                name: doc
                    .nodes()
                    .nth(j)
                    .and_then(|n| n.name().map(String::from))
                    .unwrap_or_else(|| format!("node{j}")),
                parent: p.and_then(bone_of),
                rest: local[j],
            }
        })
        .collect();
    let root_world = parent[order[0]].map_or(Affine3A::IDENTITY, world_of);

    let skeleton = Skeleton { bones, root_world };
    let rest = skeleton.world(&skeleton.rest_rot(), None);
    let (mut lo, mut hi) = rest.iter().fold((f32::MAX, f32::MIN), |(lo, hi), m| {
        (lo.min(m.translation.y), hi.max(m.translation.y))
    });
    // joints miss the top of the head on rigs without a head-end bone: also measure the skinned mesh bounds,
    // taken to world through the bind matrix of the skin's first joint
    let bin_ref = g.blob.as_deref();
    let plain = |acc: Option<u64>| {
        acc.is_some_and(|a| {
            let a = &json["accessors"][a as usize];
            a["componentType"] == 5126 && json["bufferViews"][a["bufferView"].as_u64().unwrap_or(u64::MAX) as usize]["extensions"].is_null()
        })
    };
    let ibm_plain = plain(json["skins"][skin.index()]["inverseBindMatrices"].as_u64());
    let joint_top = hi;
    if let (true, Some(ibm0), Some(b0)) = (
        ibm_plain,
        skin.reader(|_| bin_ref)
            .read_inverse_bind_matrices()
            .and_then(|mut m| m.next()),
        bone_of(joints[0]),
    ) {
        let bind = rest[b0] * Affine3A::from_mat4(glam::Mat4::from_cols_array_2d(&ibm0));
        for node in doc
            .nodes()
            .filter(|n| n.skin().map(|s| s.index()) == Some(skin.index()))
        {
            for prim in node.mesh().iter().flat_map(|m| m.primitives()) {
                let pos_acc = prim
                    .get(&gltf::Semantic::Positions)
                    .map(|a| a.index() as u64);
                if !plain(pos_acc) {
                    continue;
                }
                let bb = prim.bounding_box();
                for i in 0..8 {
                    let c = Vec3::new(
                        [bb.min[0], bb.max[0]][i & 1],
                        [bb.min[1], bb.max[1]][(i >> 1) & 1],
                        [bb.min[2], bb.max[2]][i >> 2],
                    );
                    let y = bind.transform_point3(c).y;
                    (lo, hi) = (lo.min(y), hi.max(y));
                }
            }
        }
    }
    let bin = g
        .blob
        .clone()
        .context("only .glb files with embedded data are supported")?;
    let mut rig = Rig {
        skeleton,
        map: Mapping::default(),
        frame: CharFrame::default(),
        height: hi - lo,
        source: path.to_path_buf(),
        doc: json,
        bin,
        bone_node: order,
    };
    rig.map = crate::core::automap::automap(&rig.skeleton, &rig.doc, &rig.bone_node);
    rig.frame = crate::core::frame::detect(&rig.rest_world(), &rig.map);
    // no mesh measurement and the skeleton ends at the skull base: a head is ~12% of body height
    if let Some(h) = rig.map.get(crate::core::skeleton::Std::Head) {
        let head_y = rig.rest_world()[h].translation.y;
        if (rig.height - (joint_top - lo)).abs() < 1e-4 && joint_top - head_y < 0.01 {
            rig.height /= 0.88;
        }
    }
    Ok(rig)
}
