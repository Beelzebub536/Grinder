//! Numeric checks that replace screenshots (spec §9). Each prints only problems.
use crate::core::clip::Clip;
use crate::core::ik::{self, Effector};
use crate::core::project::Project;
use crate::core::rig::Rig;
use crate::core::skeleton::Std::{self, *};
use glam::{Affine3A, Quat, Vec2, Vec3};

pub const NAMES: [&str; 9] = [
    "slide", "ground", "balance", "limits", "clip", "pop", "arc", "timing", "ends",
];

struct Ctx<'a> {
    rig: &'a Rig,
    clip: &'a Clip,
    frames: Vec<u32>,
    w: Vec<Vec<Affine3A>>,
    rot: Vec<Vec<Quat>>,
    poses: Vec<crate::core::skeleton::Pose>,
    rest: Vec<Affine3A>,
    h: f32,
}

impl Ctx<'_> {
    fn b(&self, s: Std) -> Option<usize> {
        self.rig.map.get(s)
    }
    fn p(&self, f: u32, s: Std) -> Vec3 {
        self.w[f as usize][self.b(s).unwrap()].translation.into()
    }
    /// (fwd, up, right) in the character frame.
    fn c(&self, v: Vec3) -> Vec3 {
        let (a, b, c) = self.rig.frame.from_world(v);
        Vec3::new(a, b, c)
    }
    fn rest_up(&self, s: Std) -> f32 {
        self.c(self.rest[self.b(s).unwrap()].translation.into()).y
    }
    fn ground2(&self, v: Vec3) -> Vec2 {
        let c = self.c(v);
        Vec2::new(c.x, c.z)
    }
}

fn cm(m: f32) -> i32 {
    (m * 100.0).round() as i32
}

/// Group frames into contiguous runs, keeping the worst value per run.
fn runs(hits: &[(u32, f32)]) -> Vec<(u32, u32, f32)> {
    let mut out: Vec<(u32, u32, f32)> = vec![];
    for &(f, v) in hits {
        match out.last_mut() {
            Some(r) if r.1 + 1 == f => {
                r.1 = f;
                if v.abs() > r.2.abs() {
                    r.2 = v
                }
            }
            _ => out.push((f, f, v)),
        }
    }
    out
}

fn fr(a: u32, b: u32) -> String {
    if a == b {
        format!("f{a}")
    } else {
        format!("f{a}-f{b}")
    }
}

pub fn run(rig: &Rig, clip: &Clip, range: Option<(u32, u32)>, only: Option<&[&str]>) -> String {
    let poses = clip.sample_all(rig);
    let (a, b) = range.map_or((0, clip.len), |(a, b)| (a.min(clip.len), b.min(clip.len)));
    let ctx = Ctx {
        rig,
        clip,
        frames: (a..=b).collect(),
        w: poses.iter().map(|p| rig.world(p)).collect(),
        rot: poses.iter().map(|p| p.rot.clone()).collect(),
        poses: poses.clone(),
        rest: rig.rest_world(),
        h: rig.height,
    };
    let needs: [&[Std]; 9] = [
        &[LFoot, RFoot],
        &[LFoot, RFoot],
        &[
            Hips, Chest, Neck, Head, LUpperArm, LForeArm, LHand, RUpperArm, RForeArm, RHand,
            LThigh, LShin, LFoot, RThigh, RShin, RFoot,
        ],
        &[
            LUpperArm, LForeArm, LHand, RUpperArm, RForeArm, RHand, LThigh, LShin, LFoot, RThigh,
            RShin, RFoot,
        ],
        &[
            Hips, Neck, Head, LUpperArm, LForeArm, LHand, RUpperArm, RForeArm, RHand, LThigh,
            LShin, LFoot, RThigh, RShin, RFoot,
        ],
        &[],
        &[LHand, RHand],
        &[LHand, RHand],
        &[],
    ];
    let (mut passed, mut ran) = (0, 0);
    let (mut timing_line, mut fails, mut skips) = (String::new(), vec![], vec![]);
    for (i, name) in NAMES.iter().enumerate() {
        if only.is_some_and(|o| !o.contains(name)) {
            continue;
        }
        if let Some(m) = needs[i].iter().find(|s| ctx.b(**s).is_none()) {
            skips.push(format!("skip {name}: no {}", m.name()));
            continue;
        }
        ran += 1;
        let out = match *name {
            "slide" => slide(&ctx),
            "ground" => ground(&ctx),
            "balance" => balance(&ctx),
            "limits" => limits(&ctx),
            "clip" => self_clip(&ctx),
            "pop" => pop(&ctx),
            "arc" => arc(&ctx),
            "timing" => {
                let (line, warn) = timing(&ctx);
                timing_line = line;
                warn
            }
            _ => ends(&ctx),
        };
        if out.is_empty() {
            passed += 1
        }
        fails.extend(out);
    }
    let mut lines = vec![format!("ok {passed}/{ran}")];
    if !timing_line.is_empty() {
        lines.push(timing_line)
    }
    lines.extend(fails);
    lines.extend(skips);
    lines.join("\n")
}

fn pinned(c: &Ctx, e: Effector, f: u32) -> bool {
    c.clip
        .pins
        .iter()
        .any(|p| p.eff == e && (p.from..=p.to).contains(&f))
}

fn slide(c: &Ctx) -> Vec<String> {
    let mut out = vec![];
    for (s, e, n) in [
        (LFoot, Effector::LFoot, "lfoot"),
        (RFoot, Effector::RFoot, "rfoot"),
    ] {
        let r0 = c.rest_up(s);
        let grounded = |f: u32| pinned(c, e, f) || c.c(c.p(f, s)).y <= r0 + 0.02;
        let hits: Vec<(u32, f32)> = c
            .frames
            .iter()
            .skip(1)
            .filter(|&&f| grounded(f) && grounded(f - 1))
            .map(|&f| (f, c.ground2(c.p(f, s)).distance(c.ground2(c.p(f - 1, s)))))
            .filter(|h| h.1 > 0.01)
            .collect();
        out.extend(
            runs(&hits)
                .into_iter()
                .map(|(a, b, v)| format!("slide {n} {} max {}cm", fr(a, b), cm(v))),
        );
    }
    out
}

fn ground(c: &Ctx) -> Vec<String> {
    let mut out = vec![];
    let mut joints = vec![(LFoot, true), (RFoot, true)];
    for h in [LHand, RHand] {
        if c.b(h).is_some() {
            joints.push((h, false))
        }
    }
    for t in [LToe, RToe] {
        if c.b(t).is_some() {
            joints.push((t, true))
        }
    }
    for (s, foot) in joints {
        let floor = if foot { c.rest_up(s) } else { 0.0 };
        let hits: Vec<(u32, f32)> = c
            .frames
            .iter()
            .map(|&f| (f, c.c(c.p(f, s)).y - floor))
            .filter(|h| h.1 < -0.01)
            .collect();
        out.extend(
            runs(&hits)
                .into_iter()
                .map(|(a, b, v)| format!("ground {} {} {}cm", short(s), fr(a, b), cm(v))),
        );
    }
    let up = |f: u32, s: Std| c.c(c.p(f, s)).y - c.rest_up(s);
    let hits: Vec<(u32, f32)> = c
        .frames
        .iter()
        .filter(|&&f| !c.clip.is_airborne(f))
        .map(|&f| (f, up(f, LFoot).min(up(f, RFoot))))
        .filter(|h| h.1 > 0.05)
        .collect();
    out.extend(
        runs(&hits)
            .into_iter()
            .map(|(a, b, v)| format!("float {} {}cm", fr(a, b), cm(v))),
    );
    out
}

fn short(s: Std) -> String {
    match s {
        LFoot => "lfoot".into(),
        RFoot => "rfoot".into(),
        LHand => "lhand".into(),
        RHand => "rhand".into(),
        o => o.name().into(),
    }
}

/// Winter segment-mass fractions: (from, to-or-self, fraction); COM at segment midpoint.
const MASS: &[(Std, Option<Std>, f32)] = &[
    (Head, None, 0.081),
    (Hips, Some(Neck), 0.497),
    (LUpperArm, Some(LForeArm), 0.028),
    (LForeArm, Some(LHand), 0.016),
    (LHand, None, 0.006),
    (RUpperArm, Some(RForeArm), 0.028),
    (RForeArm, Some(RHand), 0.016),
    (RHand, None, 0.006),
    (LThigh, Some(LShin), 0.100),
    (LShin, Some(LFoot), 0.0465),
    (LFoot, None, 0.0145),
    (RThigh, Some(RShin), 0.100),
    (RShin, Some(RFoot), 0.0465),
    (RFoot, None, 0.0145),
];

pub fn com(rig: &Rig, w: &[Affine3A]) -> Vec3 {
    let p = |s: Std| rig.map.get(s).map(|b| Vec3::from(w[b].translation));
    let (mut sum, mut m) = (Vec3::ZERO, 0.0);
    for &(a, b, f) in MASS {
        let Some(pa) = p(a) else { continue };
        let at = b.and_then(p).map_or(pa, |pb| (pa + pb) * 0.5);
        sum += at * f;
        m += f;
    }
    if m > 0.0 { sum / m } else { Vec3::ZERO }
}

fn hull(mut pts: Vec<Vec2>) -> Vec<Vec2> {
    pts.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let cross = |o: Vec2, a: Vec2, b: Vec2| (a - o).perp_dot(b - o);
    let mut h: Vec<Vec2> = vec![];
    for pass in 0..2 {
        let start = h.len();
        let it: Box<dyn Iterator<Item = &Vec2>> = if pass == 0 {
            Box::new(pts.iter())
        } else {
            Box::new(pts.iter().rev())
        };
        for &p in it {
            while h.len() >= start + 2 && cross(h[h.len() - 2], h[h.len() - 1], p) <= 0.0 {
                h.pop();
            }
            h.push(p);
        }
        h.pop();
    }
    h
}

/// Distance from p to the convex polygon (0 inside) and the outward direction.
fn outside(poly: &[Vec2], p: Vec2) -> (f32, Vec2) {
    if poly.len() < 3 {
        return (0.0, Vec2::ZERO);
    }
    let inside = (0..poly.len())
        .all(|i| (poly[(i + 1) % poly.len()] - poly[i]).perp_dot(p - poly[i]) >= 0.0);
    if inside {
        return (0.0, Vec2::ZERO);
    }
    (0..poly.len())
        .map(|i| {
            let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
            let t = ((p - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
            let q = a + (b - a) * t;
            (p.distance(q), p - q)
        })
        .min_by(|x, y| x.0.total_cmp(&y.0))
        .unwrap()
}

/// Support area of the grounded feet on the floor, in (fwd, right) metres. Empty when no foot is down.
pub fn support(rig: &Rig, w: &[Affine3A]) -> Vec<Vec2> {
    let (m, rest) = (0.04 * rig.height, rig.rest_world());
    let g = |v: Vec3| {
        let (a, _, c) = rig.frame.from_world(v);
        Vec2::new(a, c)
    };
    let mut pts = vec![];
    for (foot, toe) in [(LFoot, LToe), (RFoot, RToe)] {
        let Some(fb) = rig.map.get(foot) else {
            continue;
        };
        let up = |v: Vec3| rig.frame.from_world(v).1;
        if up(w[fb].translation.into()) > up(rest[fb].translation.into()) + 0.02 {
            continue;
        }
        let a = g(w[fb].translation.into());
        let b = rig.map.get(toe).map_or(a, |tb| g(w[tb].translation.into()));
        let d = (b - a).try_normalize().unwrap_or(Vec2::X);
        let n = d.perp();
        for q in [a - d * m, b + d * m] {
            pts.push(q + n * m);
            pts.push(q - n * m);
        }
    }
    if pts.is_empty() { pts } else { hull(pts) }
}

/// How far the centre of mass is outside the support area (0 inside or with no foot down),
/// and the outward direction in (fwd, right).
pub fn com_out(rig: &Rig, w: &[Affine3A]) -> (f32, Vec2) {
    let s = support(rig, w);
    let (a, _, c) = rig.frame.from_world(com(rig, w));
    if s.is_empty() {
        (0.0, Vec2::ZERO)
    } else {
        outside(&s, Vec2::new(a, c))
    }
}

fn balance(c: &Ctx) -> Vec<String> {
    let mut hits = vec![];
    for &f in &c.frames {
        if c.clip.is_airborne(f) || support(c.rig, &c.w[f as usize]).is_empty() {
            continue;
        }
        let (dist, dir) = com_out(c.rig, &c.w[f as usize]);
        if dist > 0.03 {
            hits.push((f, dist, dir))
        }
    }
    let mut out = vec![];
    for (a, b, v) in runs(&hits.iter().map(|h| (h.0, h.1)).collect::<Vec<_>>()) {
        if b - a < 3 {
            continue;
        }
        let dir = hits
            .iter()
            .find(|h| h.0 >= a && h.1 == v)
            .map_or(Vec2::ZERO, |h| h.2);
        let word = if dir.x.abs() >= dir.y.abs() {
            if dir.x > 0.0 { "fwd" } else { "back" }
        } else if dir.y > 0.0 {
            "right"
        } else {
            "left"
        };
        out.push(format!("balance {} com out {}cm {word}", fr(a, b), cm(v)));
    }
    out
}

fn limits(c: &Ctx) -> Vec<String> {
    let mut out = vec![];
    for (u, m, e) in [
        (LThigh, LShin, LFoot),
        (RThigh, RShin, RFoot),
        (LUpperArm, LForeArm, LHand),
        (RUpperArm, RForeArm, RHand),
    ] {
        let bu = c.b(u).unwrap();
        let hits: Vec<(u32, f32)> = c
            .frames
            .iter()
            .map(|&f| {
                let (pu, pm, pe) = (c.p(f, u), c.p(f, m), c.p(f, e));
                let (v1, v2) = (pm - pu, pe - pm);
                let hinge = ik::hinge_now(c.rig, &c.poses[f as usize], bu).unwrap_or(Vec3::ZERO);
                let ang = v1.angle_between(v2).to_degrees();
                (
                    f,
                    if v1.cross(v2).dot(hinge) < 0.0 {
                        -ang
                    } else {
                        ang
                    },
                )
            })
            .filter(|h| h.1 < -5.0 || h.1 > 155.0)
            .collect();
        out.extend(
            runs(&hits)
                .into_iter()
                .map(|(a, b, v)| format!("limits {} {} {}°", m.name(), fr(a, b), v.round() as i32)),
        );
    }
    out
}

fn seg_dist(p1: Vec3, q1: Vec3, p2: Vec3, q2: Vec3) -> f32 {
    let (d1, d2, r) = (q1 - p1, q2 - p2, p1 - p2);
    let (a, e, f) = (d1.dot(d1), d2.dot(d2), d2.dot(r));
    let (s, t) = if a < 1e-9 && e < 1e-9 {
        (0.0, 0.0)
    } else if a < 1e-9 {
        (0.0, (f / e).clamp(0.0, 1.0))
    } else {
        let cc = d1.dot(r);
        if e < 1e-9 {
            ((-cc / a).clamp(0.0, 1.0), 0.0)
        } else {
            let b = d1.dot(d2);
            let den = a * e - b * b;
            let mut s = if den > 1e-9 {
                ((b * f - cc * e) / den).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let mut t = (b * s + f) / e;
            if t < 0.0 {
                t = 0.0;
                s = (-cc / a).clamp(0.0, 1.0)
            } else if t > 1.0 {
                t = 1.0;
                s = ((b - cc) / a).clamp(0.0, 1.0)
            }
            (s, t)
        }
    };
    (p1 + d1 * s).distance(p2 + d2 * t)
}

fn self_clip(c: &Ctx) -> Vec<String> {
    // (name, from, to, radius × height); head is a sphere above the head joint
    let segs: [(&str, Std, Option<Std>, f32); 10] = [
        ("trunk", Hips, Some(Neck), 0.07),
        ("head", Head, None, 0.06),
        ("l_upperarm", LUpperArm, Some(LForeArm), 0.030),
        ("l_forearm", LForeArm, Some(LHand), 0.025),
        ("r_upperarm", RUpperArm, Some(RForeArm), 0.030),
        ("r_forearm", RForeArm, Some(RHand), 0.025),
        ("l_thigh", LThigh, Some(LShin), 0.045),
        ("l_shin", LShin, Some(LFoot), 0.035),
        ("r_thigh", RThigh, Some(RShin), 0.045),
        ("r_shin", RShin, Some(RFoot), 0.035),
    ];
    let adjacent = |a: &str, b: &str| {
        let pair = |x: &str, y: &str| (a == x && b == y) || (a == y && b == x);
        pair("trunk", "head")
            || pair("l_upperarm", "l_forearm")
            || pair("r_upperarm", "r_forearm")
            || pair("l_thigh", "l_shin")
            || pair("r_thigh", "r_shin")
            || pair("l_thigh", "r_thigh")
            || (a == "trunk" && (b.ends_with("upperarm") || b.ends_with("thigh")))
            || (b == "trunk" && (a.ends_with("upperarm") || a.ends_with("thigh")))
    };
    let ends = |f: u32, s: &(&str, Std, Option<Std>, f32)| {
        let a = c.p(f, s.1);
        let b = s.2.map_or(a + c.rig.frame.up * 0.1 * c.h, |e| c.p(f, e));
        if s.2.is_none() {
            let m = (a + b) * 0.5;
            (m, m)
        } else {
            (a, b)
        }
    };
    let mut out = vec![];
    for i in 0..segs.len() {
        for j in i + 1..segs.len() {
            if adjacent(segs[i].0, segs[j].0) {
                continue;
            }
            // forearms touch when both hands hold one grip
            let grip = segs[i].0.ends_with("forearm") && segs[j].0.ends_with("forearm");
            let rr = (segs[i].3 + segs[j].3) * c.h;
            let hits: Vec<(u32, f32)> = c
                .frames
                .iter()
                .filter(|&&f| !(grip && c.p(f, LHand).distance(c.p(f, RHand)) < 0.12 * c.h))
                .map(|&f| {
                    let ((a1, b1), (a2, b2)) = (ends(f, &segs[i]), ends(f, &segs[j]));
                    (f, rr - seg_dist(a1, b1, a2, b2))
                })
                .filter(|h| h.1 > 0.01)
                .collect();
            out.extend(runs(&hits).into_iter().map(|(a, b, v)| {
                format!("clip {}/{} {} {}cm", segs[i].0, segs[j].0, fr(a, b), cm(v))
            }));
        }
    }
    out
}

fn pop(c: &Ctx) -> Vec<String> {
    let mut out = vec![];
    for s in Std::ALL {
        let Some(b) = c.b(s) else { continue };
        let d = |f: u32| -> f32 {
            if f == 0 || f > c.clip.len {
                0.0
            } else {
                c.rot[f as usize - 1][b]
                    .angle_between(c.rot[f as usize][b])
                    .to_degrees()
            }
        };
        for &f in c.frames.iter().skip(1) {
            let (v, n) = (d(f), d(f - 1).max(d(f + 1)));
            if v > 30.0 && v > 3.0 * n {
                out.push(format!("pop {} f{f} {}°", s.name(), v.round() as i32))
            }
        }
    }
    out
}

/// Positions of the strike effector over all frames, and its name.
fn effector_path(c: &Ctx, e: Effector) -> Option<Vec<Vec3>> {
    let w = c.clip.weapon.as_ref();
    (0..=c.clip.len)
        .map(|f| match e.joint() {
            Some(s) => c.b(s).map(|_| c.p(f, s)),
            None => w.map(|w| ik::weapon_tip(c.rig, &c.poses[f as usize], w)),
        })
        .collect()
}

fn strike_path(c: &Ctx) -> (Vec<Vec3>, &'static str) {
    let path = |e: Effector| effector_path(c, e);
    if c.clip.weapon.is_some()
        && let Some(p) = path(Effector::WeaponTip)
    {
        return (p, "weapon_tip");
    }
    let peak = |p: &[Vec3]| {
        p.windows(2)
            .map(|w| w[0].distance(w[1]))
            .fold(0.0, f32::max)
    };
    [
        Effector::LHand,
        Effector::RHand,
        Effector::LFoot,
        Effector::RFoot,
    ]
    .into_iter()
    .filter_map(|e| path(e).map(|p| (p, e.name())))
    .max_by(|a, b| peak(&a.0).total_cmp(&peak(&b.0)))
    .unwrap_or((vec![], "none"))
}

fn speeds(c: &Ctx, p: &[Vec3]) -> Vec<f32> {
    let mut v = vec![0.0];
    v.extend(
        p.windows(2)
            .map(|w| w[0].distance(w[1]) * c.clip.fps as f32),
    );
    v
}

/// Strike window (first, last frame) around the strike effector's peak speed.
fn strike_window(sp: &[f32]) -> Option<(usize, usize, usize, f32)> {
    let (pk, &peak) = sp.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1))?;
    let (mut s0, mut s1) = (pk, pk);
    while s0 > 1 && sp[s0 - 1] > 0.5 * peak {
        s0 -= 1
    }
    while s1 + 1 < sp.len() && sp[s1 + 1] > 0.5 * peak {
        s1 += 1
    }
    Some((s0, s1, pk, peak))
}

fn arc(c: &Ctx) -> Vec<String> {
    let (p, name) = strike_path(c);
    let sp = speeds(c, &p);
    let Some((s0, s1, _, peak)) = strike_window(&sp) else {
        return vec![];
    };
    if peak < 1.0 {
        return vec![];
    }
    c.frames
        .iter()
        .map(|&f| f as usize)
        .filter(|&i| i >= s0.max(2) && i <= s1 && i < p.len())
        .filter_map(|i| {
            let (v0, v1) = (p[i - 1] - p[i - 2], p[i] - p[i - 1]);
            (sp[i] > 0.5 && sp[i - 1] > 0.5 && v0.angle_between(v1).to_degrees() > 90.0)
                .then(|| format!("arc {name} f{i}"))
        })
        .collect()
}

/// Faster than a human can move (scaled to body size): fist ~12 m/s, foot ~16 m/s, blade tip ~60 m/s.
fn too_fast(c: &Ctx) -> Vec<String> {
    let k = c.h / 1.8;
    [
        (Effector::LHand, 12.0),
        (Effector::RHand, 12.0),
        (Effector::LFoot, 16.0),
        (Effector::RFoot, 16.0),
        (Effector::WeaponTip, 60.0),
    ]
    .into_iter()
    .filter_map(|(e, cap)| {
        let peak = speeds(c, &effector_path(c, e)?)
            .into_iter()
            .fold(0.0, f32::max);
        (peak > cap * k).then(|| {
            format!(
                "too fast: {} {peak:.0}m/s (real max ~{:.0}) — spread the move over more frames",
                e.name(),
                cap * k
            )
        })
    })
    .collect()
}

fn timing(c: &Ctx) -> (String, Vec<String>) {
    let (p, _) = strike_path(c);
    let sp = speeds(c, &p);
    let mut warn = too_fast(c);
    let Some((s0, s1, pk, peak)) = strike_window(&sp) else {
        return (String::new(), warn);
    };
    if peak < 1.0 {
        return (format!("timing no strike (peak {peak:.1}m/s)"), warn);
    }
    let mut h = 0;
    while s1 + 1 + h < sp.len() && sp[s1 + 1 + h] < 0.1 * peak {
        h += 1
    }
    let (ant, strike) = (s0 - 1, s1 - s0 + 1);
    let rec = c.clip.len as usize - s1 - h;
    let line = format!(
        "timing ant {ant} strike {strike} hold {h} rec {rec} peak {:.1}m/s f{pk}",
        peak
    );
    if strike >= ant {
        warn.push("weak strike: strike >= anticipation (lengthen the wind-up or make the strike shorter with ease fA-B in)".into());
    }
    (line, warn)
}

fn ends(c: &Ctx) -> Vec<String> {
    let Some(idle) = Project::builtin_poses(c.rig).remove("idle") else {
        return vec![];
    };
    let mut out = vec![];
    for f in [0, c.clip.len] {
        if !c.frames.contains(&f) {
            continue;
        }
        let p = &c.poses[f as usize];
        let worst = Std::ALL
            .iter()
            .filter_map(|s| {
                c.b(*s)
                    .map(|b| (*s, idle.rot[b].angle_between(p.rot[b]).to_degrees()))
            })
            .max_by(|a, b| a.1.total_cmp(&b.1));
        let dh = idle.hips_t.distance(p.hips_t)
            * c.rig
                .skeleton
                .root_world
                .to_scale_rotation_translation()
                .0
                .x;
        if let Some((s, a)) = worst
            && a > 10.0
        {
            out.push(format!("ends f{f} {} {}°", s.name(), a.round() as i32))
        } else if dh > 0.03 {
            out.push(format!("ends f{f} hips {}cm", cm(dh)))
        }
    }
    out
}
