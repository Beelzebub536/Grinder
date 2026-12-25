mod common;
use common::*;
use futures_util::{SinkExt, StreamExt};
use grinder::mcp::{Arg, Grinder, Lines};
use rmcp::handler::server::wrapper::Parameters;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};

fn text(r: rmcp::model::CallToolResult) -> String {
    serde_json::to_value(&r).unwrap()["content"][0]["text"]
        .as_str()
        .unwrap_or("")
        .to_string()
}

async fn setup() -> (Grinder, u16, String) {
    let g = Grinder::new();
    let model = write_tmp(build(Opts::default()));
    g.rig(Parameters(Arg {
        cmd: format!("load {}", model.display()),
    }));
    g.pose(Parameters(Lines {
        lines: "clip a len 10 from idle".into(),
    }));
    let url = text(g.viewer().await);
    let url = url.strip_prefix("open ").expect(&url).to_string();
    let port: u16 = url
        .split(':')
        .nth(2)
        .unwrap()
        .split('/')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let token = url.split("t=").nth(1).unwrap().to_string();
    (g, port, token)
}

async fn status(port: u16, path: &str, host: &str) -> u16 {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap();
    s.write_all(
        format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").as_bytes(),
    )
    .await
    .unwrap();
    let mut buf = vec![];
    s.read_to_end(&mut buf).await.unwrap();
    String::from_utf8_lossy(&buf)[9..12].parse().unwrap()
}

type Ws =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn connect(port: u16, token: &str, origin: &str) -> Result<Ws, String> {
    let mut req = format!("ws://127.0.0.1:{port}/ws?t={token}")
        .into_client_request()
        .unwrap();
    req.headers_mut().insert("Origin", origin.parse().unwrap());
    tokio_tungstenite::connect_async(req)
        .await
        .map(|(w, _)| w)
        .map_err(|e| e.to_string())
}

async fn next(ws: &mut Ws) -> Value {
    loop {
        let m = tokio::time::timeout(std::time::Duration::from_secs(5), ws.next())
            .await
            .expect("timeout")
            .unwrap()
            .unwrap();
        if let Message::Text(t) = m {
            return serde_json::from_str(&t).unwrap();
        }
    }
}

#[tokio::test]
async fn rejects_missing_token_and_bad_host() {
    let (_g, port, token) = setup().await;
    let host = format!("127.0.0.1:{port}");
    assert_eq!(status(port, "/", &host).await, 403);
    assert_eq!(
        status(port, &format!("/?t={token}"), "evil.example:80").await,
        403
    );
    assert_eq!(status(port, &format!("/?t={token}"), &host).await, 200);
    assert_eq!(status(port, "/model?t=wrong", &host).await, 403);
    assert_eq!(status(port, &format!("/model?t={token}"), &host).await, 200);
    assert_eq!(
        status(port, "/vendor/three.module.min.js", &host).await,
        200
    );
    assert_eq!(status(port, "/../Cargo.toml", &host).await, 404);
}

#[tokio::test]
async fn ws_rejects_foreign_origin() {
    let (_g, port, token) = setup().await;
    assert!(connect(port, &token, "http://evil.example").await.is_err());
    assert!(
        connect(port, "wrong", &format!("http://127.0.0.1:{port}"))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn ws_sends_state_then_updates_after_ai_pose() {
    let (g, port, token) = setup().await;
    let mut ws = connect(port, &token, &format!("http://127.0.0.1:{port}"))
        .await
        .unwrap();
    let s = next(&mut ws).await;
    assert_eq!(
        (s["t"].as_str(), s["len"].as_u64()),
        (Some("state"), Some(10))
    );
    assert_eq!(s["rot"].as_array().unwrap().len(), 11);
    g.pose(Parameters(Lines {
        lines: "f5: rhand at fwd 0.3 up 1.2".into(),
    }));
    let s = next(&mut ws).await;
    assert_eq!(s["keys"], json!([0, 5, 10]));
}

#[tokio::test]
async fn drop_commits_and_feedback_tool_reads_inbox() {
    let (g, port, token) = setup().await;
    let mut ws = connect(port, &token, &format!("http://127.0.0.1:{port}"))
        .await
        .unwrap();
    let s = next(&mut ws).await;
    let o = &s["frame"]["origin"];
    let p = [
        o[0].as_f64().unwrap() - 0.3,
        o[1].as_f64().unwrap() + 1.3,
        o[2].as_f64().unwrap() + 0.4,
    ];
    let send = |v: Value| Message::Text(v.to_string().into());
    ws.send(send(
        json!({"t": "drag", "clip": "a", "f": 5, "eff": "rhand", "p": p, "bal": true}),
    ))
    .await
    .unwrap();
    assert_eq!(next(&mut ws).await["t"], "preview");
    ws.send(send(
        json!({"t": "drop", "clip": "a", "f": 5, "eff": "rhand", "p": p, "bal": true}),
    ))
    .await
    .unwrap();
    let s = next(&mut ws).await;
    assert_eq!(
        (s["edited"].clone(), s["undo"].clone()),
        (json!([5]), json!(true))
    );
    ws.send(send(json!({"t": "add", "clip": "a", "f": 5})))
        .await
        .unwrap();
    let a = next(&mut ws).await;
    let line = a["text"].as_str().unwrap().to_string();
    assert!(line.starts_with("f5: rhand at "), "{line}");
    ws.send(send(
        json!({"t": "send", "clip": "a", "frames": [5], "note": "faster punch"}),
    ))
    .await
    .unwrap();
    assert_eq!(next(&mut ws).await["t"], "sent");
    let fb = text(g.feedback());
    assert!(
        fb.starts_with("clip a:\nf5: rhand at ") && fb.ends_with("note: faster punch"),
        "{fb}"
    );
    assert!(text(g.feedback()).starts_with("no feedback yet"));
    ws.send(send(
        json!({"t": "drag", "clip": "a", "f": 99, "eff": "rhand", "p": p}),
    ))
    .await
    .unwrap();
    // state refreshes from the inbox changes may arrive first
    let mut got = vec![];
    for _ in 0..5 {
        got.push(next(&mut ws).await["t"].as_str().unwrap().to_string());
        if got.last().unwrap() == "error" {
            break;
        }
    }
    assert_eq!(got.last().unwrap(), "error", "{got:?}");
}

fn msg(v: Value) -> Message {
    Message::Text(v.to_string().into())
}

async fn until(ws: &mut Ws, t: &str) -> Value {
    for _ in 0..8 {
        let m = next(ws).await;
        if m["t"] == t {
            return m;
        }
    }
    panic!("no {t} message")
}

#[tokio::test]
async fn viewer_clip_choice_does_not_move_ai_clip() {
    let (g, port, token) = setup().await;
    g.pose(Parameters(Lines {
        lines: "clip b len 10 from idle".into(),
    }));
    let mut ws = connect(port, &token, &format!("http://127.0.0.1:{port}"))
        .await
        .unwrap();
    until(&mut ws, "state").await;
    ws.send(msg(json!({"t": "clip", "name": "a"})))
        .await
        .unwrap();
    let s = until(&mut ws, "state").await;
    assert_eq!(s["clip"], "a");
    g.pose(Parameters(Lines {
        lines: "f3: rhand at fwd 0.3 up 1.2".into(),
    }));
    let s = until(&mut ws, "state").await;
    assert_eq!(s["clip"], "a", "viewer keeps showing its own clip");
    let (st, _) = g.session();
    let st = st.lock().unwrap();
    assert!(st.p.clips["b"].keys.contains_key(&3) && !st.p.clips["a"].keys.contains_key(&3));
}

#[tokio::test]
async fn bad_numbers_and_frames_rejected() {
    let (_g, port, token) = setup().await;
    let mut ws = connect(port, &token, &format!("http://127.0.0.1:{port}"))
        .await
        .unwrap();
    until(&mut ws, "state").await;
    for m in [
        json!({"t": "drag", "clip": "a", "f": 4294967301u64, "eff": "rhand", "p": [0, 1, 0]}),
        json!({"t": "drag", "clip": "a", "f": 5, "eff": "rhand", "p": [1e30, 1, 0]}),
        json!({"t": "rotate", "clip": "a", "f": 5, "std": "chest", "q": [1e30, 1e30, 1e30, 1e30]}),
        json!({"t": "add", "clip": "a", "f": 99}),
    ] {
        ws.send(msg(m.clone())).await.unwrap();
        assert_eq!(until(&mut ws, "error").await["t"], "error", "{m}");
    }
}

#[tokio::test]
async fn localhost_variants_and_security_headers() {
    let (_g, port, token) = setup().await;
    assert_eq!(
        status(port, &format!("/?t={token}"), &format!("localhost:{port}")).await,
        200
    );
    assert!(
        connect(port, &token, &format!("http://localhost:{port}"))
            .await
            .is_ok()
    );
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap();
    s.write_all(
        format!("GET /?t={token} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n")
            .as_bytes(),
    )
    .await
    .unwrap();
    let mut buf = vec![];
    s.read_to_end(&mut buf).await.unwrap();
    let head = String::from_utf8_lossy(&buf).to_lowercase();
    assert!(
        head.contains("content-security-policy: default-src 'self'")
            && head.contains("referrer-policy: no-referrer"),
        "{head}"
    );
}

#[tokio::test]
async fn undo_redo_retime_and_basket_over_ws() {
    let (g, port, token) = setup().await;
    let mut ws = connect(port, &token, &format!("http://127.0.0.1:{port}"))
        .await
        .unwrap();
    let s = until(&mut ws, "state").await;
    let o = &s["frame"]["origin"];
    let p = [
        o[0].as_f64().unwrap() - 0.3,
        o[1].as_f64().unwrap() + 1.3,
        o[2].as_f64().unwrap() + 0.4,
    ];
    ws.send(msg(
        json!({"t": "drop", "clip": "a", "f": 5, "eff": "rhand", "p": p}),
    ))
    .await
    .unwrap();
    assert_eq!(until(&mut ws, "state").await["keys"], json!([0, 5, 10]));
    ws.send(msg(json!({"t": "retime", "clip": "a", "from": 5, "to": 6})))
        .await
        .unwrap();
    assert_eq!(until(&mut ws, "state").await["keys"], json!([0, 6, 10]));
    ws.send(msg(json!({"t": "undo"}))).await.unwrap();
    assert_eq!(until(&mut ws, "state").await["keys"], json!([0, 5, 10]));
    ws.send(msg(json!({"t": "redo"}))).await.unwrap();
    assert_eq!(until(&mut ws, "state").await["keys"], json!([0, 6, 10]));
    // basket sends frames; the server writes the diff at send time
    ws.send(msg(
        json!({"t": "send", "clip": "a", "frames": [6, 6], "note": ""}),
    ))
    .await
    .unwrap();
    until(&mut ws, "sent").await;
    let fb = text(g.feedback());
    assert_eq!(fb.matches("f6: rhand at").count(), 1, "{fb}");
}

#[tokio::test]
async fn pin_and_rotate_over_ws() {
    let (_g, port, token) = setup().await;
    let mut ws = connect(port, &token, &format!("http://127.0.0.1:{port}"))
        .await
        .unwrap();
    until(&mut ws, "state").await;
    ws.send(msg(json!({"t": "pin", "clip": "a", "eff": "lfoot"})))
        .await
        .unwrap();
    assert_eq!(until(&mut ws, "state").await["pins"], json!(["lfoot"]));
    ws.send(msg(
        json!({"t": "rotate", "clip": "a", "f": 3, "std": "chest", "q": [0.0, 0.2, 0.0, 0.98]}),
    ))
    .await
    .unwrap();
    assert_eq!(until(&mut ws, "state").await["edited"], json!([3]));
}
