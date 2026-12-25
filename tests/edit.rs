mod common;
use common::*;
use glam::{Quat, Vec3};
use grinder::core::apply::apply;
use grinder::core::checks::com_out;
use grinder::core::cmd::parse;
use grinder::core::edit::*;
use grinder::core::ik::Effector;
use grinder::core::project::Project;
use grinder::core::skeleton::Std;

fn proj(o: Opts, s: &str) -> Project {
    let mut p = Project {
        rig: Some(load(o)),
        ..Project::default()
    };
    apply(&mut p, parse(s).unwrap()).unwrap();
    p
}
fn at(p: &Project, pose: &grinder::core::skeleton::Pose, s: Std) -> Vec3 {
    let r = p.rig.as_ref().unwrap();
    r.world(pose)[r.map.get(s).unwrap()].translation.into()
}

#[test]
fn drag_moves_hand_and_keeps_feet() {
    let p = proj(Opts::default(), "clip a len 10 from idle");
    let (r, c) = (p.rig.as_ref().unwrap(), p.clip().unwrap());
    let t = r.frame.to_world(0.4, 1.3, 0.2);
    let pose = drag(r, c, 5, Effector::RHand, t, false).unwrap();
    assert!(at(&p, &pose, Std::RHand).distance(t) < 0.01);
    let before = c.sample(r, 5);
    assert!(at(&p, &pose, Std::LFoot).distance(at(&p, &before, Std::LFoot)) < 0.002);
}

#[test]
fn drag_hips_keeps_grounded_feet() {
    let p = proj(Opts::default(), "clip a len 10 from idle");
    let (r, c) = (p.rig.as_ref().unwrap(), p.clip().unwrap());
    let before = c.sample(r, 5);
    let t = at(&p, &before, Std::Hips) + r.frame.dir(0.0, -0.1, 0.05);
    let pose = drag(r, c, 5, Effector::Hips, t, true).unwrap();
    for s in [Std::LFoot, Std::RFoot] {
        assert!(
            at(&p, &pose, s).distance(at(&p, &before, s)) < 0.003,
            "{s:?}"
        )
    }
}

#[test]
fn balance_pulls_com_back_inside() {
    let p = proj(Opts::default(), "clip a len 10 from idle");
    let (r, c) = (p.rig.as_ref().unwrap(), p.clip().unwrap());
    let t = r.frame.to_world(0.6, 1.0, 0.1);
    let off = drag(r, c, 5, Effector::Chest, t, false).unwrap();
    let on = drag(r, c, 5, Effector::Chest, t, true).unwrap();
    let (d_off, _) = com_out(r, &r.world(&off));
    let (d_on, _) = com_out(r, &r.world(&on));
    assert!(d_on < d_off.max(0.006), "off {d_off} on {d_on}");
    assert!(d_on < 0.01, "{d_on}");
}

#[test]
fn drag_errors_past_end_and_missing_limb() {
    let p = proj(Opts::default(), "clip a len 10");
    let (r, c) = (p.rig.as_ref().unwrap(), p.clip().unwrap());
    assert_eq!(
        drag(r, c, 99, Effector::RHand, Vec3::ZERO, true).unwrap_err(),
        "f99 past clip end (len 10)"
    );
    assert!(
        drag(r, c, 5, Effector::WeaponTip, Vec3::ZERO, true)
            .unwrap_err()
            .contains("weapon_tip")
    );
}

#[test]
fn rotate_sets_local() {
    let p = proj(Opts::default(), "clip a len 10");
    let (r, c) = (p.rig.as_ref().unwrap(), p.clip().unwrap());
    let q = Quat::from_rotation_y(0.5);
    let pose = rotate(r, c, 3, Std::Chest, q).unwrap();
    assert!(pose.rot[r.map.get(Std::Chest).unwrap()].abs_diff_eq(q, 1e-5));
    assert!(rotate(r, c, 3, Std::Chest, Quat::from_xyzw(0.0, 0.0, 0.0, 0.0)).is_err());
}

#[test]
fn toggle_pin_round_trip() {
    let mut p = proj(Opts::default(), "clip a len 10");
    let c = p.clips.get_mut("a").unwrap();
    toggle_pin(c, Effector::LFoot);
    assert_eq!((c.pins.len(), c.pins[0].to), (1, 10));
    toggle_pin(c, Effector::LFoot);
    assert!(c.pins.is_empty());
}

#[test]
fn retime_moves_key_and_rejects_collisions() {
    let mut p = proj(
        Opts::default(),
        "clip a len 20 from idle\nf6: rhand at fwd 0.3 up 1.2\nease f6-20 in",
    );
    let c = p.clips.get_mut("a").unwrap();
    retime(c, 6, 8).unwrap();
    assert!(c.keys.contains_key(&8) && !c.keys.contains_key(&6) && c.eases.contains_key(&8));
    assert_eq!(retime(c, 8, 20).unwrap_err(), "f20 already has a key");
    assert_eq!(retime(c, 8, 30).unwrap_err(), "f30 past clip end (len 20)");
    assert_eq!(retime(c, 3, 4).unwrap_err(), "no key at f3");
}

#[test]
fn diff_lists_moves_and_no_change() {
    let p = proj(
        Opts::default(),
        "clip a len 10 from idle\nf5: rhand at fwd 0.3 up 1.2 right 0.2",
    );
    let (r, c) = (p.rig.as_ref().unwrap(), p.clip().unwrap());
    assert_eq!(diff(r, Some(c), c, 5), "f5: no change");
    let mut edited = c.clone();
    let pose = drag(
        r,
        c,
        5,
        Effector::RHand,
        r.frame.to_world(0.45, 1.3, 0.2),
        false,
    )
    .unwrap();
    set_key(&mut edited, 5, pose);
    let d = diff(r, Some(c), &edited, 5);
    assert!(
        d.starts_with("f5: rhand at fwd 0.45 up 1.30 right 0.20 (was fwd 0.30 up 1.20 right 0.20)"),
        "{d}"
    );
    assert!(edited.keys[&5].edited);
}

#[test]
fn frame_data_shapes() {
    let p = proj(Opts::default(), "clip a len 10 from idle");
    let (r, c) = (p.rig.as_ref().unwrap(), p.clip().unwrap());
    let d = frame_data(r, c);
    assert_eq!(d["nodes"].as_array().unwrap().len(), 21);
    for k in ["rot", "hips", "hipsInPlace", "joints", "com", "out"] {
        assert_eq!(d[k].as_array().unwrap().len(), 11, "{k}")
    }
    assert_eq!(d["rot"][0].as_array().unwrap().len(), 21);
    assert!(d["tip"].is_null());
}

#[test]
fn diff_reports_only_turned_joints_not_carried_ones() {
    let p = proj(Opts::default(), "clip a len 10 from idle");
    let (r, c) = (p.rig.as_ref().unwrap(), p.clip().unwrap());
    let mut edited = c.clone();
    let pose = drag(
        r,
        c,
        5,
        Effector::RHand,
        r.frame.to_world(0.2, 1.75, 0.2),
        false,
    )
    .unwrap();
    set_key(&mut edited, 5, pose);
    let d = diff(r, Some(c), &edited, 5);
    assert!(
        d.contains("rhand at") && !d.contains("r_hand turned"),
        "{d}"
    );
    let turned = rotate(r, &edited, 5, Std::Chest, Quat::from_rotation_y(0.4)).unwrap();
    set_key(&mut edited, 5, turned);
    assert!(diff(r, Some(c), &edited, 5).contains("chest turned"));
}

#[test]
fn diff_turn_angle_ignores_quaternion_sign() {
    let p = proj(Opts::default(), "clip a len 10 from idle");
    let (r, c) = (p.rig.as_ref().unwrap(), p.clip().unwrap());
    let was = c.sample(r, 5).rot[r.map.get(Std::Chest).unwrap()];
    // the same 20° turn, stored as the negated quaternion
    let q = -(Quat::from_rotation_y(20f32.to_radians()) * was);
    let mut edited = c.clone();
    set_key(&mut edited, 5, rotate(r, c, 5, Std::Chest, q).unwrap());
    let d = diff(r, Some(c), &edited, 5);
    let line = d.lines().find(|l| l.contains("chest turned")).expect(&d);
    let max = line
        .split_whitespace()
        .filter_map(|w| w.parse::<i32>().ok())
        .map(i32::abs)
        .max()
        .unwrap();
    assert!((15..=25).contains(&max), "{line}");
}

#[test]
fn pinned_limb_cannot_be_dragged() {
    let p = proj(Opts::default(), "clip a len 10 from idle\nrhand pin f0-10");
    let (r, c) = (p.rig.as_ref().unwrap(), p.clip().unwrap());
    let t = r.frame.to_world(0.4, 1.3, 0.2);
    let e = drag(r, c, 5, Effector::RHand, t, false).unwrap_err();
    assert!(e.contains("pinned"), "{e}");
}
