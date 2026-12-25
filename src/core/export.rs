/// Pack JSON + BIN into a GLB container (JSON padded with spaces, BIN with zeros).
pub fn pack_glb(json: &[u8], bin: &[u8]) -> Vec<u8> {
    let pad = |n: usize| (4 - n % 4) % 4;
    let (jp, bp) = (pad(json.len()), pad(bin.len()));
    let total = 12
        + 8
        + json.len()
        + jp
        + if bin.is_empty() {
            0
        } else {
            8 + bin.len() + bp
        };
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&((json.len() + jp) as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(json);
    out.extend(std::iter::repeat_n(b' ', jp));
    if !bin.is_empty() {
        out.extend_from_slice(&((bin.len() + bp) as u32).to_le_bytes());
        out.extend_from_slice(b"BIN\0");
        out.extend_from_slice(bin);
        out.extend(std::iter::repeat_n(0u8, bp));
    }
    out
}

use crate::core::clip::Clip;
use crate::core::rig::Rig;
use crate::core::skeleton::Std;
use glam::Vec3;
use serde_json::{Value, json};
use std::path::Path;

#[derive(Clone, Copy, Debug)]
pub struct ExportOpts {
    pub root_motion: bool,
    pub force: bool,
    /// Animations + skeleton nodes only (tracks bind to nodes by name), no body.
    pub clips_only: bool,
}

fn same_file(a: &Path, b: &Path) -> bool {
    let canon = |p: &Path| {
        p.canonicalize()
            .ok()
            .or_else(|| Some(p.parent()?.canonicalize().ok()?.join(p.file_name()?)))
    };
    matches!((canon(a), canon(b)), (Some(x), Some(y)) if x == y)
}

fn push(
    bin: &mut Vec<u8>,
    doc: &mut Value,
    data: &[f32],
    ty: &str,
    count: usize,
    minmax: bool,
) -> usize {
    while !bin.len().is_multiple_of(4) {
        bin.push(0)
    }
    let off = bin.len();
    for v in data {
        bin.extend_from_slice(&v.to_le_bytes())
    }
    let views = doc["bufferViews"].as_array_mut().unwrap();
    views.push(json!({"buffer": 0, "byteOffset": off, "byteLength": data.len() * 4}));
    let view = views.len() - 1;
    let mut acc = json!({"bufferView": view, "componentType": 5126, "count": count, "type": ty});
    if minmax {
        acc["min"] = json!([data.iter().copied().fold(f32::MAX, f32::min)]);
        acc["max"] = json!([data.iter().copied().fold(f32::MIN, f32::max)]);
    }
    let accs = doc["accessors"].as_array_mut().unwrap();
    accs.push(acc);
    accs.len() - 1
}

/// Hips translation per pose with the feet's horizontal travel removed (clip plays in place).
pub fn inplace_hips(rig: &Rig, poses: &[crate::core::skeleton::Pose]) -> Vec<Vec3> {
    let (f, hips) = (&rig.frame, rig.hips());
    let base = |w: &[glam::Affine3A]| -> Vec3 {
        let feet: Vec<Vec3> = [Std::LFoot, Std::RFoot]
            .iter()
            .filter_map(|s| rig.map.get(*s))
            .map(|b| w[b].translation.into())
            .collect();
        if feet.is_empty() {
            return Vec3::ZERO;
        }
        let m = feet.iter().sum::<Vec3>() / feet.len() as f32;
        m - f.up * m.dot(f.up)
    };
    let Some(p0) = poses.first() else {
        return vec![];
    };
    let b0 = base(&rig.world(p0));
    poses
        .iter()
        .map(|p| {
            let w = rig.world(p);
            let parent = rig.skeleton.bones[hips]
                .parent
                .map_or(rig.skeleton.root_world, |pi| w[pi]);
            p.hips_t - parent.inverse().transform_vector3(base(&w) - b0)
        })
        .collect()
}

/// Write the source model plus one baked animation per clip. Never overwrites the source.
pub fn export(rig: &Rig, clips: &[&Clip], out: &Path, opts: ExportOpts) -> Result<String, String> {
    let fname = out
        .file_name()
        .map(|f| f.to_string_lossy().to_string())
        .ok_or("bad output path")?;
    if same_file(out, &rig.source) {
        return Err("won't overwrite the source model".into());
    }
    if out.exists() && !opts.force {
        return Err(format!("{fname} exists (pass force)"));
    }
    if !out
        .parent()
        .is_none_or(|p| p.as_os_str().is_empty() || p.is_dir())
    {
        return Err(format!(
            "folder {} doesn't exist",
            out.parent().unwrap().display()
        ));
    }

    let mut doc = rig.doc.clone();
    let mut bin = rig.bin.clone();
    if opts.clips_only {
        let o = doc.as_object_mut().ok_or("bad model JSON")?;
        for k in [
            "meshes",
            "skins",
            "materials",
            "textures",
            "images",
            "samplers",
            "cameras",
            "accessors",
            "bufferViews",
            "animations",
            "extensionsUsed",
            "extensionsRequired",
        ] {
            o.remove(k);
        }
        o.insert("buffers".into(), json!([{}]));
        for n in doc["nodes"].as_array_mut().into_iter().flatten() {
            if let Some(n) = n.as_object_mut() {
                for k in ["mesh", "skin", "camera"] {
                    n.remove(k);
                }
            }
        }
        bin.clear();
    }
    for k in ["bufferViews", "accessors", "animations"] {
        if !doc[k].is_array() {
            doc[k] = json!([])
        }
    }
    let names: Vec<&str> = clips.iter().map(|c| c.name.as_str()).collect();
    doc["animations"]
        .as_array_mut()
        .unwrap()
        .retain(|a| !a["name"].as_str().is_some_and(|n| names.contains(&n)));

    let hips = rig.hips();
    let mapped: Vec<usize> = Std::ALL.iter().filter_map(|s| rig.map.get(*s)).collect();
    for clip in clips {
        let poses = clip.sample_all(rig);
        let n = poses.len();
        let times: Vec<f32> = (0..n).map(|i| i as f32 / clip.fps as f32).collect();
        let input = push(&mut bin, &mut doc, &times, "SCALAR", n, true);
        let (mut channels, mut samplers) = (vec![], vec![]);
        let mut add = |bin: &mut Vec<u8>,
                       doc: &mut Value,
                       data: Vec<f32>,
                       ty: &str,
                       node: usize,
                       path: &str| {
            let output = push(bin, doc, &data, ty, n, false);
            samplers.push(json!({"input": input, "output": output, "interpolation": "LINEAR"}));
            channels.push(
                json!({"sampler": samplers.len() - 1, "target": {"node": node, "path": path}}),
            );
        };
        for &b in &mapped {
            let mut prev = glam::Quat::IDENTITY;
            let mut data = Vec::with_capacity(n * 4);
            for (i, p) in poses.iter().enumerate() {
                let mut q = p.rot[b];
                if i > 0 && q.dot(prev) < 0.0 {
                    q = -q
                }
                prev = q;
                data.extend_from_slice(&q.to_array());
            }
            add(
                &mut bin,
                &mut doc,
                data,
                "VEC4",
                rig.bone_node[b],
                "rotation",
            );
        }
        let hips_t: Vec<Vec3> = if opts.root_motion {
            poses.iter().map(|p| p.hips_t).collect()
        } else {
            inplace_hips(rig, &poses)
        };
        let data: Vec<f32> = hips_t.iter().flat_map(|t| t.to_array()).collect();
        add(
            &mut bin,
            &mut doc,
            data,
            "VEC3",
            rig.bone_node[hips],
            "translation",
        );
        let events: Vec<Value> = clip
            .events
            .iter()
            .map(|(name, fr)| json!({"name": name, "time": *fr as f64 / clip.fps as f64}))
            .collect();
        let mut anim = json!({"name": clip.name, "channels": channels, "samplers": samplers});
        if !events.is_empty() {
            anim["extras"] = json!({"events": events})
        }
        doc["animations"].as_array_mut().unwrap().push(anim);
    }
    // Godot and Blender drop animation extras but keep node extras: copy events onto the skeleton's top node
    let mut top = rig.bone_node[0];
    let parent_of = |n: usize| {
        doc["nodes"].as_array().and_then(|ns| {
            ns.iter().position(|p| {
                p["children"]
                    .as_array()
                    .is_some_and(|c| c.iter().any(|x| x.as_u64() == Some(n as u64)))
            })
        })
    };
    while let Some(p) = parent_of(top) {
        top = p
    }
    let all: serde_json::Map<String, Value> = clips
        .iter()
        .filter(|c| !c.events.is_empty())
        .map(|c| {
            (
                c.name.clone(),
                json!(
                    c.events
                        .iter()
                        .map(|(n, f)| json!({"name": n, "time": *f as f64 / c.fps as f64}))
                        .collect::<Vec<_>>()
                ),
            )
        })
        .collect();
    if !all.is_empty() {
        let node = &mut doc["nodes"][top];
        if !node["extras"].is_object() {
            node["extras"] = json!({})
        }
        node["extras"]["grinder_events"] = Value::Object(all);
    }
    while !bin.len().is_multiple_of(4) {
        bin.push(0)
    }
    if !doc["buffers"].is_array() || doc["buffers"].as_array().unwrap().is_empty() {
        doc["buffers"] = json!([{}])
    }
    doc["buffers"][0]["byteLength"] = json!(bin.len());
    let json = serde_json::to_vec(&doc).map_err(|e| e.to_string())?;
    let glb = pack_glb(&json, &bin);
    std::fs::write(out, &glb).map_err(|e| format!("can't write {fname}: {e}"))?;
    Ok(format!(
        "wrote {} {} clips {}KB",
        out.display(),
        clips.len(),
        glb.len().div_ceil(1024)
    ))
}
