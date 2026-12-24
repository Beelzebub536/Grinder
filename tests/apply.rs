mod common;
use common::*;
use grinder::core::apply::apply;
use grinder::core::cmd::parse;
use grinder::core::ik::Effector;
use grinder::core::project::Project;

const SPEC_EXAMPLE: &str = include_str!("data/spec_example.txt");

fn proj() -> Project {
    Project {
        rig: Some(load(Opts::default())),
        ..Project::default()
    }
}
fn run(p: &mut Project, s: &str) -> Result<String, String> {
    apply(p, parse(s).unwrap())
}
fn json(p: &Project) -> String {
    serde_json::to_string(p).unwrap()
}

#[test]
fn spec_example_applies() {
    let mut p = proj();
    let r = run(&mut p, SPEC_EXAMPLE).unwrap();
    assert!(r.starts_with("ok 5 keys"), "{r}");
    assert_eq!(p.clip().unwrap().events, vec![("hit".to_string(), 9)]);
}

#[test]
fn error_leaves_project_unchanged() {
    let mut p = proj();
    run(&mut p, "clip a len 24").unwrap();
    let before = json(&p);
    assert!(run(&mut p, "f6: rhand at fwd 0.5 up 1.2\nf99: rhand at fwd 0.5").is_err());
    assert_eq!(json(&p), before);
    assert!(p.rig.is_some());
}

#[test]
fn past_end_message() {
    let mut p = proj();
    run(&mut p, "clip a len 24").unwrap();
    assert_eq!(
        run(&mut p, "f99: rhand at fwd 0.5").unwrap_err(),
        "f99 past clip end (len 24)"
    );
}

#[test]
fn no_rig_message() {
    assert_eq!(
        run(&mut Project::default(), "clip a len 4").unwrap_err(),
        "no rig loaded — call rig first"
    );
}

#[test]
fn no_clip_and_unknown_pose_messages() {
    let mut p = proj();
    assert_eq!(
        run(&mut p, "f1: rhand at up 1").unwrap_err(),
        "no clip — start with: clip <name> len <n>"
    );
    assert_eq!(
        run(&mut p, "clip a len 4 from nope").unwrap_err(),
        "unknown pose 'nope'"
    );
}

#[test]
fn move_is_relative() {
    let mut p = proj();
    run(&mut p, "clip a len 10 from idle").unwrap();
    let r = p.rig.as_ref().unwrap();
    let c = p.clip().unwrap();
    let before = r
        .frame
        .from_world(c.effector_pos(r, &c.sample(r, 6), Effector::RHand).unwrap())
        .1;
    run(&mut p, "f6: rhand move up 0.1").unwrap();
    let r = p.rig.as_ref().unwrap();
    let c = p.clip().unwrap();
    let after = r
        .frame
        .from_world(c.effector_pos(r, &c.sample(r, 6), Effector::RHand).unwrap())
        .1;
    assert!((after - before - 0.1).abs() < 0.005, "{before} {after}");
}

#[test]
fn warnings_carry_frame() {
    let mut p = proj();
    run(&mut p, "clip a len 10").unwrap();
    let r = run(&mut p, "f6: rhand at fwd 3 up 1.4").unwrap();
    assert!(
        r.lines()
            .any(|l| l.starts_with("rhand out of reach by") && l.ends_with("at f6")),
        "{r}"
    );
}
