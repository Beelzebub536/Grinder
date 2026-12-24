mod common;
use common::*;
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
    let out = model.with_file_name("jab_out.glb");
    let _ = std::fs::remove_file(&out);
    let jab = include_str!("golden/jab.txt");
    let calls: Vec<(String, String)> = vec![
        ("rig".into(), format!("load {}", model.display())),
        ("pose".into(), jab.into()),
        ("check".into(), String::new()),
        ("inspect".into(), "f8,f11 rhand,lhand".into()),
        ("export".into(), "jab_out.glb".into()),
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
        replies[4].starts_with("wrote jab_out.glb"),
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
    let side = model.with_extension("grinder.json");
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
