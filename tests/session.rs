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
