//! The animation command language the AI writes (spec §7).
use crate::core::clip::Ease;
use crate::core::ik::{Effector, Side};
use crate::core::skeleton::Std;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pos {
    pub fwd: f32,
    pub up: f32,
    pub right: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Axis {
    Yaw,
    Pitch,
    Roll,
}

#[derive(Clone, Debug, PartialEq)]
pub enum GoalSpec {
    At(Effector, Pos),
    Move(Effector, Pos),
    Aim(Std, Pos),
    Face(Side, Pos),
    WeaponAim(Pos),
    Rot(Std, Axis, f32),
}

#[derive(Clone, Debug, PartialEq)]
pub enum PoseRef {
    Named(String),
    Frame(u32),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    NewClip {
        name: String,
        len: u32,
        fps: u32,
        from: Option<String>,
    },
    KeyGoals {
        frame: u32,
        goals: Vec<GoalSpec>,
    },
    CopyPose {
        frame: u32,
        src: PoseRef,
    },
    Hold {
        from: u32,
        to: u32,
    },
    Pin {
        eff: Effector,
        from: u32,
        to: u32,
    },
    Ease {
        from: u32,
        to: u32,
        ease: Ease,
    },
    Event {
        name: String,
        frame: u32,
    },
    Airborne {
        from: u32,
        to: u32,
    },
    Del {
        frame: u32,
    },
    Clear(Clear),
    SavePose {
        name: String,
        frame: u32,
    },
    Weapon {
        hand: Side,
        length: f32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Clear {
    Pins,
    Events,
    Airborne,
}

pub const CHEATSHEET: &str = "Write animation commands, one per line or ';'-separated. Meters, character's own view; rig info gives height.
clip NAME len N [fps 30] [from idle|guard|POSE]   new clip, frames 0..N
fN: GOAL ; GOAL ...   set key at frame N. GOALs:
 EFF at POS | EFF move POS   EFF: hips chest head lhand rhand lfoot rfoot weapon_tip
 POS: fwd|back X up|down Y left|right Z, from feet center on floor (move = relative)
 lknee|rknee|lelbow|relbow aim DIR   bend direction, e.g. rknee aim fwd
 lhand|rhand face DIR ; weapon aim DIR   point fist/blade
 BONE yaw|pitch|roll DEG   vs parent; yaw+ turns left; pitch+ swings a hanging limb forward but tilts spine/head back
 BONE: hips spine chest neck head l_/r_ shoulder upperarm forearm hand thigh shin foot toe
fN = POSE|fM ; fA-B hold ; del fN ; save pose NAME fN
EFF pin fA-B   keep planted (no sliding)
ease fA-B in|out|inout|linear|step   (in = slow start, fast end)
event hit fN ; airborne fA-B ; weapon rhand|lhand LENGTH ; clear pins|events|airborne
Attack: anticipation (wind-up, readable) > strike 2-4 frames @30fps > hold 2-4 frames on impact (event hit) > overshoot > recover to idle. Pin planted feet. Then run check.
Example jab, 30 frames: clip jab len 30 from idle ; lfoot pin f0-30 ; rfoot pin f0-30 / f8: wind-up (hands to guard, chest yaw -10) / f11: rhand at fwd 0.55 up 1.42 (scale to height) ; chest yaw 15 / f11-14 hold / f30 = idle / ease f8-11 in / event hit f11. The wind-up must be slower than the strike.";

const TOP: &[&str] = &[
    "clip",
    "ease",
    "event",
    "airborne",
    "del",
    "clear",
    "save",
    "weapon",
    "lfoot",
    "rfoot",
    "lhand",
    "rhand",
    "hips",
    "chest",
    "head",
    "weapon_tip",
];
const DIRS: &[&str] = &["fwd", "back", "up", "down", "left", "right"];
const EASES: &[&str] = &["in", "out", "inout", "linear", "step"];

pub(crate) fn lev(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut d = vec![vec![0; b.len() + 1]; a.len() + 1];
    (0..=a.len()).for_each(|i| d[i][0] = i);
    (0..=b.len()).for_each(|j| d[0][j] = j);
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let c = (a[i - 1] != b[j - 1]) as usize;
            d[i][j] = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + c);
            // swapped neighbours ("rhnad") count as one typo
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[a.len()][b.len()]
}

pub(crate) fn unknown(tok: &str, valid: &[&str]) -> String {
    match valid.iter().map(|v| (lev(tok, v), *v)).min() {
        Some((d, v)) if d <= 2 => format!("unknown '{tok}' (did you mean '{v}'?)"),
        _ => format!("unknown '{tok}'"),
    }
}

fn goal_words() -> Vec<&'static str> {
    let mut v: Vec<&str> = Effector::NAMES.to_vec();
    v.extend(Std::ALL.iter().map(|s| s.name()));
    v.extend(["lknee", "rknee", "lelbow", "relbow", "weapon"]);
    v
}

type R<T> = Result<T, String>;

fn num<T: std::str::FromStr>(t: Option<&&str>) -> R<T> {
    let t = t.ok_or("missing number")?;
    // NaN/inf would poison poses, exports and the project file
    if t.parse::<f64>().is_ok_and(|v| !v.is_finite()) {
        return Err(format!("bad number '{t}'"));
    }
    t.parse().map_err(|_| format!("bad number '{t}'"))
}

fn frame(t: Option<&&str>) -> R<u32> {
    let t = t.ok_or("missing frame (fN)")?;
    t.strip_prefix('f')
        .and_then(|n| n.parse().ok())
        .ok_or_else(|| format!("bad frame '{t}' (use fN)"))
}

fn range(t: Option<&&str>) -> R<(u32, u32)> {
    let t = t.ok_or("missing range (fA-B)")?;
    let bad = || format!("bad range '{t}' (use fA-B)");
    let (a, b) = t
        .strip_prefix('f')
        .and_then(|s| s.split_once('-'))
        .ok_or_else(bad)?;
    let (a, b): (u32, u32) = (
        a.parse().map_err(|_| bad())?,
        b.trim_start_matches('f').parse().map_err(|_| bad())?,
    );
    if a > b {
        return Err(bad());
    }
    Ok((a, b))
}

fn pos(toks: &[&str]) -> R<Pos> {
    if toks.is_empty() {
        return Err("missing position (e.g. fwd 0.5 up 1.2)".into());
    }
    let mut p = Pos::default();
    let mut i = 0;
    while i < toks.len() {
        let w = toks[i];
        if !DIRS.contains(&w) {
            return Err(unknown(w, DIRS));
        }
        let v: f32 = match toks.get(i + 1).and_then(|n| n.parse::<f32>().ok()) {
            Some(v) if !v.is_finite() || v.abs() > 100.0 => {
                return Err(format!("bad number '{}' (max 100 m)", toks[i + 1]));
            }
            Some(v) => {
                i += 1;
                v
            }
            None => 1.0,
        };
        match w {
            "fwd" => p.fwd += v,
            "back" => p.fwd -= v,
            "up" => p.up += v,
            "down" => p.up -= v,
            "right" => p.right += v,
            _ => p.right -= v,
        }
        i += 1;
    }
    Ok(p)
}

fn side(w: &str) -> Option<Side> {
    match w {
        "lhand" => Some(Side::L),
        "rhand" => Some(Side::R),
        _ => None,
    }
}

fn goal(toks: &[&str]) -> R<Vec<GoalSpec>> {
    let (&w, rest) = toks.split_first().ok_or("empty goal")?;
    let verb = *rest
        .first()
        .ok_or_else(|| format!("'{w}' needs a verb (at, move, aim, face, yaw...)"))?;
    let args = &rest[1..];
    Ok(match verb {
        "at" | "move" => {
            let e = Effector::parse(w).ok_or_else(|| unknown(w, &Effector::NAMES))?;
            let p = pos(args)?;
            vec![if verb == "at" {
                GoalSpec::At(e, p)
            } else {
                GoalSpec::Move(e, p)
            }]
        }
        "aim" if w == "weapon" => vec![GoalSpec::WeaponAim(pos(args)?)],
        "aim" => {
            let s = match w {
                "lknee" => Std::LShin,
                "rknee" => Std::RShin,
                "lelbow" => Std::LForeArm,
                "relbow" => Std::RForeArm,
                _ => {
                    return Err(unknown(
                        w,
                        &["lknee", "rknee", "lelbow", "relbow", "weapon"],
                    ));
                }
            };
            vec![GoalSpec::Aim(s, pos(args)?)]
        }
        "face" => vec![GoalSpec::Face(
            side(w).ok_or_else(|| unknown(w, &["lhand", "rhand"]))?,
            pos(args)?,
        )],
        "yaw" | "pitch" | "roll" => {
            let s = Std::parse(w).ok_or_else(|| unknown(w, &Std::ALL.map(|s| s.name())))?;
            rest.chunks(2)
                .map(|c| {
                    let ax = match c[0] {
                        "yaw" => Axis::Yaw,
                        "pitch" => Axis::Pitch,
                        "roll" => Axis::Roll,
                        o => return Err(unknown(o, &["yaw", "pitch", "roll"])),
                    };
                    Ok(GoalSpec::Rot(s, ax, num(c.get(1))?))
                })
                .collect::<R<_>>()?
        }
        _ if !goal_words().contains(&w) => return Err(unknown(w, &goal_words())),
        "pin" | "lock" | "plant" => {
            return Err(format!("pin is its own line, not a goal: {w} pin f0-20"));
        }
        o => {
            return Err(unknown(
                o,
                &["at", "move", "aim", "face", "yaw", "pitch", "roll"],
            ));
        }
    })
}

fn command(toks: &[&str]) -> R<Cmd> {
    let t0 = toks[0];
    let a = |i: usize| toks.get(i);
    if let Some(fr) = t0.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()) {
        return match a(1).copied() {
            Some("=") => {
                let s = a(2).ok_or("missing pose after '='")?;
                Ok(Cmd::CopyPose {
                    frame: fr,
                    src: if s.starts_with('f') && s[1..].parse::<u32>().is_ok() {
                        PoseRef::Frame(frame(Some(s))?)
                    } else {
                        PoseRef::Named(s.to_string())
                    },
                })
            }
            o => Err(format!(
                "after '{t0}' expected '=' or ':' (got {})",
                o.unwrap_or("nothing")
            )),
        };
    }
    if t0.starts_with('f') && t0.contains('-') {
        let (from, to) = range(Some(&t0))?;
        return match a(1).copied() {
            Some("hold") => Ok(Cmd::Hold { from, to }),
            o => Err(unknown(o.unwrap_or(""), &["hold"])),
        };
    }
    match t0 {
        "clip" => {
            let name = a(1).ok_or("clip needs a name")?.to_string();
            let (mut len, mut fps, mut from) = (None, 30, None);
            let mut i = 2;
            while i < toks.len() {
                match toks[i] {
                    "len" => len = Some(num(a(i + 1))?),
                    "fps" => fps = num(a(i + 1))?,
                    "from" => from = Some(a(i + 1).ok_or("from needs a pose")?.to_string()),
                    o => return Err(unknown(o, &["len", "fps", "from"])),
                }
                i += 2;
            }
            let len = len.ok_or("clip needs len N")?;
            if !(1..=3600).contains(&len) || !(1..=240).contains(&fps) {
                return Err("len must be 1..3600, fps 1..240".into());
            }
            Ok(Cmd::NewClip {
                name,
                len,
                fps,
                from,
            })
        }
        "ease" => {
            let (from, to) = range(a(1))?;
            let e = a(2).copied().unwrap_or("");
            let ease = match e {
                "in" => Ease::In,
                "out" => Ease::Out,
                "inout" => Ease::InOut,
                "linear" => Ease::Linear,
                "step" => Ease::Step,
                _ => return Err(unknown(e, EASES)),
            };
            Ok(Cmd::Ease { from, to, ease })
        }
        "event" => Ok(Cmd::Event {
            name: a(1).ok_or("event needs a name")?.to_string(),
            frame: frame(a(2))?,
        }),
        "airborne" => {
            let (from, to) = range(a(1))?;
            Ok(Cmd::Airborne { from, to })
        }
        "del" => Ok(Cmd::Del {
            frame: frame(a(1))?,
        }),
        "clear" => match a(1).copied().unwrap_or("") {
            "pins" => Ok(Cmd::Clear(Clear::Pins)),
            "events" => Ok(Cmd::Clear(Clear::Events)),
            "airborne" => Ok(Cmd::Clear(Clear::Airborne)),
            o => Err(unknown(o, &["pins", "events", "airborne"])),
        },
        "save" => {
            if a(1).copied() != Some("pose") {
                return Err(unknown(a(1).copied().unwrap_or(""), &["pose"]));
            }
            Ok(Cmd::SavePose {
                name: a(2).ok_or("save pose needs a name")?.to_string(),
                frame: frame(a(3))?,
            })
        }
        "weapon" => {
            let h = a(1).copied().unwrap_or("");
            let length: f32 = num(a(2))?;
            if !(0.05..=5.0).contains(&length) {
                return Err("weapon length must be 0.05..5 m".into());
            }
            Ok(Cmd::Weapon {
                hand: side(h).ok_or_else(|| unknown(h, &["lhand", "rhand"]))?,
                length,
            })
        }
        _ if a(1).copied() == Some("pin") => {
            let eff = Effector::parse(t0).ok_or_else(|| unknown(t0, &Effector::NAMES))?;
            let (from, to) = range(a(2))?;
            Ok(Cmd::Pin { eff, from, to })
        }
        _ => Err(unknown(t0, TOP)),
    }
}

pub fn parse(text: &str) -> Result<Vec<Cmd>, String> {
    let mut out = vec![];
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let err = |e: String| format!("line {}: {e}", n + 1);
        let first = line.split_whitespace().next().unwrap_or("");
        if let Some(fr) = first.strip_suffix(':') {
            let frame = frame(Some(&fr)).map_err(err)?;
            let body = &line[first.len()..];
            let goals = body
                .split(';')
                .filter(|g| !g.trim().is_empty())
                .map(|g| goal(&g.split_whitespace().collect::<Vec<_>>()))
                .collect::<R<Vec<_>>>()
                .map_err(err)?
                .concat();
            out.push(Cmd::KeyGoals { frame, goals });
        } else {
            for c in line.split(';').filter(|c| !c.trim().is_empty()) {
                out.push(command(&c.split_whitespace().collect::<Vec<_>>()).map_err(err)?);
            }
        }
    }
    Ok(out)
}
