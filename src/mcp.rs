//! MCP tools: each takes one string so schemas stay tiny (spec §8).
use crate::core::{
    apply, automap, checks, cmd, export, frame, inspect,
    project::{self, Project},
    rig,
    session::Session,
    sheet,
    skeleton::Std,
};
use base64::Engine;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock};
use rmcp::{schemars, tool, tool_router};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Deserialize, schemars::JsonSchema)]
pub struct Arg {
    pub cmd: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
pub struct Lines {
    pub lines: String,
}

#[derive(Clone)]
pub struct Grinder {
    state: Arc<Mutex<Session>>,
    /// Pinged after every change so open viewers refresh.
    changed: tokio::sync::broadcast::Sender<()>,
    viewer_url: Arc<tokio::sync::OnceCell<String>>,
}

impl Default for Grinder {
    fn default() -> Self {
        Grinder {
            state: Arc::default(),
            changed: tokio::sync::broadcast::channel(16).0,
            viewer_url: Arc::default(),
        }
    }
}

type R = Result<String, String>;

fn reply(r: R) -> CallToolResult {
    CallToolResult::success(vec![ContentBlock::text(
        r.unwrap_or_else(|e| format!("error: {e}")),
    )])
}

/// "f9,f12,f0-4" → frames
fn frames(s: &str) -> Result<Vec<u32>, String> {
    let mut out = vec![];
    for part in s.split(',').filter(|p| !p.is_empty()) {
        let p = part
            .strip_prefix('f')
            .ok_or_else(|| format!("bad frame '{part}' (use fN or fA-B)"))?;
        let bad = || format!("bad frame '{part}'");
        match p.split_once('-') {
            Some((a, b)) => {
                let (a, b): (u32, u32) = (
                    a.parse().map_err(|_| bad())?,
                    b.trim_start_matches('f').parse().map_err(|_| bad())?,
                );
                if b < a || b - a > 3600 {
                    return Err(format!("bad range '{part}' (max 3600 frames)"));
                }
                out.extend(a..=b)
            }
            None => out.push(p.parse().map_err(|_| bad())?),
        }
    }
    Ok(out)
}

/// The bundled CC0 mannequin, copied to the data folder so it has a real path (exports and the viewer need one).
fn builtin_path() -> Result<PathBuf, String> {
    const MANNEQUIN: &[u8] = include_bytes!("../assets/mannequin.glb");
    let p = project::data_dir().join("builtin").join("mannequin.glb");
    if std::fs::read(&p).ok().as_deref() != Some(MANNEQUIN) {
        std::fs::create_dir_all(p.parent().unwrap())
            .map_err(|e| format!("can't write {}: {e}", p.display()))?;
        std::fs::write(&p, MANNEQUIN).map_err(|e| format!("can't write {}: {e}", p.display()))?;
    }
    Ok(p)
}

impl Grinder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Shared state and change signal, for the viewer.
    pub fn session(&self) -> (Arc<Mutex<Session>>, tokio::sync::broadcast::Sender<()>) {
        (self.state.clone(), self.changed.clone())
    }

    /// Run an AI tool step. If it changed the project, that is one undo step and the
    /// new AI version of the clips. A failed step leaves the project as it was.
    fn with<T>(&self, f: impl FnOnce(&mut Project) -> Result<T, String>) -> Result<T, String> {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let before = s.p.clone();
        let snap = |p: &Project| serde_json::to_string(p).unwrap_or_default();
        // a bug must not take the whole session down
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&mut s.p)))
            .unwrap_or_else(|_| Err("internal error (please report it); state kept".into()));
        if r.is_err() {
            let rig = s.p.rig.take();
            s.p = before;
            s.p.rig = rig;
        } else if snap(&before) != snap(&s.p) {
            s.merge_ai(&before);
            s.commit(before);
            let _ = self.changed.send(());
        }
        r
    }

    fn summary(p: &Project) -> String {
        let r = p.rig.as_ref().unwrap();
        let mut s = format!(
            "{} bones, mapped {}/21, height {}cm",
            r.skeleton.bones.len(),
            21 - r.map.unmapped().len(),
            (r.height * 100.0).round()
        );
        if !(0.3..=3.0).contains(&r.height) {
            s += "\nwarning: unusual height — is the model in centimeters? scale it to meters";
        }
        if !p.clips.is_empty() {
            s += &format!(
                "\nclips: {}",
                p.clips.keys().cloned().collect::<Vec<_>>().join(" ")
            )
        }
        let d = automap::describe_unmapped(r);
        if !d.is_empty() {
            s += &format!(
                "\nunmapped: {}\n{}map with: rig map <std>=<bone>",
                r.map
                    .unmapped()
                    .iter()
                    .map(|s| s.name())
                    .collect::<Vec<_>>()
                    .join(" "),
                d
            )
        }
        s
    }

    fn rig_cmd(&self, cmd: &str) -> R {
        let (verb, rest) = cmd.trim().split_once(' ').unwrap_or((cmd.trim(), ""));
        match verb {
            "load" | "builtin" => {
                let path = if verb == "builtin" {
                    builtin_path()?
                } else {
                    PathBuf::from(rest.trim())
                };
                let mut r = rig::load_glb(&path).map_err(|e| e.to_string())?;
                let side = project::sidecar_path(&path);
                // older versions saved next to the model
                let legacy = path.with_extension("grinder.json");
                let src = if side.exists() {
                    Some(&side)
                } else {
                    Some(&legacy).filter(|l| l.exists())
                };
                let mut p = if let Some(src) = src {
                    Project::load(src).map_err(|e| format!("bad {}: {e}", src.display()))?
                } else {
                    Project::default()
                };
                let n = r.skeleton.bones.len();
                let fits = p
                    .map
                    .as_ref()
                    .is_none_or(|m| m.by_std.iter().flatten().all(|&b| b < n))
                    && p.clips
                        .values()
                        .flat_map(|c| c.keys.values().map(|k| &k.pose))
                        .chain(p.poses.values())
                        .all(|q| q.rot.len() == n);
                let mut note = String::new();
                if !fits {
                    p = Project::default();
                    // keep the old work: the fresh project is saved over `side` below
                    let bak = side.with_extension("json.bak");
                    if side.exists() && std::fs::rename(&side, &bak).is_ok() {
                        note = format!(
                            "\nnote: the saved project doesn't match this model (bones changed) — started fresh; old one kept at {}",
                            bak.display()
                        );
                    } else {
                        note = "\nnote: the saved project doesn't match this model (bones changed) — started fresh".into();
                    }
                }
                if let Some(m) = p.map.take() {
                    r.map = m;
                    r.frame = frame::detect(&r.rest_world(), &r.map);
                }
                p.map = Some(r.map.clone());
                p.rig_path = Some(path);
                p.rig = Some(r);
                let mut s = Self::summary(&p) + &note;
                if let Err(e) = p.save_sidecar() {
                    s += &format!("\nwarning: {e} (work won't be saved)");
                }
                self.state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .reset(p);
                let _ = self.changed.send(());
                Ok(s)
            }
            "info" => self.with(|p| {
                p.rig.as_ref().ok_or("no rig loaded — call rig first")?;
                Ok(Self::summary(p))
            }),
            "map" => self.with(|p| {
                let r = p.rig.as_mut().ok_or("no rig loaded — call rig first")?;
                // the rig isn't rolled back on error, so change a copy
                let mut map = r.map.clone();
                for pair in rest.split_whitespace() {
                    let (s, b) = pair
                        .split_once('=')
                        .ok_or_else(|| format!("bad '{pair}' (use std=bone)"))?;
                    let s = Std::parse(s)
                        .ok_or_else(|| cmd::unknown(s, &Std::ALL.map(|s| s.name())))?;
                    let names: Vec<&str> =
                        r.skeleton.bones.iter().map(|b| b.name.as_str()).collect();
                    let bi = names
                        .iter()
                        .position(|n| *n == b)
                        .ok_or_else(|| cmd::unknown(b, &names))?;
                    if let Some(other) = map.std_of(bi).filter(|o| *o != s) {
                        return Err(format!("{b} is already mapped to {}", other.name()));
                    }
                    map.set(s, bi);
                }
                r.frame = frame::detect(&r.rest_world(), &map);
                r.map = map;
                p.map = Some(r.map.clone());
                p.save_sidecar()?;
                Ok(Self::summary(p))
            }),
            o => Err(cmd::unknown(o, &["load", "builtin", "map", "info"])),
        }
    }

    fn clip_cmd(&self, c: &str) -> R {
        self.with(|p| {
            p.rig.as_ref().ok_or("no rig loaded — call rig first")?;
            let t: Vec<&str> = c.split_whitespace().collect();
            let get = |i: usize| t.get(i).copied().ok_or("missing clip name");
            match t.first().copied().unwrap_or("list") {
                "list" => {}
                "use" => {
                    let n = get(1)?;
                    if !p.clips.contains_key(n) {
                        return Err(format!("no clip '{n}'"));
                    }
                    p.current = Some(n.into())
                }
                "delete" => {
                    let n = get(1)?;
                    p.clips.remove(n).ok_or_else(|| format!("no clip '{n}'"))?;
                    if p.current.as_deref() == Some(n) {
                        p.current = None
                    }
                }
                "rename" => {
                    let (a, b) = (get(1)?, get(2)?);
                    if p.clips.contains_key(b) {
                        return Err(format!("clip '{b}' already exists"));
                    }
                    let mut c = p.clips.remove(a).ok_or_else(|| format!("no clip '{a}'"))?;
                    c.name = b.into();
                    p.clips.insert(b.into(), c);
                    if p.current.as_deref() == Some(a) {
                        p.current = Some(b.into())
                    }
                }
                o => return Err(cmd::unknown(o, &["list", "use", "delete", "rename"])),
            }
            p.save_sidecar()?;
            if p.clips.is_empty() {
                return Ok("no clips — start with pose: clip <name> len <n>".into());
            }
            Ok(p.clips
                .values()
                .map(|c| {
                    format!(
                        "{}{} {}f@{} keys:{}",
                        if p.current.as_deref() == Some(&c.name) {
                            "*"
                        } else {
                            ""
                        },
                        c.name,
                        c.len,
                        c.fps,
                        c.keys
                            .keys()
                            .map(|k| k.to_string())
                            .collect::<Vec<_>>()
                            .join(",")
                    )
                })
                .collect::<Vec<_>>()
                .join("\n"))
        })
    }

    fn pose_cmd(&self, lines: &str) -> R {
        let cmds = cmd::parse(lines)?;
        self.with(|p| {
            let r = apply::apply(p, cmds)?;
            p.save_sidecar()?;
            Ok(r)
        })
    }

    fn need(p: &Project) -> Result<(&rig::Rig, &crate::core::clip::Clip), String> {
        let r = p.rig.as_ref().ok_or("no rig loaded — call rig first")?;
        Ok((
            r,
            p.clip()
                .ok_or("no clip — start with pose: clip <name> len <n>")?,
        ))
    }

    fn check_cmd(&self, c: &str) -> R {
        self.with(|p| {
            let (r, clip) = Self::need(p)?;
            let (mut range, mut only) = (None, None);
            for t in c.split_whitespace() {
                if t.starts_with('f') && t[1..].starts_with(|ch: char| ch.is_ascii_digit()) {
                    let f = frames(t)?;
                    range = f.iter().min().zip(f.iter().max()).map(|(a, b)| (*a, *b));
                } else {
                    let names: Vec<&str> = t.split(',').collect();
                    if let Some(bad) = names.iter().find(|n| !checks::NAMES.contains(n)) {
                        return Err(cmd::unknown(bad, &checks::NAMES));
                    }
                    only = Some(names);
                }
            }
            Ok(checks::run(r, clip, range, only.as_deref()))
        })
    }

    fn inspect_cmd(&self, c: &str) -> R {
        self.with(|p| {
            let (r, clip) = Self::need(p)?;
            let mut t = c.split_whitespace();
            let fs = frames(t.next().ok_or("give frames, e.g. f9,f12")?)?;
            let what: Vec<String> = t
                .next()
                .map(|w| w.split(',').map(String::from).collect())
                .unwrap_or_default();
            inspect::inspect(r, clip, &fs, &what)
        })
    }

    fn sheet_cmd(&self, c: &str) -> Result<CallToolResult, String> {
        self.with(|p| {
            let (r, clip) = Self::need(p)?;
            let t: Vec<&str> = c.split_whitespace().collect();
            let (fs, rest) = match t.first() {
                Some(&"every") => {
                    let n: u32 = t
                        .get(1)
                        .and_then(|n| n.parse().ok())
                        .filter(|n| *n > 0)
                        .ok_or("every needs a number")?;
                    ((0..=clip.len).step_by(n as usize).collect(), &t[2..])
                }
                Some(f) => (frames(f)?, &t[1..]),
                None => return Err("give frames (f0,f3) or every N".into()),
            };
            let view = match rest.first().copied().unwrap_or("side") {
                "side" => sheet::View::Side,
                "front" => sheet::View::Front,
                "top" => sheet::View::Top,
                o => return Err(cmd::unknown(o, &["side", "front", "top"])),
            };
            let (png, cap) = sheet::contact_sheet(r, clip, &fs, view)?;
            Ok(CallToolResult::success(vec![
                ContentBlock::image(
                    base64::engine::general_purpose::STANDARD.encode(png),
                    "image/png",
                ),
                ContentBlock::text(cap),
            ]))
        })
    }

    fn export_cmd(&self, c: &str) -> R {
        self.with(|p| {
            let r = p.rig.as_ref().ok_or("no rig loaded — call rig first")?;
            let c = c.trim();
            let end = c
                .to_ascii_lowercase()
                .find(".glb")
                .map(|i| i + 4)
                .ok_or("give an output path ending in .glb, e.g. punch.glb")?;
            let (path, t) = (PathBuf::from(&c[..end]), c[end..].split_whitespace());
            // relative paths go next to the model, not the client's working dir
            let out = if path.is_relative() {
                r.source.parent().unwrap_or(Path::new(".")).join(path)
            } else {
                path
            };
            let mut opts = export::ExportOpts {
                root_motion: false,
                force: false,
                clips_only: false,
            };
            let mut names: Option<Vec<String>> = None;
            for w in t {
                match w {
                    "root_motion" => opts.root_motion = true,
                    "force" => opts.force = true,
                    "clips_only" => opts.clips_only = true,
                    "all" => names = Some(p.clips.keys().cloned().collect()),
                    list => names = Some(list.split(',').map(String::from).collect()),
                }
            }
            let names = names
                .or_else(|| p.current.clone().map(|c| vec![c]))
                .ok_or("no clip to export")?;
            let clips = names
                .iter()
                .map(|n| p.clips.get(n).ok_or_else(|| format!("no clip '{n}'")))
                .collect::<Result<Vec<_>, _>>()?;
            export::export(r, &clips, &out, opts)
        })
    }
}

#[tool_router(server_handler, vis = "pub")]
impl Grinder {
    #[tool(
        description = "Load a rigged humanoid GLB. cmd: \"load <path>\" | \"builtin\" (free mannequin) | \"map <std>=<bone> ...\" | \"info\""
    )]
    pub fn rig(&self, Parameters(a): Parameters<Arg>) -> CallToolResult {
        reply(self.rig_cmd(&a.cmd))
    }

    #[tool(
        description = "Manage clips. cmd: \"list\" | \"use <name>\" | \"delete <name>\" | \"rename <a> <b>\""
    )]
    pub fn clip(&self, Parameters(a): Parameters<Arg>) -> CallToolResult {
        reply(self.clip_cmd(&a.cmd))
    }

    #[tool(description = cmd::CHEATSHEET)]
    pub fn pose(&self, Parameters(a): Parameters<Lines>) -> CallToolResult {
        reply(self.pose_cmd(&a.lines))
    }

    #[tool(
        description = "Check current clip, prints failures only. cmd: \"[fA-B] [slide,ground,balance,limits,clip,pop,arc,timing,ends]\" or \"\""
    )]
    pub fn check(&self, Parameters(a): Parameters<Arg>) -> CallToolResult {
        reply(self.check_cmd(&a.cmd))
    }

    #[tool(description = "Joint positions in cm fwd,up,right. cmd: \"f9,f12 rhand,lfoot,com\"")]
    pub fn inspect(&self, Parameters(a): Parameters<Arg>) -> CallToolResult {
        reply(self.inspect_cmd(&a.cmd))
    }

    #[tool(
        description = "One PNG of stick figures (optional, needs image support). cmd: \"f0,f3,f6 side\" or \"every 3 front\"; views side|front|top"
    )]
    pub fn contact_sheet(&self, Parameters(a): Parameters<Arg>) -> CallToolResult {
        self.sheet_cmd(&a.cmd).unwrap_or_else(|e| reply(Err(e)))
    }

    #[tool(
        description = "Open the viewer: a browser page where the user watches clips, fixes poses and sends you notes. Returns a link to give the user."
    )]
    pub async fn viewer(&self) -> CallToolResult {
        if self
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .p
            .rig
            .is_none()
        {
            return reply(Err("no rig loaded — call rig first".into()));
        }
        let (state, changed) = self.session();
        let url = self
            .viewer_url
            .get_or_try_init(|| crate::viewer::start(state, changed))
            .await;
        reply(
            url.map(|u| format!("open {u}"))
                .map_err(|e| format!("can't start viewer: {e}")),
        )
    }

    #[tool(
        description = "Read the fixes and notes the user sent from the viewer (then clears them)."
    )]
    pub fn feedback(&self) -> CallToolResult {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let items = std::mem::take(&mut s.inbox);
        if items.is_empty() {
            return reply(Ok(
                "no feedback yet — the user sends fixes from the viewer".into()
            ));
        }
        drop(s);
        let _ = self.changed.send(());
        reply(Ok(items.join("\n")))
    }

    #[tool(
        description = "Write GLB (model + clips, in place). cmd: \"<path>.glb [all|clip,names] [root_motion] [clips_only] [force]\""
    )]
    pub fn export(&self, Parameters(a): Parameters<Arg>) -> CallToolResult {
        reply(self.export_cmd(&a.cmd))
    }
}
