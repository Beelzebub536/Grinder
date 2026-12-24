//! Local browser viewer: an embedded three.js page talking JSON over one WebSocket.
//! Bound to 127.0.0.1 with a random token; Host and Origin are checked on every request.
use crate::core::edit;
use crate::core::ik::Effector;
use crate::core::project::{Project, sidecar_path};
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
        q.get("t").is_some_and(|t| t == &self.token)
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
    ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], INDEX).into_response()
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
    if s.send(Message::Text(state_json(&app).into()))
        .await
        .is_err()
    {
        return;
    }
    loop {
        tokio::select! {
            m = s.recv() => match m {
                Some(Ok(Message::Text(t))) => {
                    let reply = handle(&app, &t).unwrap_or_else(|e| json!({"t": "error", "msg": e}));
                    if !reply.is_null() && s.send(Message::Text(reply.to_string().into())).await.is_err() {
                        break;
                    }
                }
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                _ => {}
            },
            r = rx.recv() => match r {
                Err(broadcast::error::RecvError::Closed) => break,
                _ => if s.send(Message::Text(state_json(&app).into())).await.is_err() { break },
            },
        }
    }
}

fn state_json(app: &App) -> String {
    let s = app.lock();
    let p = &s.p;
    let mut v = json!({"t": "state", "clips": p.clips.keys().collect::<Vec<_>>(), "clip": p.current,
        "undo": s.can_undo(), "redo": s.can_redo(), "inbox": s.inbox.len()});
    if let Some(r) = &p.rig {
        let f = &r.frame;
        v["frame"] = json!({"fwd": f.fwd.to_array(), "up": f.up.to_array(), "right": f.right.to_array(), "origin": f.origin.to_array()});
        v["height"] = json!(r.height);
        v["stds"] = json!(Std::ALL.iter().map(|s| s.name()).collect::<Vec<_>>());
    }
    if let (Some(r), Some(c)) = (&p.rig, p.clip()) {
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

fn pose_json(
    r: &crate::core::rig::Rig,
    clip: &crate::core::clip::Clip,
    f: u32,
    pose: &Pose,
) -> Value {
    let w = r.world(pose);
    let m: Vec<Option<usize>> = Std::ALL.iter().map(|s| r.map.get(*s)).collect();
    json!({"t": "preview", "f": f, "hips": pose.hips_t.to_array(),
        "rot": m.iter().map(|b| b.map(|b| pose.rot[b].to_array())).collect::<Vec<_>>(),
        "joints": m.iter().map(|b| b.map(|b| Vec3::from(w[b].translation).to_array())).collect::<Vec<_>>(),
        "tip": clip.weapon.as_ref().map(|wp| crate::core::ik::weapon_tip(r, pose, wp).to_array())})
}

fn num(v: &Value, k: &str) -> Result<u32, String> {
    v[k].as_u64()
        .map(|n| n as u32)
        .ok_or(format!("missing {k}"))
}
fn vec3(v: &Value) -> Result<Vec3, String> {
    let a: Vec<f32> = v
        .as_array()
        .ok_or("bad point")?
        .iter()
        .filter_map(|x| x.as_f64().map(|x| x as f32))
        .collect();
    match a[..] {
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

/// Apply one page message. Changes are one undo step each, saved, and broadcast.
fn handle(app: &App, text: &str) -> Result<Value, String> {
    let m: Value = serde_json::from_str(text).map_err(|_| "bad message")?;
    let kind = m["t"].as_str().unwrap_or("");
    let mut s = app.lock();
    match kind {
        "drag" | "add" => {
            let (r, c) = (
                s.p.rig.as_ref().ok_or("no rig")?,
                s.p.clip().ok_or("no clip")?,
            );
            let f = num(&m, "f")?;
            if kind == "add" {
                let text = edit::diff(r, s.ai.get(&c.name), c, f);
                return Ok(json!({"t": "added", "f": f, "text": text}));
            }
            let pose = edit::drag(
                r,
                c,
                f,
                eff(&m)?,
                vec3(&m["p"])?,
                m["bal"].as_bool().unwrap_or(true),
            )?;
            Ok(pose_json(r, c, f, &pose))
        }
        "send" => {
            let items: Vec<String> = m["items"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|x| x.as_str().map(String::from))
                .collect();
            let note = m["note"].as_str().unwrap_or("").trim().to_string();
            if items.is_empty() && note.is_empty() {
                return Err("nothing to send".into());
            }
            s.inbox.extend(items);
            if !note.is_empty() {
                s.inbox.push(format!("note: {note}"));
            }
            drop(s);
            let _ = app.changed.send(());
            Ok(json!({"t": "sent"}))
        }
        "undo" | "redo" => {
            let ok = if kind == "undo" { s.undo() } else { s.redo() };
            if ok {
                save(&s.p);
                drop(s);
                let _ = app.changed.send(());
            }
            Ok(Value::Null)
        }
        _ => {
            let before = s.p.clone();
            let p = &mut s.p;
            let rig = p.rig.take().ok_or("no rig")?;
            let r = change(&rig, p, kind, &m);
            p.rig = Some(rig);
            r?;
            save(&s.p);
            s.commit(before);
            drop(s);
            let _ = app.changed.send(());
            Ok(Value::Null)
        }
    }
}

fn change(
    rig: &crate::core::rig::Rig,
    p: &mut Project,
    kind: &str,
    m: &Value,
) -> Result<(), String> {
    if kind == "clip" {
        let n = m["name"].as_str().ok_or("missing name")?;
        if !p.clips.contains_key(n) {
            return Err(format!("no clip '{n}'"));
        }
        p.current = Some(n.into());
        return Ok(());
    }
    let name = p.current.clone().ok_or("no clip")?;
    let c = p.clips.get_mut(&name).ok_or("no clip")?;
    match kind {
        "drop" => {
            let f = num(m, "f")?;
            let pose = edit::drag(
                rig,
                c,
                f,
                eff(m)?,
                vec3(&m["p"])?,
                m["bal"].as_bool().unwrap_or(true),
            )?;
            edit::set_key(c, f, pose);
        }
        "rotate" => {
            let f = num(m, "f")?;
            let std = m["std"].as_str().and_then(Std::parse).ok_or("bad bone")?;
            let q: Vec<f32> = m["q"]
                .as_array()
                .ok_or("bad rotation")?
                .iter()
                .filter_map(|x| x.as_f64().map(|x| x as f32))
                .collect();
            let [x, y, z, w] = q[..] else {
                return Err("bad rotation".into());
            };
            let pose = edit::rotate(rig, c, f, std, Quat::from_xyzw(x, y, z, w))?;
            edit::set_key(c, f, pose);
        }
        "pin" => edit::toggle_pin(c, eff(m)?),
        "retime" => edit::retime(c, num(m, "from")?, num(m, "to")?)?,
        o => return Err(format!("unknown message '{o}'")),
    }
    Ok(())
}

fn save(p: &Project) {
    // shortcut: a failed save is silent here; the AI's next tool call reports save errors
    if let Some(r) = &p.rig {
        let _ = p.save(&sidecar_path(&r.source));
    }
}
