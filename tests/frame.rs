mod common;
use common::*;
use glam::Vec3;
use grinder::core::skeleton::Std;

#[test]
fn fixture_faces_plus_z() {
    let f = load(Opts::default()).frame;
    assert!(
        f.fwd.abs_diff_eq(Vec3::Z, 1e-3) && f.right.abs_diff_eq(-Vec3::X, 1e-3),
        "{f:?}"
    );
}

#[test]
fn rig_facing_minus_z_detected() {
    let f = load(Opts {
        flipped: true,
        naming: Naming::Gibberish,
        ..Opts::default()
    })
    .frame;
    assert!(f.fwd.abs_diff_eq(-Vec3::Z, 1e-3), "{f:?}");
}

#[test]
fn round_trip_coords() {
    let f = load(Opts::default()).frame;
    let (a, b, c) = f.from_world(f.to_world(0.7, 1.45, 0.1));
    assert!((a - 0.7).abs() < 1e-5 && (b - 1.45).abs() < 1e-5 && (c - 0.1).abs() < 1e-5);
}

#[test]
fn left_hand_has_negative_right() {
    for flipped in [false, true] {
        let r = load(Opts {
            flipped,
            ..Opts::default()
        });
        let p: Vec3 = r.rest_world()[r.map.get(Std::LHand).unwrap()]
            .translation
            .into();
        let (_, up, right) = r.frame.from_world(p);
        assert!(right < -0.6 && (up - 1.45).abs() < 0.01, "{right} {up}");
    }
}

#[test]
fn pitch_forward_swings_down_pointing_bone_forward() {
    let f = load(Opts::default()).frame;
    let v = f.rot(0.0, 90.0, 0.0) * -f.up;
    assert!(v.abs_diff_eq(f.fwd, 1e-5), "{v}");
}
