mod common;
use common::*;
use grinder::core::apply::apply;
use grinder::core::cmd::parse;
use grinder::core::export::{ExportOpts, export};
use grinder::core::project::Project;
use std::path::PathBuf;

fn proj(script: &str) -> Project {
    let mut p = Project {
        rig: Some(load(Opts::default())),
        ..Project::default()
    };
    apply(&mut p, parse(script).unwrap()).unwrap();
    p
}

fn out(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("grinder-export-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let p = d.join(name);
    let _ = std::fs::remove_file(&p);
    p
}

const OPTS: ExportOpts = ExportOpts {
    clips_only: false,
    root_motion: false,
    force: false,
};

fn reimport(path: &PathBuf) -> (gltf::Gltf, serde_json::Value) {
    let bytes = std::fs::read(path).unwrap();
    let g = gltf::Gltf::from_slice(&bytes).unwrap();
    let n = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    (g, serde_json::from_slice(&bytes[20..20 + n]).unwrap())
}

/// Hips translation outputs of the first animation.
fn hips_track(g: &gltf::Gltf) -> Vec<[f32; 3]> {
    let blob = g.blob.as_deref().unwrap();
    let a = g.animations().next().unwrap();
    for ch in a.channels() {
        if let Some(gltf::animation::util::ReadOutputs::Translations(t)) =
            ch.reader(|_| Some(blob)).read_outputs()
        {
            return t.collect();
        }
    }
    panic!("no translation channel")
}

#[test]
fn exported_glb_reimports_with_clip() {
    let p = proj(include_str!("golden/jab.txt"));
    let o = out("jab.glb");
    let msg = export(p.rig.as_ref().unwrap(), &[p.clip().unwrap()], &o, OPTS).unwrap();
    assert!(
        msg.starts_with("wrote ") && msg.contains("jab.glb 1 clips "),
        "{msg}"
    );
    let (g, _) = reimport(&o);
    let a = g.animations().next().unwrap();
    assert_eq!(a.name(), Some("jab"));
    assert_eq!(a.channels().count(), 22);
    let blob = g.blob.as_deref().unwrap();
    let n = a
        .channels()
        .next()
        .unwrap()
        .reader(|_| Some(blob))
        .read_inputs()
        .unwrap()
        .count();
    assert_eq!(n, 31);
}

#[test]
fn refuses_to_overwrite_source() {
    let p = proj("clip a len 4");
    let r = p.rig.as_ref().unwrap();
    assert_eq!(
        export(r, &[p.clip().unwrap()], &r.source, OPTS).unwrap_err(),
        "won't overwrite the source model"
    );
}

#[test]
fn refuses_existing_without_force() {
    let p = proj("clip a len 4");
    let o = out("twice.glb");
    let (r, c) = (p.rig.as_ref().unwrap(), p.clip().unwrap());
    export(r, &[c], &o, OPTS).unwrap();
    assert_eq!(
        export(r, &[c], &o, OPTS).unwrap_err(),
        "twice.glb exists (pass force)"
    );
    assert!(
        export(
            r,
            &[c],
            &o,
            ExportOpts {
                force: true,
                ..OPTS
            }
        )
        .is_ok()
    );
}

const STEP: &str =
    "clip step len 10 from idle\nf10: hips move fwd 0.4 ; lfoot move fwd 0.4 ; rfoot move fwd 0.4";

#[test]
fn in_place_removes_travel() {
    let p = proj(STEP);
    let (r, c) = (p.rig.as_ref().unwrap(), p.clip().unwrap());
    let o = out("inplace.glb");
    export(r, &[c], &o, OPTS).unwrap();
    let t = hips_track(&reimport(&o).0);
    assert!((t[10][2] - t[0][2]).abs() < 0.01, "{:?} {:?}", t[0], t[10]);
    let o = out("root.glb");
    export(
        r,
        &[c],
        &o,
        ExportOpts {
            root_motion: true,
            ..OPTS
        },
    )
    .unwrap();
    let t = hips_track(&reimport(&o).0);
    assert!(
        (t[10][2] - t[0][2] - 0.4).abs() < 0.01,
        "{:?} {:?}",
        t[0],
        t[10]
    );
}

#[test]
fn vertical_motion_kept_in_place() {
    let p =
        proj("clip c len 10 from idle\nlfoot pin f0-10 ; rfoot pin f0-10\nf10: hips move down 0.2");
    let o = out("crouch.glb");
    export(p.rig.as_ref().unwrap(), &[p.clip().unwrap()], &o, OPTS).unwrap();
    let t = hips_track(&reimport(&o).0);
    assert!(
        (t[0][1] - t[10][1] - 0.2).abs() < 0.005,
        "{:?} {:?}",
        t[0],
        t[10]
    );
}

#[test]
fn rotations_hemisphere_continuous() {
    let p =
        proj("clip a len 12\nf0: l_forearm yaw 170\nf12: l_forearm yaw -170\nease f0-12 linear");
    let o = out("hemi.glb");
    export(p.rig.as_ref().unwrap(), &[p.clip().unwrap()], &o, OPTS).unwrap();
    let (g, _) = reimport(&o);
    let blob = g.blob.as_deref().unwrap();
    for ch in g.animations().next().unwrap().channels() {
        if let Some(gltf::animation::util::ReadOutputs::Rotations(r)) =
            ch.reader(|_| Some(blob)).read_outputs()
        {
            let q: Vec<[f32; 4]> = r.into_f32().collect();
            for w in q.windows(2) {
                assert!(w[0].iter().zip(w[1]).map(|(a, b)| a * b).sum::<f32>() >= 0.0)
            }
        }
    }
}

#[test]
fn events_in_extras() {
    let p = proj("clip a len 20\nevent hit f9");
    let o = out("events.glb");
    export(p.rig.as_ref().unwrap(), &[p.clip().unwrap()], &o, OPTS).unwrap();
    let (_, j) = reimport(&o);
    assert_eq!(
        j["animations"][0]["extras"]["events"][0],
        serde_json::json!({"name": "hit", "time": 0.3})
    );
}

#[test]
fn original_mesh_untouched() {
    let p = proj("clip a len 4");
    let r = p.rig.as_ref().unwrap();
    let o = out("mesh.glb");
    export(r, &[p.clip().unwrap()], &o, OPTS).unwrap();
    let (_, j) = reimport(&o);
    for k in ["meshes", "skins", "nodes", "scenes"] {
        assert_eq!(j[k], r.doc[k], "{k}")
    }
}

#[test]
#[ignore = "needs node + npm ci in tests/js"]
fn js_loader_accepts_export() {
    let p = proj(include_str!("golden/jab.txt"));
    let o = out("js.glb");
    export(p.rig.as_ref().unwrap(), &[p.clip().unwrap()], &o, OPTS).unwrap();
    let js = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/js");
    let run = |args: &[&str]| {
        std::process::Command::new(args[0])
            .args(&args[1..])
            .current_dir(&js)
            .status()
            .unwrap()
            .success()
    };
    assert!(run(&["node", "load.mjs", o.to_str().unwrap()]));
    assert!(run(&["node", "validate.mjs", o.to_str().unwrap()]));
}

#[test]
fn clips_only_has_skeleton_and_animations_but_no_body() {
    let p = proj(include_str!("golden/jab.txt"));
    let (r, c) = (p.rig.as_ref().unwrap(), p.clip().unwrap());
    let (full, only) = (out("full.glb"), out("only.glb"));
    export(r, &[c], &full, OPTS).unwrap();
    export(
        r,
        &[c],
        &only,
        ExportOpts {
            clips_only: true,
            ..OPTS
        },
    )
    .unwrap();
    let (_, j) = reimport(&only);
    assert!(j["meshes"].is_null() && j["skins"].is_null() && j["materials"].is_null());
    assert!(
        j["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .all(|n| n["mesh"].is_null() && n["skin"].is_null())
    );
    assert_eq!(j["animations"].as_array().unwrap().len(), 1);
    assert!(std::fs::metadata(&only).unwrap().len() < std::fs::metadata(&full).unwrap().len());
}
