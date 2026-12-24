use crate::core::checks::com;
use crate::core::clip::Clip;
use crate::core::cmd::unknown;
use crate::core::ik::Effector;
use crate::core::rig::Rig;
use crate::core::skeleton::Std;
use glam::Vec3;

/// Joint positions in cm (fwd,up,right), one line per frame.
pub fn inspect(rig: &Rig, clip: &Clip, frames: &[u32], what: &[String]) -> Result<String, String> {
    let mut items: Vec<String> = what.to_vec();
    if items.is_empty() {
        items = Effector::NAMES
            .iter()
            .filter(|n| **n != "weapon_tip" || clip.weapon.is_some())
            .map(|s| s.to_string())
            .collect();
    }
    let mut valid: Vec<&str> = Effector::NAMES.to_vec();
    valid.extend(Std::ALL.iter().map(|s| s.name()));
    valid.push("com");
    for it in &items {
        if !valid.contains(&it.as_str()) {
            return Err(unknown(it, &valid));
        }
    }
    let mut out = vec!["cm fwd,up,right".to_string()];
    for &f in frames {
        if f > clip.len {
            return Err(format!("f{f} past clip end (len {})", clip.len));
        }
        let pose = clip.sample(rig, f);
        let w = rig.world(&pose);
        let mut line = format!("f{f}");
        for it in &items {
            let p: Option<Vec3> = if it == "com" {
                Some(com(rig, &w))
            } else if let Some(e) = Effector::parse(it) {
                clip.effector_pos(rig, &pose, e)
            } else {
                Std::parse(it)
                    .and_then(|s| rig.map.get(s))
                    .map(|b| w[b].translation.into())
            };
            match p {
                Some(p) => {
                    let (a, b, c) = rig.frame.from_world(p);
                    line += &format!(
                        " {it} {},{},{}",
                        (a * 100.0).round() as i32,
                        (b * 100.0).round() as i32,
                        (c * 100.0).round() as i32
                    )
                }
                None => line += &format!(" {it} n/a"),
            }
        }
        out.push(line);
    }
    Ok(out.join("\n"))
}
