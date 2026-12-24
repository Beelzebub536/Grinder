mod common;
use common::*;
use glam::Quat;
use grinder::core::clip::*;
use grinder::core::ik::Effector;
use grinder::core::project::*;
use grinder::core::rig::Rig;
use grinder::core::skeleton::{Pose, Std};

fn key(p: Pose) -> Key {
    Key {
        pose: p,
        goals: vec![],
        edited: false,
    }
}

/// Keys at f0 (rest) and f10 (r_upperarm yawed 90° about up, in local terms).
fn arm_clip(r: &Rig, ease: Ease) -> (Clip, usize) {
    let b = r.map.get(Std::RUpperArm).unwrap();
    let mut c = Clip::new("t", 10, 30);
    let mut p1 = r.rest_pose();
    p1.rot[b] = Quat::from_rotation_y(90f32.to_radians()) * p1.rot[b];
    c.keys.insert(0, key(r.rest_pose()));
    c.keys.insert(10, key(p1));
    c.eases.insert(0, ease);
    (c, b)
}

fn angle(r: &Rig, p: &Pose, b: usize) -> f32 {
    r.rest_pose().rot[b].angle_between(p.rot[b]).to_degrees()
}

#[test]
fn sample_holds_before_first_and_after_last_key() {
    let r = load(Opts::default());
    let (mut c, b) = arm_clip(&r, Ease::Linear);
    c.len = 20;
    let k = c.keys.remove(&0).unwrap();
    c.keys.insert(5, k);
    assert!(angle(&r, &c.sample(&r, 0), b) < 0.01);
    assert!((angle(&r, &c.sample(&r, 20), b) - 90.0).abs() < 0.01);
}

#[test]
fn sample_midpoint_linear_is_halfway() {
    let r = load(Opts::default());
    let (c, b) = arm_clip(&r, Ease::Linear);
    assert!((angle(&r, &c.sample(&r, 5), b) - 45.0).abs() < 0.5);
}

#[test]
fn ease_in_is_slower_at_start() {
    let r = load(Opts::default());
    let (lin, b) = arm_clip(&r, Ease::Linear);
    let (ein, _) = arm_clip(&r, Ease::In);
    assert!(angle(&r, &ein.sample(&r, 2), b) < angle(&r, &lin.sample(&r, 2), b));
}

#[test]
fn step_holds_until_next_key() {
    let r = load(Opts::default());
    let (c, b) = arm_clip(&r, Ease::Step);
    assert!(angle(&r, &c.sample(&r, 9), b) < 0.01);
}

#[test]
fn pinned_foot_does_not_slide_between_keys() {
    let r = load(Opts::default());
    let mut c = Clip::new("t", 10, 30);
    let mut p1 = r.rest_pose();
    p1.hips_t += r.frame.dir(0.2, -0.05, 0.0); // stays within leg reach
    c.keys.insert(0, key(r.rest_pose()));
    c.keys.insert(10, key(p1));
    c.pins.push(Pin {
        eff: Effector::LFoot,
        from: 0,
        to: 10,
    });
    let f0 = c
        .effector_pos(&r, &c.sample(&r, 0), Effector::LFoot)
        .unwrap();
    for f in 0..=10 {
        let d = c
            .effector_pos(&r, &c.sample(&r, f), Effector::LFoot)
            .unwrap()
            .distance(f0);
        assert!(d < 0.001, "f{f} drift {d}");
    }
}

#[test]
fn slerp_takes_short_path_on_sign_flip() {
    let r = load(Opts::default());
    let (mut c, b) = arm_clip(&r, Ease::Linear);
    let k = c.keys.get_mut(&10).unwrap();
    k.pose.rot[b] = -k.pose.rot[b];
    assert!((angle(&r, &c.sample(&r, 5), b) - 45.0).abs() < 0.5);
}

#[test]
fn project_save_load_round_trip() {
    let r = load(Opts::default());
    let (mut c, _) = arm_clip(&r, Ease::In);
    c.events.push(("hit".into(), 9));
    c.pins.push(Pin {
        eff: Effector::RFoot,
        from: 0,
        to: 10,
    });
    let mut p = Project::default();
    p.clips.insert("t".into(), c);
    p.poses.insert("mine".into(), r.rest_pose());
    let path = sidecar_path(&r.source);
    // kept out of the model's folder so it never ships with the game
    assert_ne!(path.parent(), r.source.parent());
    assert!(path.file_name().unwrap().to_string_lossy().starts_with("m"));
    p.save(&path).unwrap();
    let q = Project::load(&path).unwrap();
    let c2 = &q.clips["t"];
    assert_eq!(
        (c2.events[0].1, c2.pins.len(), c2.eases[&0]),
        (9, 1, Ease::In)
    );
    assert!(q.poses.contains_key("mine"));
}

#[test]
fn builtin_idle_arms_hang_relaxed() {
    let r = load(Opts::default());
    let idle = &Project::builtin_poses(&r)["idle"];
    let w = r.world(idle);
    let at = |s: Std| {
        r.frame
            .from_world(w[r.map.get(s).unwrap()].translation.into())
    };
    let (hand, elbow) = (at(Std::RHand), at(Std::RForeArm));
    assert!(hand.1 < 0.55 * r.height, "hand up {}", hand.1);
    // hands not behind the body, elbows not pulled back
    assert!(
        hand.0 >= 0.0 && elbow.0 > -0.03,
        "hand {hand:?} elbow {elbow:?}"
    );
}
