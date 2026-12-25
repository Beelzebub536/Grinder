mod common;
use common::*;
use grinder::mcp::{Arg, Grinder, Lines};
use rmcp::handler::server::wrapper::Parameters;

fn setup() -> Grinder {
    let g = Grinder::new();
    let model = write_tmp(build(Opts::default()));
    g.rig(Parameters(Arg {
        cmd: format!("load {}", model.display()),
    }));
    g
}
fn pose(g: &Grinder, s: &str) {
    g.pose(Parameters(Lines { lines: s.into() }));
}
fn keys(g: &Grinder) -> Vec<u32> {
    let (s, _) = g.session();
    let s = s.lock().unwrap();
    s.p.clip()
        .map(|c| c.keys.keys().copied().collect())
        .unwrap_or_default()
}

#[test]
fn undo_restores_after_ai_pose() {
    let g = setup();
    pose(&g, "clip a len 10");
    pose(&g, "f5: rhand at fwd 0.3 up 1.2");
    assert_eq!(keys(&g), vec![5]);
    let (s, _) = g.session();
    assert!(s.lock().unwrap().undo());
    assert!(keys(&g).is_empty());
    assert!(s.lock().unwrap().p.rig.is_some());
}

#[test]
fn redo_reapplies_and_new_edit_clears_redo() {
    let g = setup();
    pose(&g, "clip a len 10\nf5: rhand at fwd 0.3 up 1.2");
    let (s, _) = g.session();
    s.lock().unwrap().undo();
    assert!(s.lock().unwrap().redo());
    assert_eq!(keys(&g), vec![5]);
    s.lock().unwrap().undo();
    pose(&g, "clip b len 4");
    assert!(!s.lock().unwrap().can_redo());
}

#[test]
fn history_capped_at_100() {
    let g = setup();
    pose(&g, "clip a len 200");
    for f in 0..120 {
        pose(&g, &format!("f{f}: rhand at fwd 0.3 up 1.2"));
    }
    let (s, _) = g.session();
    let mut n = 0;
    while s.lock().unwrap().undo() {
        n += 1
    }
    assert_eq!(n, 100);
}

#[test]
fn ai_version_tracks_ai_calls_and_reads_do_not_add_steps() {
    let g = setup();
    pose(&g, "clip a len 10\nf5: rhand at fwd 0.3 up 1.2");
    g.check(Parameters(Arg { cmd: String::new() }));
    let (s, _) = g.session();
    let mut s = s.lock().unwrap();
    assert!(s.ai["a"].keys.contains_key(&5));
    assert!(s.undo());
    assert!(!s.can_undo(), "check must not add an undo step");
}

#[test]
fn ai_version_keeps_the_users_unsent_edits_out() {
    let g = setup();
    pose(&g, "clip a len 10 from idle\nf5: rhand at fwd 0.3 up 1.2");
    let (s, _) = g.session();
    let ai_f5 = serde_json::to_string(&s.lock().unwrap().ai["a"].keys[&5].pose).unwrap();
    {
        // the user edits f5 in the viewer
        let mut st = s.lock().unwrap();
        let st = &mut *st;
        let rig = st.p.rig.as_ref().unwrap();
        let c = st.p.clips.get_mut("a").unwrap();
        let moved = grinder::core::edit::drag(
            rig,
            c,
            5,
            grinder::core::ik::Effector::RHand,
            rig.frame.to_world(0.4, 1.4, 0.2),
            false,
        )
        .unwrap();
        grinder::core::edit::set_key(c, 5, moved);
    }
    pose(&g, "f8: lhand at fwd 0.3 up 1.2");
    let st = s.lock().unwrap();
    assert_eq!(
        serde_json::to_string(&st.ai["a"].keys[&5].pose).unwrap(),
        ai_f5,
        "user's f5 edit must not become the AI's version"
    );
    assert!(st.ai["a"].keys.contains_key(&8));
}

#[test]
fn undo_restores_the_joint_mapping() {
    let g = setup();
    let (s, _) = g.session();
    let names: Vec<String> = s
        .lock()
        .unwrap()
        .p
        .rig
        .as_ref()
        .unwrap()
        .skeleton
        .bones
        .iter()
        .map(|b| b.name.clone())
        .collect();
    let before = s.lock().unwrap().p.rig.as_ref().unwrap().map.clone();
    g.rig(Parameters(Arg {
        cmd: format!(
            "map l_toe={}",
            names.iter().find(|n| n.contains("finger1")).unwrap()
        ),
    }));
    assert!(s.lock().unwrap().undo());
    assert_eq!(s.lock().unwrap().p.rig.as_ref().unwrap().map, before);
}
