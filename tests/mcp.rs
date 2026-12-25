mod common;
use common::*;
use grinder::core::skeleton::Std;
use grinder::mcp::{Arg, Grinder, Lines};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;

fn text(r: CallToolResult) -> String {
    let v = serde_json::to_value(&r).unwrap();
    v["content"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}
fn a(s: &str) -> Parameters<Arg> {
    Parameters(Arg { cmd: s.into() })
}

/// Runs a full jab session; returns (request + reply chars, check reply, all replies).
fn session() -> (usize, String, Vec<String>) {
    let g = Grinder::new();
    let model = write_tmp(build(Opts::default()));
    // unique per call: tests run in parallel
    let out_name = format!(
        "{}_jab_out.glb",
        model.file_stem().unwrap().to_string_lossy()
    );
    let out = model.with_file_name(&out_name);
    let _ = std::fs::remove_file(&out);
    let jab = include_str!("golden/jab.txt");
    let calls: Vec<(String, String)> = vec![
        ("rig".into(), format!("load {}", model.display())),
        ("pose".into(), jab.into()),
        ("check".into(), String::new()),
        ("inspect".into(), "f8,f11 rhand,lhand".into()),
        ("export".into(), out_name.clone()),
    ];
    let mut replies = vec![];
    let mut chars = 0;
    for (tool, arg) in calls {
        let r = match tool.as_str() {
            "rig" => g.rig(a(&arg)),
            "pose" => g.pose(Parameters(Lines { lines: arg.clone() })),
            "check" => g.check(a(&arg)),
            "inspect" => g.inspect(a(&arg)),
            _ => g.export(a(&arg)),
        };
        let t = text(r);
        chars += arg.len() + t.len();
        replies.push(t);
    }
    (chars, replies[2].clone(), replies)
}

#[test]
fn full_session_jab() {
    let (_, check, replies) = session();
    for r in &replies {
        assert!(!r.starts_with("error:"), "{replies:?}")
    }
    assert!(check.starts_with("ok 9/9"), "{check}");
    assert!(
        replies[4].starts_with("wrote ") && replies[4].contains("_jab_out.glb"),
        "{}",
        replies[4]
    );
}

#[test]
fn errors_are_text_results() {
    let g = Grinder::new();
    assert_eq!(
        text(g.pose(Parameters(Lines {
            lines: "clip a len 4".into()
        }))),
        "error: no rig loaded — call rig first"
    );
}

#[test]
fn schemas_within_budget() {
    let json = serde_json::to_string(&Grinder::tool_router().list_all()).unwrap();
    assert!(json.len() / 4 < 1500, "{}", json.len());
}

#[test]
fn session_io_within_budget() {
    let (chars, _, _) = session();
    assert!(chars / 4 < 10_000, "{chars}");
}

#[test]
fn sidecar_written_after_pose() {
    let g = Grinder::new();
    let model = write_tmp(build(Opts::default()));
    text(g.rig(a(&format!("load {}", model.display()))));
    text(g.pose(Parameters(Lines {
        lines: "clip a len 4 from idle".into(),
    })));
    let side = grinder::core::project::sidecar_path(&model);
    assert!(std::fs::read_to_string(side).unwrap().contains("\"a\""));
    // reload picks the clip back up
    let g2 = Grinder::new();
    assert!(text(g2.rig(a(&format!("load {}", model.display())))).contains("clips: a"));
}

#[test]
fn contact_sheet_returns_image() {
    let g = Grinder::new();
    let model = write_tmp(build(Opts::default()));
    text(g.rig(a(&format!("load {}", model.display()))));
    text(g.pose(Parameters(Lines {
        lines: "clip a len 12 from idle".into(),
    })));
    let v = serde_json::to_value(g.contact_sheet(a("every 4 side"))).unwrap();
    assert_eq!(v["content"][0]["mimeType"], "image/png");
    assert_eq!(
        v["content"][1]["text"],
        "cells L→R, top→bottom: f0 f4 f8 f12"
    );
}

#[test]
fn huge_frame_range_is_rejected() {
    let g = Grinder::new();
    let model = write_tmp(build(Opts::default()));
    text(g.rig(a(&format!("load {}", model.display()))));
    text(g.pose(Parameters(Lines {
        lines: "clip a len 4".into(),
    })));
    let t = std::time::Instant::now();
    assert!(text(g.inspect(a("f0-4000000000 rhand"))).starts_with("error: "));
    assert!(t.elapsed().as_secs() < 1, "took {:?}", t.elapsed());
}

fn loaded() -> (Grinder, std::path::PathBuf) {
    let g = Grinder::new();
    let model = write_tmp(build(Opts::default()));
    text(g.rig(a(&format!("load {}", model.display()))));
    (g, model)
}
fn pose(g: &Grinder, s: &str) -> String {
    text(g.pose(Parameters(Lines { lines: s.into() })))
}

#[test]
fn nan_and_inf_rejected() {
    let (g, _) = loaded();
    pose(&g, "clip a len 10");
    assert!(pose(&g, "f5: hips at up NaN").starts_with("error: "));
    assert!(pose(&g, "f5: hips yaw inf").starts_with("error: "));
    // would overflow to infinity and save as null
    assert!(pose(&g, "f5: hips move up 3e38").starts_with("error: "));
}

#[test]
fn duplicate_map_refused_and_server_survives() {
    let (g, _) = loaded();
    assert!(text(g.rig(a("map l_hand=l_forearm"))).starts_with("error: "));
    pose(&g, "clip a len 10");
    assert!(pose(&g, "f5: lhand at fwd 0.3 up 1.2").starts_with("ok"));
}

#[test]
fn stale_sidecar_is_dropped() {
    let (g, model) = loaded();
    pose(&g, "clip a len 10 from idle");
    let side = grinder::core::project::sidecar_path(&model);
    let mut j: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&side).unwrap()).unwrap();
    j["map"]["by_std"][0] = serde_json::json!(999);
    std::fs::write(&side, j.to_string()).unwrap();
    let g2 = Grinder::new();
    let r = text(g2.rig(a(&format!("load {}", model.display()))));
    assert!(r.contains("doesn't match this model"), "{r}");
    // the old work is kept, not overwritten
    let bak = std::fs::read_to_string(side.with_extension("json.bak")).unwrap();
    assert!(bak.contains(r#""a":"#), "{bak}");
    pose(&g2, "clip b len 4");
    assert!(text(g2.check(a(""))).starts_with("ok "));
}

#[test]
fn rename_onto_existing_refused() {
    let (g, _) = loaded();
    pose(&g, "clip a len 10\nclip b len 20");
    assert!(text(g.clip(a("rename a b"))).starts_with("error: "));
}

#[test]
fn export_needs_glb_and_allows_spaces() {
    let (g, model) = loaded();
    pose(&g, "clip a len 4");
    assert!(text(g.export(a("notes.txt"))).starts_with("error: "));
    let dir = model.parent().unwrap().join("with space");
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("a b.glb");
    let _ = std::fs::remove_file(&out);
    let r = text(g.export(a(&format!("{} force", out.display()))));
    assert!(
        r.starts_with("wrote ") && r.contains("a b.glb 1 clips"),
        "{r}"
    );
    // lowercase İ is longer than İ: the .glb search must not cut inside a character
    let r = text(g.export(a(&format!("{} force", dir.join("İ.glb").display()))));
    assert!(r.starts_with("wrote "), "{r}");
}

#[test]
fn builtin_loads_mannequin() {
    let g = Grinder::new();
    let r = text(g.rig(a("builtin")));
    assert!(r.starts_with("65 bones, mapped 21/21, height 183cm"), "{r}");
    assert!(pose(&g, "clip a len 10 from idle").starts_with("ok"));
}

#[test]
fn failed_map_changes_nothing() {
    let (g, _) = loaded();
    let l_toe = || {
        let s = g.session().0;
        let s = s.lock().unwrap();
        s.p.rig.as_ref().unwrap().map.get(Std::LToe)
    };
    let before = l_toe();
    // first pair is fine, second is a typo: nothing may stick
    let r = text(g.rig(a("map l_toe=head_end r_toe=nope")));
    assert!(r.starts_with("error: "), "{r}");
    assert_eq!(l_toe(), before);
}

#[test]
fn check_range_order_does_not_matter() {
    let (g, _) = loaded();
    pose(&g, "clip a len 10 from idle\nf5: hips move down 0.5");
    let fwd = text(g.check(a("f0-10 ground")));
    assert!(fwd.contains("ground lfoot"), "{fwd}");
    assert_eq!(text(g.check(a("f10,f0 ground"))), fwd);
}

#[test]
fn pinned_goal_warns_and_clear_removes() {
    let (g, _) = loaded();
    let r = pose(
        &g,
        "clip a len 10 from idle\nlfoot pin f0-10\nf5: lfoot at fwd 0.5 up 0.5",
    );
    assert!(r.contains("lfoot is pinned at f5"), "{r}");
    pose(&g, "event hit f8\nclear events\nevent hit f5\nclear pins");
    let s = g.session().0;
    let s = s.lock().unwrap();
    let c = s.p.clip().unwrap();
    assert_eq!(c.events, vec![("hit".to_string(), 5)]);
    assert!(c.pins.is_empty());
}

#[test]
fn short_spine_rig_exports_clean() {
    let g = Grinder::new();
    let model = write_tmp(build(Opts {
        no_chest: true,
        ..Opts::default()
    }));
    let r = text(g.rig(a(&format!("load {}", model.display()))));
    assert!(r.contains("mapped 20/21"), "{r}");
    for out in [
        pose(&g, include_str!("golden/jab.txt")),
        text(g.check(a(""))),
        text(g.export(a(&format!(
            "{}_out.glb force",
            model.file_stem().unwrap().to_string_lossy()
        )))),
    ] {
        assert!(!out.contains("internal error"), "{out}");
    }
}
