use crate::core::clip::{Clip, Key, Pin};
use crate::core::cmd::{Axis, Clear, Cmd, GoalSpec, Pos, PoseRef};
use crate::core::ik::{self, Goal};
use crate::core::project::Project;
use crate::core::rig::Rig;
use crate::core::skeleton::{Pose, Std};
use std::collections::BTreeMap;

/// Apply commands all-or-nothing. Ok = "ok <n> keys" + warning lines; Err leaves the project untouched.
pub fn apply(project: &mut Project, cmds: Vec<Cmd>) -> Result<String, String> {
    let rig = project
        .rig
        .as_ref()
        .ok_or("no rig loaded — call rig first")?;
    let mut p = project.clone();
    let res = run(&mut p, rig, cmds)?;
    p.rig = project.rig.take();
    *project = p;
    Ok(res)
}

fn lookup(p: &Project, rig: &Rig, name: &str) -> Result<Pose, String> {
    p.poses
        .get(name)
        .cloned()
        .or_else(|| Project::builtin_poses(rig).remove(name))
        .ok_or_else(|| format!("unknown pose '{name}'"))
}

fn run(p: &mut Project, rig: &Rig, cmds: Vec<Cmd>) -> Result<String, String> {
    let mut warn = vec![];
    let f = &rig.frame;
    let dir = |q: Pos| f.dir(q.fwd, q.up, q.right);
    for cmd in cmds {
        if let Cmd::NewClip {
            name,
            len,
            fps,
            from,
        } = &cmd
        {
            let mut c = Clip::new(name, *len, *fps);
            if let Some(from) = from {
                let pose = lookup(p, rig, from)?;
                for k in [0, *len] {
                    c.keys.insert(
                        k,
                        Key {
                            pose: pose.clone(),
                            edited: false,
                        },
                    );
                }
            }
            p.clips.insert(name.clone(), c);
            p.current = Some(name.clone());
            continue;
        }
        let named = match &cmd {
            Cmd::CopyPose {
                src: PoseRef::Named(n),
                ..
            } => Some(lookup(p, rig, n)?),
            _ => None,
        };
        let cur = p
            .current
            .clone()
            .ok_or("no clip — start with: clip <name> len <n>")?;
        let c = p
            .clips
            .get_mut(&cur)
            .ok_or("no clip — start with: clip <name> len <n>")?;
        match cmd {
            Cmd::NewClip { .. } => unreachable!(),
            Cmd::KeyGoals { frame, goals } => {
                c.check_frame(frame)?;
                let start = c
                    .keys
                    .get(&frame)
                    .map_or_else(|| c.sample(rig, frame), |k| k.pose.clone());
                let mut rots: BTreeMap<usize, [f32; 3]> = BTreeMap::new();
                let mut gs = vec![];
                for g in goals {
                    if let GoalSpec::At(e, _) | GoalSpec::Move(e, _) = g
                        && c.pinned(e, frame)
                    {
                        warn.push(format!(
                            "{} is pinned at f{frame}, so this goal has no effect (clear pins, then pin again)",
                            e.name()
                        ));
                    }
                    gs.push(match g {
                        GoalSpec::At(e, q) => Goal::At(e, f.to_world(q.fwd, q.up, q.right)),
                        GoalSpec::Move(e, q) => {
                            let now = c.effector_pos(rig, &start, e).ok_or_else(|| {
                                format!("{} is not available on this rig", e.name())
                            })?;
                            Goal::At(e, now + dir(q))
                        }
                        GoalSpec::Aim(s, q) => Goal::Pole(s, dir(q)),
                        GoalSpec::Face(side, q) => Goal::Face(side, dir(q)),
                        GoalSpec::WeaponAim(q) => Goal::WeaponAim(dir(q)),
                        GoalSpec::Rot(s, ax, deg) => {
                            let r = rots.entry(s.idx()).or_default();
                            r[match ax {
                                Axis::Yaw => 0,
                                Axis::Pitch => 1,
                                Axis::Roll => 2,
                            }] = deg;
                            continue;
                        }
                    });
                }
                gs.extend(
                    rots.into_iter()
                        .map(|(i, [y, pi, ro])| Goal::Rot(Std::ALL[i], f.rot(y, pi, ro))),
                );
                let (pose, w) = ik::solve(rig, &start, &gs, c.weapon.as_ref());
                warn.extend(w.into_iter().map(|w| format!("{w} at f{frame}")));
                c.keys.insert(
                    frame,
                    Key {
                        pose,
                        edited: false,
                    },
                );
            }
            Cmd::CopyPose { frame, src } => {
                c.check_frame(frame)?;
                let pose = match src {
                    PoseRef::Named(_) => named.unwrap_or_else(|| unreachable!()),
                    PoseRef::Frame(m) => {
                        c.check_frame(m)?;
                        c.keys
                            .get(&m)
                            .map_or_else(|| c.sample(rig, m), |k| k.pose.clone())
                    }
                };
                c.keys.insert(
                    frame,
                    Key {
                        pose,
                        edited: false,
                    },
                );
            }
            Cmd::Hold { from, to } => {
                c.check_frame(to)?;
                let pose = c
                    .keys
                    .get(&from)
                    .map_or_else(|| c.sample(rig, from), |k| k.pose.clone());
                c.keys.insert(
                    to,
                    Key {
                        pose,
                        edited: false,
                    },
                );
            }
            Cmd::Pin { eff, from, to } => {
                c.check_frame(to)?;
                c.pins.push(Pin { eff, from, to })
            }
            Cmd::Ease { from, to, ease } => {
                c.check_frame(to)?;
                let ks: Vec<u32> = c.keys.range(from..to).map(|(k, _)| *k).collect();
                if ks.is_empty() {
                    c.eases.insert(from, ease);
                }
                for k in ks {
                    c.eases.insert(k, ease);
                }
            }
            Cmd::Event { name, frame } => {
                c.check_frame(frame)?;
                c.events.push((name, frame))
            }
            Cmd::Airborne { from, to } => {
                c.check_frame(to)?;
                c.airborne.push((from, to))
            }
            Cmd::Del { frame } => {
                c.keys
                    .remove(&frame)
                    .ok_or_else(|| format!("no key at f{frame}"))?;
                c.eases.remove(&frame);
            }
            Cmd::Clear(what) => match what {
                Clear::Pins => c.pins.clear(),
                Clear::Events => c.events.clear(),
                Clear::Airborne => c.airborne.clear(),
            },
            Cmd::SavePose { name, frame } => {
                c.check_frame(frame)?;
                let pose = c.sample(rig, frame);
                p.poses.insert(name, pose);
            }
            Cmd::Weapon { hand, length } => c.weapon = Some(ik::Weapon { hand, length }),
        }
    }
    let n = p.clip().map_or(0, |c| c.keys.len());
    Ok(std::iter::once(format!("ok {n} keys"))
        .chain(warn)
        .collect::<Vec<_>>()
        .join("\n"))
}
