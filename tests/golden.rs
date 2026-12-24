mod common;
use common::*;
use grinder::core::apply::apply;
use grinder::core::checks::run;
use grinder::core::cmd::parse;
use grinder::core::export::{ExportOpts, export};
use grinder::core::project::Project;

const CLIPS: [(&str, &str); 3] = [
    ("jab", include_str!("golden/jab.txt")),
    ("overhead", include_str!("golden/overhead.txt")),
    ("kick", include_str!("golden/kick.txt")),
];

fn proj(script: &str) -> Project {
    let mut p = Project {
        rig: Some(load(Opts::default())),
        ..Project::default()
    };
    let r = apply(&mut p, parse(script).unwrap()).unwrap();
    assert!(
        !r.contains("out of reach"),
        "{}\n{r}",
        script.lines().next().unwrap()
    );
    p
}

#[test]
fn golden_clips_pass_all_checks() {
    let mut bad = vec![];
    for (name, script) in CLIPS {
        let p = proj(script);
        let o = run(p.rig.as_ref().unwrap(), p.clip().unwrap(), None, None);
        if !o.starts_with("ok 9/9") || o.contains("weak strike") {
            bad.push(format!("== {name}\n{o}"))
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn golden_clips_export() {
    let dir = std::env::temp_dir().join(format!("grinder-golden-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, script) in CLIPS {
        let p = proj(script);
        let out = dir.join(format!("{name}.glb"));
        export(
            p.rig.as_ref().unwrap(),
            &[p.clip().unwrap()],
            &out,
            ExportOpts {
                root_motion: false,
                force: true,
                clips_only: false,
            },
        )
        .unwrap();
    }
}
