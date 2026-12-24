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
