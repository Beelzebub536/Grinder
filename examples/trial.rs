//! Dev harness: load a model, run a command script (positions scaled from a 1.8 m figure
//! to the model's height), print the mapping and checks, export the result.
//! cargo run --example trial -- <model.glb> <script.txt> <out.glb>
use grinder::core::{apply, automap, checks, cmd, export, project::Project, rig};

fn scale(script: &str, k: f32) -> String {
    script
        .lines()
        .map(|l| {
            let t: Vec<&str> = l.split_whitespace().collect();
            t.iter()
                .enumerate()
                .map(|(i, w)| {
                    let after_dir =
                        i > 0 && ["fwd", "back", "up", "down", "left", "right"].contains(&t[i - 1]);
                    match (after_dir, w.parse::<f32>()) {
                        (true, Ok(v)) => format!("{:.3}", v * k),
                        _ => w.to_string(),
                    }
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let r = rig::load_glb(a[1].as_ref()).unwrap_or_else(|e| panic!("{e}"));
    println!(
        "{} bones, mapped {}/21, height {:.2}m, fwd {:?}",
        r.skeleton.bones.len(),
        21 - r.map.unmapped().len(),
        r.height,
        r.frame.fwd
    );
    let d = automap::describe_unmapped(&r);
    if !d.is_empty() {
        println!("unmapped {:?}\n{d}", r.map.unmapped())
    }
    for s in grinder::core::skeleton::Std::ALL {
        if let Some(b) = r.map.get(s) {
            print!("{}={} ", s.name(), r.skeleton.bones[b].name)
        }
    }
    println!();
    let k = r.height / 1.8;
    let mut p = Project {
        rig: Some(r),
        ..Project::default()
    };
    let script = scale(&std::fs::read_to_string(&a[2]).unwrap(), k);
    match apply::apply(&mut p, cmd::parse(&script).unwrap()) {
        Ok(o) => println!("{o}"),
        Err(e) => {
            println!("apply error: {e}");
            return;
        }
    }
    let (r, c) = (p.rig.as_ref().unwrap(), p.clip().unwrap());
    println!("{}", checks::run(r, c, None, None));
    if let Some(out) = a.get(3) {
        println!(
            "{}",
            export::export(
                r,
                &[c],
                out.as_ref(),
                export::ExportOpts {
                    root_motion: false,
                    force: true,
                    clips_only: std::env::var("CLIPS_ONLY").is_ok()
                }
            )
            .unwrap_or_else(|e| e)
        )
    }
}
