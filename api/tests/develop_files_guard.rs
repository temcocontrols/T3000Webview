//! The developer file browser only answers requests from the T3000 host machine.
//!
//! It lists and reads the whole runtime tree (databases, logs, the AI
//! assistant's saved settings and MCP server tokens), so it is a developer tool
//! for the operator at the PC — not a network file share.

use std::net::SocketAddr;

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use tower::ServiceExt;

use t3_webview_api::t3_develop::create_develop_routes;

fn request(uri: &str, peer: Option<&str>, host: &str) -> Request<Body> {
    let mut req = Request::builder()
        .method("GET")
        .uri(uri)
        .header("host", host)
        .body(Body::empty())
        .expect("request");
    if let Some(peer) = peer {
        req.extensions_mut()
            .insert(ConnectInfo(peer.parse::<SocketAddr>().expect("peer")));
    }
    req
}

#[tokio::test]
async fn file_browser_is_host_only() {
    let dir = std::env::temp_dir().join(format!("t3-develop-files-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("Database")).expect("runtime dir");
    std::fs::write(dir.join("Database").join("secret.txt"), "controller-password").expect("write");
    std::fs::write(dir.join("note.txt"), "readable-on-host").expect("write");
    std::env::set_var("TEMCO_T3000_PATH", &dir);

    let app = create_develop_routes::<()>();

    // A caller from another machine on the LAN is refused, and neither the
    // listing nor the content of a file is disclosed.
    for uri in [
        "/files/list",
        "/files/list?path=Database",
        "/files/read?path=Database/secret.txt",
        "/files/read?path=note.txt",
    ] {
        let response = app
            .clone()
            .oneshot(request(uri, Some("192.168.1.20:50000"), "192.168.1.5:9103"))
            .await
            .expect("router must respond");
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{uri}");
        let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
            .await
            .expect("body");
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains("controller-password"), "{uri}");
        assert!(!text.contains("readable-on-host"), "{uri}");
    }

    // A request whose peer address is unknown cannot be proven local.
    let response = app
        .clone()
        .oneshot(request("/files/list", None, "localhost:9103"))
        .await
        .expect("router must respond");
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    // The operator on the host keeps a working file browser.
    let response = app
        .clone()
        .oneshot(request("/files/list", Some("127.0.0.1:50000"), "localhost:9103"))
        .await
        .expect("router must respond");
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("body");
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("note.txt"), "host listing must list files");

    let response = app
        .clone()
        .oneshot(request(
            "/files/read?path=note.txt",
            Some("127.0.0.1:50000"),
            "localhost:9103",
        ))
        .await
        .expect("router must respond");
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("body");
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        text.contains("readable-on-host"),
        "host read must return the file content"
    );

    let _ = std::fs::remove_dir_all(&dir);
    std::env::remove_var("TEMCO_T3000_PATH");
}
