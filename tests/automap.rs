mod common;
use common::*;
use grinder::core::automap::describe_unmapped;
use grinder::core::skeleton::Std;

fn map(o: Opts) -> (grinder::core::rig::Rig, grinder::core::automap::Mapping) {
    let r = load(o);
    let m = r.map.clone();
    (r, m)
}

#[test]
fn maps_standard_names_fully() {
    assert!(map(Opts::default()).1.unmapped().is_empty());
}

#[test]
fn maps_mixamo_names_fully() {
    assert!(
        map(Opts {
            naming: Naming::Mixamo,
            ..Opts::default()
        })
        .1
        .unmapped()
        .is_empty()
    );
}

#[test]
fn maps_unreal_names_fully() {
    assert!(
        map(Opts {
            naming: Naming::Unreal,
            ..Opts::default()
        })
        .1
        .unmapped()
        .is_empty()
    );
}

#[test]
fn gibberish_names_fall_back_to_positions() {
    let (r, m) = map(Opts {
        naming: Naming::Gibberish,
        ..Opts::default()
    });
    assert!(m.unmapped().is_empty(), "{:?}", m.unmapped());
    let w = r.rest_world();
    for (s, x) in [
        (Std::LHand, 0.70),
        (Std::RHand, -0.70),
        (Std::LToe, 0.10),
        (Std::RShin, -0.10),
        (Std::Head, 0.0),
    ] {
        assert!(
            (w[m.get(s).unwrap()].translation.x - x).abs() < 1e-4,
            "{s:?}"
        );
    }
    assert!((w[m.get(Std::Chest).unwrap()].translation.y - 1.25).abs() < 1e-4);
    assert!((w[m.get(Std::LForeArm).unwrap()].translation.x - 0.45).abs() < 1e-4);
}

#[test]
fn missing_toes_still_maps_rest() {
    assert_eq!(
        map(Opts {
            toes: false,
            ..Opts::default()
        })
        .1
        .unmapped(),
        vec![Std::LToe, Std::RToe]
    );
}

#[test]
fn describe_unmapped_format() {
    let r = load(Opts {
        toes: false,
        naming: Naming::Gibberish,
        ..Opts::default()
    });
    let d = describe_unmapped(&r);
    assert!(
        d.lines()
            .all(|l| l.starts_with("? ") && l.contains(" parent ")),
        "{d}"
    );
    assert!(describe_unmapped(&load(Opts::default())).is_empty());
}

#[test]
fn short_spine_maps_each_bone_once() {
    let (_, m) = map(Opts {
        no_chest: true,
        ..Opts::default()
    });
    assert!(m.get(Std::Spine).is_some());
    assert_eq!(m.get(Std::Chest), None);
}
