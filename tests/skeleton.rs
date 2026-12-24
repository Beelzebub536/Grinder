use glam::{Affine3A, Quat, Vec3, Vec3A};
use grinder::core::skeleton::*;
use std::f32::consts::FRAC_PI_2;

#[test]
fn std_names_round_trip() {
    for s in Std::ALL {
        assert_eq!(Std::parse(s.name()), Some(s));
    }
}

#[test]
fn std_parent_chain_reaches_hips() {
    let mut s = Std::LToe;
    let mut n = 0;
    while let Some(p) = s.parent() {
        s = p;
        n += 1;
    }
    assert_eq!((s, n), (Std::Hips, 4));
}

#[test]
fn fk_two_bone_chain() {
    let sk = Skeleton {
        bones: vec![
            Bone {
                name: "a".into(),
                parent: None,
                rest: Transform::IDENTITY,
            },
            Bone {
                name: "b".into(),
                parent: Some(0),
                rest: Transform {
                    t: Vec3::Y,
                    ..Transform::IDENTITY
                },
            },
        ],
        root_world: Affine3A::IDENTITY,
    };
    let w = sk.world(&[Quat::from_rotation_z(FRAC_PI_2), Quat::IDENTITY], None);
    assert!(
        w[1].translation
            .abs_diff_eq(Vec3A::new(-1.0, 0.0, 0.0), 1e-5)
    );
}
