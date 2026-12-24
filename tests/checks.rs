mod common;
use common::*;
use grinder::core::apply::apply;
use grinder::core::checks::run;
use grinder::core::cmd::parse;
use grinder::core::project::Project;

fn check(o: Opts, script: &str) -> String {
    let mut p = Project {
        rig: Some(load(o)),
        ..Project::default()
    };
    apply(&mut p, parse(script).unwrap()).unwrap();
    run(p.rig.as_ref().unwrap(), p.clip().unwrap(), None, None)
}
fn chk(script: &str) -> String {
    check(Opts::default(), script)
}

const JAB: &str = include_str!("golden/jab.txt");

#[test]
fn clean_jab_passes_all() {
    let o = chk(JAB);
    assert!(o.starts_with("ok 9/9"), "{o}");
}

#[test]
fn sliding_foot_detected() {
    let o = chk("clip a len 10 from idle\nf10: hips move fwd 0.3");
    assert!(
        o.contains("\nslide lfoot") || o.contains("\nslide rfoot"),
        "{o}"
    );
}

#[test]
fn foot_below_floor_detected() {
    let o = chk("clip a len 10 from idle\nf5: hips move down 0.15 ; lfoot at up -0.05 left 0.1");
    assert!(o.contains("\nground lfoot f"), "{o}");
}

#[test]
fn lean_out_of_balance_detected() {
    let o = chk(
        "clip a len 20 from idle\nlfoot pin f0-20 ; rfoot pin f0-20\nf5: hips move fwd 0.3 down 0.15 ; chest at fwd 0.6 up 1.0\nf5-12 hold",
    );
    assert!(o.contains("\nbalance f"), "{o}");
}

#[test]
fn airborne_suppresses_float_and_balance() {
    let jump = "clip a len 16 from idle\nf6: hips move up 0.3\nf6-10 hold";
    let o = chk(jump);
    assert!(o.contains("\nfloat f"), "{o}");
    let o = chk(&format!("{jump}\nairborne f1-15"));
    assert!(!o.contains("\nfloat") && !o.contains("\nbalance"), "{o}");
}

#[test]
fn hyperextended_knee_detected() {
    let o = chk("clip a len 10 from idle\nf5: r_shin pitch 30");
    assert!(o.contains("\nlimits r_shin f"), "{o}");
}

#[test]
fn hand_through_chest_detected() {
    let o = chk("clip a len 10 from idle\nf5: rhand at fwd 0.0 up 1.25 right -0.05");
    assert!(
        o.lines()
            .any(|l| l.starts_with("clip ") && l.contains("r_")),
        "{o}"
    );
}

#[test]
fn pop_detected() {
    let o = chk(
        "clip a len 12\nf5: l_forearm yaw 0\nf6: l_forearm yaw 90\nf12: l_forearm yaw 90\nease f5-6 linear",
    );
    assert!(o.contains("\npop l_forearm f6"), "{o}");
}

#[test]
fn timing_line_always_present_and_weak_warned() {
    let o = chk(
        "clip a len 20\nf0: rhand at fwd 0.1 up 1.3 right 0.2\nf2: rhand at fwd 0.0 up 1.3 right 0.25\nf10: rhand at fwd 0.7 up 1.45 right 0.0\nease f2-10 linear",
    );
    assert!(o.lines().nth(1).unwrap().starts_with("timing ant "), "{o}");
    assert!(o.contains("weak strike: strike >= anticipation"), "{o}");
}

#[test]
fn ends_off_idle_detected() {
    let o = chk("clip a len 10 from guard");
    assert!(o.contains("\nends f0 "), "{o}");
}

#[test]
fn missing_toes_skips_cleanly() {
    let o = check(
        Opts {
            toes: false,
            ..Opts::default()
        },
        JAB,
    );
    assert!(o.starts_with("ok "), "{o}");
}

#[test]
fn range_and_only_filter() {
    let o = grinder_only(JAB);
    assert!(o.starts_with("ok 1/1") || o.starts_with("ok 0/1"), "{o}");
}

fn grinder_only(script: &str) -> String {
    let mut p = Project {
        rig: Some(load(Opts::default())),
        ..Project::default()
    };
    apply(&mut p, parse(script).unwrap()).unwrap();
    run(
        p.rig.as_ref().unwrap(),
        p.clip().unwrap(),
        Some((0, 5)),
        Some(&["slide"]),
    )
}

#[test]
fn rig_without_hands_does_not_panic() {
    let mut r = load(Opts::default());
    r.map.by_std[grinder::core::skeleton::Std::LHand.idx()] = None;
    let c = grinder::core::clip::Clip::new("a", 4, 30);
    assert!(run(&r, &c, None, None).starts_with("ok "));
}

#[test]
fn unrealistic_speed_warned() {
    let o = chk(
        "clip a len 12 from idle\nlfoot pin f0-12\nf5: rfoot at up 0.1 right 0.1\nf6: rfoot at fwd 0.6 up 0.9 right 0.1\nf6-12 hold",
    );
    assert!(o.contains("too fast: rfoot"), "{o}");
}
