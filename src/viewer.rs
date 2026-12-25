//! Local browser viewer: an embedded three.js page talking JSON over one WebSocket.
//! Bound to 127.0.0.1 with a random token; Host and Origin are checked on every request.
use crate::core::clip::Clip;
use crate::core::edit;
use crate::core::ik::Effector;
use crate::core::project::Project;
use crate::core::session::Session;
use crate::core::skeleton::{Pose, Std};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Router, routing::get};
use glam::{Quat, Vec3};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast;

const FILES: &[(&str, &str, &[u8])] = &[
    (
        "app.js",
        "text/javascript",
        include_bytes!("../viewer/app.js"),
    ),
    (
        "vendor/three.module.min.js",
        "text/javascript",
        include_bytes!("../viewer/vendor/three.module.min.js"),
    ),
    (
        "vendor/three.core.min.js",
        "text/javascript",
        include_bytes!("../viewer/vendor/three.core.min.js"),
    ),
    (
        "vendor/addons/loaders/GLTFLoader.js",
        "text/javascript",
        include_bytes!("../viewer/vendor/addons/loaders/GLTFLoader.js"),
    ),
    (
        "vendor/addons/utils/BufferGeometryUtils.js",
        "text/javascript",
        include_bytes!("../viewer/vendor/addons/utils/BufferGeometryUtils.js"),
    ),
    (
        "vendor/addons/controls/OrbitControls.js",
        "text/javascript",
        include_bytes!("../viewer/vendor/addons/controls/OrbitControls.js"),
    ),
    (
        "vendor/addons/controls/TransformControls.js",
        "text/javascript",
        include_bytes!("../viewer/vendor/addons/controls/TransformControls.js"),
    ),
    (
        "vendor/addons/libs/meshopt_decoder.module.js",
        "text/javascript",
        include_bytes!("../viewer/vendor/addons/libs/meshopt_decoder.module.js"),
    ),
];
const INDEX: &[u8] = include_bytes!("../viewer/index.html");

#[derive(Clone)]
struct App {
    state: Arc<Mutex<Session>>,
    changed: broadcast::Sender<()>,
    token: String,
    port: u16,
}

type Q = Query<HashMap<String, String>>;

pub async fn start(
    state: Arc<Mutex<Session>>,
    changed: broadcast::Sender<()>,
) -> std::io::Result<String> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(|e| std::io::Error::other(e.to_string()))?;
    let token: String = b.iter().map(|x| format!("{x:02x}")).collect();
    let app = App {
        state,
        changed,
        token: token.clone(),
        port,
    };
    let router = Router::new()
        .route("/", get(index))
        .route("/model", get(model))
        .route("/ws", get(ws))
        .route("/{*path}", get(file))
        .with_state(app);
    tokio::spawn(async move { axum::serve(listener, router).await.ok() });
    Ok(format!("http://127.0.0.1:{port}/?t={token}"))
}

impl App {
    /// DNS-rebinding guard: only our own address may be the Host.
    fn host_ok(&self, h: &HeaderMap) -> bool {
        let host = h
            .get(header::HOST)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        host == format!("127.0.0.1:{}", self.port) || host == format!("localhost:{}", self.port)
    }
    fn token_ok(&self, q: &Q) -> bool {
        // constant time, so the token can't be guessed byte by byte from timing
        q.get("t").is_some_and(|t| {
            t.len() == self.token.len()
                && t.bytes()
                    .zip(self.token.bytes())
                    .fold(0u8, |a, (x, y)| a | (x ^ y))
                    == 0
        })
    }
    /// Other web pages may not open our WebSocket.
    fn origin_ok(&self, h: &HeaderMap) -> bool {
        let o = h
            .get(header::ORIGIN)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        o == format!("http://127.0.0.1:{}", self.port)
            || o == format!("http://localhost:{}", self.port)
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, Session> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn forbidden() -> Response {
    (StatusCode::FORBIDDEN, "forbidden").into_response()
}

async fn index(State(app): State<App>, h: HeaderMap, q: Q) -> Response {
    if !app.host_ok(&h) || !app.token_ok(&q) {
        return forbidden();
    }
    (
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            // nothing outside this server: a hostile model can't make the page fetch other sites
            (header::CONTENT_SECURITY_POLICY, "default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' blob: data:; connect-src 'self'"),
            (header::REFERRER_POLICY, "no-referrer"),
        ],
        INDEX,
    )
        .into_response()
}

async fn file(State(app): State<App>, h: HeaderMap, Path(path): Path<String>) -> Response {
    if !app.host_ok(&h) {
        return forbidden();
    }
    match FILES.iter().find(|f| f.0 == path) {
        Some((_, mime, body)) => ([(header::CONTENT_TYPE, *mime)], *body).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn model(State(app): State<App>, h: HeaderMap, q: Q) -> Response {
    if !app.host_ok(&h) || !app.token_ok(&q) {
        return forbidden();
    }
    let path = app.lock().p.rig.as_ref().map(|r| r.source.clone());
    match path.map(std::fs::read) {
        Some(Ok(b)) => ([(header::CONTENT_TYPE, "model/gltf-binary")], b).into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn ws(State(app): State<App>, h: HeaderMap, q: Q, up: WebSocketUpgrade) -> Response {
    if !app.host_ok(&h) || !app.token_ok(&q) || !app.origin_ok(&h) {
        return forbidden();
    }
    up.on_upgrade(move |s| socket(s, app))
}

async fn socket(mut s: WebSocket, app: App) {
    let mut rx = app.changed.subscribe();
    // which clip this page shows; separate from the AI's current clip
    let mut view: Option<String> = None;
    if s.send(Message::Text(state_json(&app, &view).into()))
        .await
        .is_err()
    {
        return;
    }
    loop {
        tokio::select! {
            m = s.recv() => match m {
                Some(Ok(Message::Text(t))) => {
                    // a bug in one message must not kill the server or lose the rig
                    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| handle(&app, &t, &mut view)))
                        .unwrap_or_else(|_| Err("internal error (please report it)".into()));
                    let out = match r {
                        Ok(Reply::State) => state_json(&app, &view),
                        Ok(Reply::None) => continue,
                        Ok(Reply::Json(v)) => v.to_string(),
                        Err(e) => json!({"t": "error", "msg": e}).to_string(),
                    };
                    if s.send(Message::Text(out.into())).await.is_err() {
                        break;
                    }
                }
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                _ => {}
            },
            r = rx.recv() => match r {
                Err(broadcast::error::RecvError::Closed) => break,
                _ => if s.send(Message::Text(state_json(&app, &view).into())).await.is_err() { break },
            },
        }
    }
}

enum Reply {
    State,
    None,
    Json(Value),
}

fn state_json(app: &App, view: &Option<String>) -> String {
    let s = app.lock();
    let p = &s.p;
    let name = view
        .as_ref()
        .filter(|n| p.clips.contains_key(*n))
        .or(p.current.as_ref());
    let mut v = json!({"t": "state", "clips": p.clips.keys().collect::<Vec<_>>(), "clip": name,
        "undo": s.can_undo(), "redo": s.can_redo(), "inbox": s.inbox.len()});
    if let Some(r) = &p.rig {
        let f = &r.frame;
        v["frame"] = json!({"fwd": f.fwd.to_array(), "up": f.up.to_array(), "right": f.right.to_array(), "origin": f.origin.to_array()});
        v["height"] = json!(r.height);
        v["stds"] = json!(Std::ALL.iter().map(|s| s.name()).collect::<Vec<_>>());
        // the page reloads the mesh when this changes
        v["model"] = json!(r.source.to_string_lossy());
    }
    if let (Some(r), Some(c)) = (&p.rig, name.and_then(|n| p.clips.get(n))) {
        v["len"] = json!(c.len);
        v["fps"] = json!(c.fps);
        v["keys"] = json!(c.keys.keys().collect::<Vec<_>>());
        v["edited"] = json!(
            c.keys
                .iter()
                .filter(|(_, k)| k.edited)
                .map(|(f, _)| f)
                .collect::<Vec<_>>()
        );
        v["events"] = json!(c.events);
        v["pins"] = json!(c.pins.iter().map(|p| p.eff.name()).collect::<Vec<_>>());
        v["weapon"] = json!(c.weapon.is_some());
        if let (Value::Object(m), Value::Object(d)) = (&mut v, edit::frame_data(r, c)) {
            m.extend(d);
        }
    }
    v.to_string()
}

fn pose_json(r: &crate::core::rig::Rig, clip: &Clip, f: u32, pose: &Pose) -> Value {
    let w = r.world(pose);
    let m: Vec<Option<usize>> = Std::ALL.iter().map(|s| r.map.get(*s)).collect();
    json!({"t": "preview", "f": f, "hips": pose.hips_t.to_array(),
        "rot": m.iter().map(|b| b.map(|b| pose.rot[b].to_array())).collect::<Vec<_>>(),
        "joints": m.iter().map(|b| b.map(|b| Vec3::from(w[b].translation).to_array())).collect::<Vec<_>>(),
        "tip": clip.weapon.as_ref().map(|wp| crate::core::ik::weapon_tip(r, pose, wp).to_array())})
}

fn num(v: &Value, k: &str) -> Result<u32, String> {
    v[k].as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .ok_or(format!("bad {k}"))
}
fn floats(v: &Value) -> Vec<f32> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_f64().map(|x| x as f32))
        .collect()
}
fn vec3(v: &Value) -> Result<Vec3, String> {
    match floats(v)[..] {
        [x, y, z] if x.is_finite() && y.is_finite() && z.is_finite() => Ok(Vec3::new(x, y, z)),
        _ => Err("bad point".into()),
    }
}
fn eff(v: &Value) -> Result<Effector, String> {
    v["eff"]
        .as_str()
        .and_then(Effector::parse)
        .ok_or("bad effector".into())
}
/// Apply one page message. Edits are one undo step each, saved, and broadcast.
fn handle(app: &App, text: &str, view: &mut Option<String>) -> Result<Reply, String> {
    let m: Value = serde_json::from_str(text).map_err(|_| "bad message")?;
    let kind = m["t"].as_str().unwrap_or("");
    let mut guard = app.lock();
    let s = &mut *guard;
    match kind {
        "clip" => {
            let n = m["name"].as_str().ok_or("missing name")?;
            if !s.p.clips.contains_key(n) {
                return Err(format!("no clip '{n}'"));
            }
            *view = Some(n.into());
            return Ok(Reply::State);
        }
        "undo" | "redo" => {
            let ok = if kind == "undo" { s.undo() } else { s.redo() };
            if ok {
                save(&s.p);
                drop(guard);
                let _ = app.changed.send(());
            }
            return Ok(Reply::None);
        }
        _ => {}
    }
    let name = m["clip"].as_str().ok_or("missing clip")?.to_string();
    let r = s.p.rig.as_ref().ok_or("no rig")?;
    let c =
        s.p.clips
            .get(&name)
            .ok_or_else(|| format!("no clip '{name}'"))?;
    match kind {
        "drag" => {
            let f = num(&m, "f")?;
            let pose = edit::drag(
                r,
                c,
                f,
                eff(&m)?,
                vec3(&m["p"])?,
                m["bal"].as_bool().unwrap_or(true),
            )?;
            return Ok(Reply::Json(pose_json(r, c, f, &pose)));
        }
        "add" => {
            let f = num(&m, "f")?;
            c.check_frame(f)?;
            return Ok(Reply::Json(
                json!({"t": "added", "f": f, "text": edit::diff(r, s.ai.get(&name), c, f)}),
            ));
        }
        "send" => {
            let mut frames: Vec<u32> = m["frames"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|x| x.as_u64())
                .filter_map(|x| u32::try_from(x).ok())
                .filter(|f| *f <= c.len)
                .collect();
            frames.sort_unstable();
            frames.dedup();
            let note = m["note"].as_str().unwrap_or("").trim().to_string();
            if frames.is_empty() && note.is_empty() {
                return Err("nothing to send".into());
            }
            // written now, so later edits to a frame are included
            let mut items = vec![format!("clip {name}:")];
            items.extend(frames.iter().map(|f| edit::diff(r, s.ai.get(&name), c, *f)));
            if !note.is_empty() {
                items.push(format!("note: {note}"));
            }
            s.inbox.extend(items);
            drop(guard);
            let _ = app.changed.send(());
            return Ok(Reply::Json(json!({"t": "sent"})));
        }
        _ => {}
    }
    let before = s.p.clone();
    // split borrows: the rig stays in place even if an edit fails
    let Project { rig, clips, .. } = &mut s.p;
    let (rig, c) = (
        rig.as_ref().ok_or("no rig")?,
        clips.get_mut(&name).ok_or("no clip")?,
    );
    match kind {
        "drop" => {
            let f = num(&m, "f")?;
            let pose = edit::drag(
                rig,
                c,
                f,
                eff(&m)?,
                vec3(&m["p"])?,
                m["bal"].as_bool().unwrap_or(true),
            )?;
            edit::set_key(c, f, pose);
        }
        "rotate" => {
            let f = num(&m, "f")?;
            let std = m["std"].as_str().and_then(Std::parse).ok_or("bad bone")?;
            let [x, y, z, w] = floats(&m["q"])[..] else {
                return Err("bad rotation".into());
            };
            let pose = edit::rotate(rig, c, f, std, Quat::from_xyzw(x, y, z, w))?;
            edit::set_key(c, f, pose);
        }
        "pin" => edit::toggle_pin(c, eff(&m)?),
        "retime" => edit::retime(c, num(&m, "from")?, num(&m, "to")?)?,
        o => return Err(format!("unknown message '{o}'")),
    }
    save(&s.p);
    s.commit(before);
    drop(guard);
    let _ = app.changed.send(());
    Ok(Reply::None)
}

fn save(p: &Project) {
    // shortcut: a failed save is silent here; the AI's next tool call reports save errors
    let _ = p.save_sidecar();
}
