mod common;
use common::*;
use grinder::core::rig::load_glb;

#[test]
fn loads_fixture_bones_and_height() {
    let r = load(Opts::default());
    assert_eq!(r.skeleton.bones.len(), 24);
    assert!((r.height - 1.80).abs() < 0.01, "{}", r.height);
}

#[test]
fn scaled_armature_height_in_meters() {
    let r = load(Opts {
        naming: Naming::Mixamo,
        scale: 0.01,
        ..Opts::default()
    });
    assert!((r.height - 1.80).abs() < 0.01, "{}", r.height);
}

#[test]
fn rejects_model_without_skin() {
    let e = load_glb(&write_tmp(build(Opts {
        skin: false,
        ..Opts::default()
    })))
    .err()
    .unwrap()
    .to_string();
    assert!(e.contains("no skeleton"), "{e}");
}

#[test]
fn rejects_too_many_bones() {
    assert!(
        load_glb(&write_tmp(build(Opts {
            extra_joints: 1001,
            ..Opts::default()
        })))
        .is_err()
    );
}

#[test]
fn parents_precede_children() {
    let r = load(Opts::default());
    for (i, b) in r.skeleton.bones.iter().enumerate() {
        if let Some(p) = b.parent {
            assert!(p < i)
        }
    }
    assert_eq!(r.skeleton.bones[0].name, "hips");
}

#[test]
fn height_uses_mesh_when_no_head_end_bone() {
    let r = load(Opts {
        no_head_end: true,
        ..Opts::default()
    });
    assert_eq!(r.skeleton.bones.len(), 23);
    assert!((r.height - 1.80).abs() < 0.01, "{}", r.height);
}

fn glb(doc: serde_json::Value) -> std::path::PathBuf {
    write_tmp(grinder::core::export::pack_glb(
        &serde_json::to_vec(&doc).unwrap(),
        &[0; 4],
    ))
}

#[test]
fn hostile_glbs_fail_cleanly() {
    let base = |nodes: serde_json::Value, joints: serde_json::Value| {
        serde_json::json!({
            "asset": {"version": "2.0"}, "nodes": nodes, "skins": [{"joints": joints}],
            "buffers": [{"byteLength": 4}]
        })
    };
    // node cycle
    let t = std::time::Instant::now();
    assert!(
        load_glb(&glb(base(
            serde_json::json!([{"children": [1]}, {"children": [0]}]),
            serde_json::json!([0, 1])
        )))
        .is_err()
    );
    assert!(t.elapsed().as_secs() < 1);
    // empty joint list
    assert!(load_glb(&glb(base(serde_json::json!([{}]), serde_json::json!([])))).is_err());
    // zero rotation quaternion: loads with finite numbers
    let r = load_glb(&glb(base(serde_json::json!([{"rotation": [0, 0, 0, 0], "children": [1]}, {"translation": [0, 1, 0]}]), serde_json::json!([0, 1])))).map_err(|e| e.to_string()).unwrap();
    assert!(r.height.is_finite());
}

#[test]
fn loads_game_build_with_compression_extensions() {
    let r = load(Opts {
        compressed_ext: true,
        ..Opts::default()
    });
    assert!(r.map.unmapped().is_empty());
    assert!((r.height - 1.80).abs() < 0.01, "{}", r.height);
}

#[test]
fn height_estimates_head_when_mesh_is_compressed() {
    let r = load(Opts {
        compressed_ext: true,
        no_head_end: true,
        ..Opts::default()
    });
    assert!((r.height - 1.80).abs() < 0.04, "{}", r.height);
}
