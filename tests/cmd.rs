use grinder::core::clip::Ease;
use grinder::core::cmd::*;
use grinder::core::ik::Effector;
use grinder::core::skeleton::Std;

#[allow(dead_code)]
pub const SPEC_EXAMPLE: &str = "clip punch_r len 24 fps 30 from idle
f0 = idle
f6: rhand at fwd 0.15 up 1.35 right 0.1 ; hips yaw -25 ; chest yaw -20 ; rknee aim fwd
f9: rhand at fwd 0.75 up 1.45 right 0.05 ; hips yaw 20 ; chest yaw 25
lfoot pin f0-24 ; rfoot pin f0-24
f9-12 hold
f24 = idle
ease f6-9 in ; ease f12-24 out
event hit f9";

#[test]
fn parses_spec_example() {
    assert_eq!(parse(SPEC_EXAMPLE).unwrap().len(), 11);
}

#[test]
fn key_line_goals() {
    let c =
        parse("f6: rhand at fwd 0.15 up 1.35 right 0.1 ; hips yaw -25 ; rknee aim fwd").unwrap();
    let Cmd::KeyGoals {
        frame: 6, goals, ..
    } = &c[0]
    else {
        panic!("{c:?}")
    };
    assert_eq!(goals.len(), 3);
    assert!(matches!(
        goals[0],
        GoalSpec::At(
            Effector::RHand,
            Pos {
                fwd: 0.15,
                up: 1.35,
                right: 0.1
            }
        )
    ));
    assert!(matches!(
        goals[1],
        GoalSpec::Rot(Std::Hips, Axis::Yaw, -25.0)
    ));
    assert!(matches!(
        goals[2],
        GoalSpec::Aim(
            Std::RShin,
            Pos {
                fwd: 1.0,
                up: 0.0,
                right: 0.0
            }
        )
    ));
}

#[test]
fn left_negates_right() {
    let c = parse("f1: lhand at left 0.2").unwrap();
    let Cmd::KeyGoals { goals, .. } = &c[0] else {
        panic!()
    };
    assert!(matches!(goals[0], GoalSpec::At(_, Pos { right: -0.2, .. })));
}

#[test]
fn typo_suggests() {
    assert_eq!(
        parse("f6: rhnd at fwd 1").unwrap_err(),
        "line 1: unknown 'rhnd' (did you mean 'rhand'?)"
    );
}

#[test]
fn bad_number() {
    assert!(
        parse("f6: rhand at fwd abc")
            .unwrap_err()
            .starts_with("line 1:")
    );
}

#[test]
fn comments_and_blank_lines_ignored() {
    let c = parse(
        "# hello\n\nease f0-4 step\n  # x\nweapon rhand 0.9\nsave pose p f3\ndel f2\nairborne f1-3",
    )
    .unwrap();
    assert!(matches!(
        c[0],
        Cmd::Ease {
            from: 0,
            to: 4,
            ease: Ease::Step
        }
    ));
    assert_eq!(c.len(), 5);
}

#[test]
fn cheatsheet_fits_budget() {
    assert!(CHEATSHEET.len() <= 1600, "{}", CHEATSHEET.len());
}

#[test]
fn pin_inside_key_line_explains_syntax() {
    let e = parse("f0: rfoot pin").unwrap_err();
    assert!(e.contains("rfoot pin f0-"), "{e}");
}

#[test]
fn swapped_letters_suggest_the_right_word() {
    assert_eq!(
        parse("f6: rhnad at fwd 1").unwrap_err(),
        "line 1: unknown 'rhnad' (did you mean 'rhand'?)"
    );
}
