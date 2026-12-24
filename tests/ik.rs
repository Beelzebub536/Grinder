mod common;
use common::*;
use glam::Vec3;
use grinder::core::ik::*;
use grinder::core::rig::Rig;
use grinder::core::skeleton::{Pose, Std};

fn at(r: &Rig, p: &Pose, s: Std) -> Vec3 {
    r.world(p)[r.map.get(s).unwrap()].translation.into()
}

#[test]
fn hand_reaches_target() {
    let r = load(Opts::default());
    let t = r.frame.to_world(0.5, 1.3, 0.2);
    let (p, w) = solve(&r, &r.rest_pose(), &[Goal::At(Effector::RHand, t)], None);
    assert!(w.is_empty(), "{w:?}");
    assert!(at(&r, &p, Std::RHand).distance(t) < 0.005);
}

#[test]
fn foot_reaches_target_knee_forward() {
    let r = load(Opts::default());
    let t = r.frame.to_world(0.0, 0.3, 0.1);
    let (p, _) = solve(&r, &r.rest_pose(), &[Goal::At(Effector::LFoot, t)], None);
    assert!(at(&r, &p, Std::LFoot).distance(t) < 0.005);
    let knee = r.frame.from_world(at(&r, &p, Std::LShin)).0;
    let foot = r.frame.from_world(at(&r, &p, Std::LFoot)).0;
    assert!(knee > foot + 0.05, "knee {knee} foot {foot}");
}

#[test]
fn unreachable_clamps_and_warns() {
    let r = load(Opts::default());
    let (p, w) = solve(
        &r,
        &r.rest_pose(),
        &[Goal::At(Effector::RHand, r.frame.to_world(3.0, 1.4, 0.0))],
        None,
    );
    assert!(w[0].starts_with("rhand out of reach by"), "{w:?}");
    assert!(p.rot.iter().all(|q| q.is_finite()));
}

#[test]
fn pole_flips_elbow() {
    let r = load(Opts::default());
    let t = r.frame.to_world(0.3, 1.45, 0.3);
    let elbow_up = |dir: Vec3| {
        let (p, _) = solve(
            &r,
            &r.rest_pose(),
            &[Goal::At(Effector::RHand, t), Goal::Pole(Std::RForeArm, dir)],
            None,
        );
        r.frame.from_world(at(&r, &p, Std::RForeArm)).1 - 1.45
    };
    assert!(elbow_up(r.frame.up) > 0.05 && elbow_up(-r.frame.up) < -0.05);
}

#[test]
fn rot_goal_yaw_hips() {
    let r = load(Opts::default());
    let (p, _) = solve(
        &r,
        &r.rest_pose(),
        &[Goal::Rot(Std::Hips, r.frame.rot(-25.0, 0.0, 0.0))],
        None,
    );
    let v = at(&r, &p, Std::LThigh) - at(&r, &p, Std::RThigh);
    let rest = r.frame.dir(0.0, 0.0, -1.0);
    let ang = rest.angle_between(v).to_degrees();
    assert!((ang - 25.0).abs() < 0.5, "{ang}");
}

#[test]
fn weapon_tip_reaches_target() {
    let r = load(Opts::default());
    let wpn = Weapon {
        hand: Side::R,
        length: 0.9,
    };
    let t = r.frame.to_world(1.0, 1.2, 0.0);
    let (p, w) = solve(
        &r,
        &r.rest_pose(),
        &[Goal::At(Effector::WeaponTip, t)],
        Some(&wpn),
    );
    assert!(w.is_empty(), "{w:?}");
    assert!(weapon_tip(&r, &p, &wpn).distance(t) < 0.01);
}

#[test]
fn bone_lengths_preserved() {
    let r = load(Opts::default());
    let goals = [
        Goal::At(Effector::RHand, r.frame.to_world(0.6, 1.5, 0.1)),
        Goal::At(Effector::LFoot, r.frame.to_world(0.3, 0.4, -0.1)),
        Goal::Rot(Std::Chest, r.frame.rot(30.0, 10.0, 0.0)),
        Goal::At(Effector::Chest, r.frame.to_world(0.2, 1.2, 0.0)),
    ];
    let (p, _) = solve(&r, &r.rest_pose(), &goals, None);
    let (w0, w1) = (r.rest_world(), r.world(&p));
    for (i, b) in r.skeleton.bones.iter().enumerate() {
        if let Some(pi) = b.parent {
            let d0 = w0[i].translation.distance(w0[pi].translation);
            let d1 = w1[i].translation.distance(w1[pi].translation);
            assert!((d0 - d1).abs() < 1e-4, "{}", b.name);
        }
    }
}

#[test]
fn weapon_tip_and_blade_direction_together() {
    let r = load(Opts::default());
    let wpn = Weapon {
        hand: Side::R,
        length: 0.9,
    };
    let t = r.frame.to_world(0.9, 0.6, 0.0);
    let d = r.frame.dir(1.0, -1.0, 0.0).normalize();
    let (p, w) = solve(
        &r,
        &r.rest_pose(),
        &[Goal::At(Effector::WeaponTip, t), Goal::WeaponAim(d)],
        Some(&wpn),
    );
    assert!(w.is_empty(), "{w:?}");
    assert!(weapon_tip(&r, &p, &wpn).distance(t) < 0.01);
    assert!(hand_dir(&r, &r.world(&p), Side::R).angle_between(d) < 0.02);
}

#[test]
fn goal_on_unmapped_bone_warns() {
    let mut r = load(Opts::default());
    r.map.by_std[Std::LShoulder.idx()] = None;
    let (_, w) = solve(
        &r,
        &r.rest_pose(),
        &[Goal::Rot(Std::LShoulder, r.frame.rot(20.0, 0.0, 0.0))],
        None,
    );
    assert!(w.iter().any(|w| w.contains("l_shoulder")), "{w:?}");
}
