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
        json!({"t": "drag", "f": 5, "eff": "rhand", "p": p, "bal": true}),
    ))
    .await
    .unwrap();
    assert_eq!(next(&mut ws).await["t"], "preview");
    ws.send(send(
        json!({"t": "drop", "f": 5, "eff": "rhand", "p": p, "bal": true}),
    ))
    .await
    .unwrap();
    let s = next(&mut ws).await;
    assert_eq!(
        (s["edited"].clone(), s["undo"].clone()),
        (json!([5]), json!(true))
    );
    ws.send(send(json!({"t": "add", "f": 5}))).await.unwrap();
    let a = next(&mut ws).await;
    let line = a["text"].as_str().unwrap().to_string();
    assert!(line.starts_with("f5: rhand at "), "{line}");
    ws.send(send(
        json!({"t": "send", "items": [line], "note": "faster punch"}),
    ))
    .await
    .unwrap();
    assert_eq!(next(&mut ws).await["t"], "sent");
    let fb = text(g.feedback());
    assert!(
        fb.contains("f5: rhand at ") && fb.ends_with("note: faster punch"),
        "{fb}"
    );
    assert!(text(g.feedback()).starts_with("no feedback yet"));
    ws.send(send(json!({"t": "drag", "f": 99, "eff": "rhand", "p": p})))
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
