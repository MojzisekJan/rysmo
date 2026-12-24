//! MCP for the open window: a local TCP port that takes the same JSON-RPC messages as
//! `rysmo-mcp` on stdio, one per line, and applies them to the document in the window.
//!
//! Start the app with `--mcp-port PORT` (or `RYSMO_MCP_PORT=PORT`). It makes a random
//! token, prints it and shows it under Window > MCP server; every request must carry it
//! in `params._meta["rysmo/token"]`. An MCP client that only speaks stdio connects
//! through `rysmo-mcp --connect 127.0.0.1:PORT --token TOKEN`, which adds it. The
//! socket threads check the token and pass lines; the requests run on the editor's main
//! thread, between frames, so agent edits are ordinary undoable document changes.

use rysmo_mcp::{Request, Session};
use std::sync::{Mutex, mpsc};

use crate::state::App3d;

pub struct LiveMcp {
    requests: Mutex<mpsc::Receiver<Request>>,
    /// The protocol revision a legacy client agreed in `initialize`.
    legacy: Option<String>,
}

/// Where the server listens and the token requests must carry, for the Window menu.
#[derive(Clone)]

pub struct McpInfo {
    pub port: u16,
    pub token: String,
}

/// Starts listening on `127.0.0.1:port` with a fresh token. `wake` runs after each
/// request arrives, so an idle window does not have to poll for them.
pub fn listen(port: u16, wake: impl Fn() + Send + 'static) -> std::io::Result<(McpInfo, LiveMcp)> {
    let token = rysmo_mcp::new_token();
    let (port, arrived) = rysmo_mcp::listen(port, token.clone())?;
    let (sender, rx) = mpsc::channel();
    std::thread::Builder::new().name("rysmo-mcp-wake".into()).spawn(move || {
        for request in arrived {
            if sender.send(request).is_err() {
                break;
            }
            wake();
        }
    })?;
    let info = McpInfo { port, token };
    Ok((info, LiveMcp { requests: Mutex::new(rx), legacy: None }))
}

pub fn poll(app: &mut App3d, live: &mut LiveMcp) {
    // MCP file writes are synchronous. Keep them behind already queued desktop
    // saves so an older worker snapshot cannot overwrite a newer MCP save.
    if crate::native_files::saving(app) {
        return;
    }
    let pending: Vec<Request> = live.requests.lock().map(|rx| rx.try_iter().collect()).unwrap_or_default();
    for (line, reply) in pending {
        if app.editor.is_dirty()
            && let Some(id) = replaces_document(&line)
        {
            let _ = reply.send(replace_beside_unsaved(app, live, &line, id));
            continue;
        }
        let mut session =
            Session { editor: std::mem::take(&mut app.editor), path: app.path.clone(), legacy: live.legacy.clone() };
        let out = session.handle_line(&line);
        app.editor = session.editor;
        app.path = session.path;
        live.legacy = session.legacy;
        let _ = reply.send(out);
    }
}

/// The request id when `line` opens another document in place of the current one.
fn replaces_document(line: &str) -> Option<serde_json::Value> {
    let request: serde_json::Value = serde_json::from_str(line).ok()?;
    let tool = request["params"]["name"].as_str()?;
    (request["method"] == "tools/call" && matches!(tool, "new_document" | "open_document"))
        .then(|| request["id"].clone())
}

/// Nobody is asked about unsaved changes here, so the unsaved model stays open in its own tab.
fn replace_beside_unsaved(app: &mut App3d, live: &mut LiveMcp, line: &str, id: serde_json::Value) -> Option<String> {
    if app.documents.full() {
        let text = "The model has unsaved changes and 16 models are already open. Save it or close a model first.";
        let result = serde_json::json!({"content": [{"type": "text", "text": text}], "isError": true});
        return Some(serde_json::json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string());
    }
    let mut session = Session { editor: Default::default(), path: None, legacy: live.legacy.clone() };
    let out = session.handle_line(line);
    live.legacy = session.legacy;
    let answer: Option<serde_json::Value> = out.as_deref().and_then(|out| serde_json::from_str(out).ok());
    let opened = answer.is_none_or(|answer| answer["error"].is_null() && answer["result"]["isError"] != true);
    if opened && crate::documents::create(app) {
        app.camera = session.editor.doc().camera.unwrap_or(app.camera);
        app.editor = session.editor;
        app.path = session.path;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use rysmo_math::DVec3;
    use rysmo_model::{Command, Editor};
    use std::time::{Duration, Instant};

    #[test]
    fn opening_through_mcp_keeps_the_unsaved_model_in_its_own_tab() {
        let mut app = App3d::new(Editor::new());
        app.editor.apply(Command::DrawLines { lines: vec![[DVec3::ZERO, DVec3::X]], facing: None }).unwrap();
        app.path = Some("unsaved.rysmo".into());
        let (sender, requests) = mpsc::channel();
        let mut live = LiveMcp { requests: Mutex::new(requests), legacy: None };
        let mut call = |app: &mut App3d, name: &str, arguments: serde_json::Value| {
            let (reply, response) = mpsc::channel();
            let line = serde_json::json!({"jsonrpc":"2.0", "id":1, "method":"tools/call",
                "params":{"name":name, "arguments":arguments}});
            sender.send((line.to_string(), reply)).unwrap();
            poll(app, &mut live);
            let reply: serde_json::Value = serde_json::from_str(&response.try_recv().unwrap().unwrap()).unwrap();
            reply["result"]["isError"] == true
        };
        assert!(call(&mut app, "open_document", serde_json::json!({"path": "/missing/model.rysmo"})));
        assert!(app.documents.single());
        assert_eq!(app.editor.mesh().edge_count(), 1);
        assert!(!call(&mut app, "new_document", serde_json::json!({})));
        assert_eq!(app.editor.mesh().edge_count(), 0);
        let kept = app.documents.first_dirty().expect("the unsaved model is still open");
        crate::documents::switch(&mut app, kept);
        assert_eq!(app.path.as_deref(), Some(std::path::Path::new("unsaved.rysmo")));
        assert!(app.editor.undo());
    }

    #[test]
    fn mcp_save_waits_for_the_older_desktop_save_and_keeps_the_newer_model() {
        let directory = std::env::temp_dir().join(format!(
            "rysmo-mcp-save-order-{}-{}",
            std::process::id(),
            crate::documents::generation()
        ));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("model.rysmo");
        let mut state = App3d::new(Editor::new());
        crate::native_files::save(&mut state, path.clone());
        state.editor.apply(Command::DrawLines { lines: vec![[DVec3::ZERO, DVec3::X]], facing: None }).unwrap();
        let (sender, requests) = mpsc::channel();
        let (reply, response) = mpsc::channel();
        sender
            .send((
                serde_json::json!({"jsonrpc":"2.0", "id":1, "method":"tools/call",
            "params":{"name":"save_document", "arguments":{"path":path.to_string_lossy()}}})
                .to_string(),
                reply,
            ))
            .unwrap();
        let mut live = LiveMcp { requests: Mutex::new(requests), legacy: None };
        poll(&mut state, &mut live);
        assert!(matches!(response.try_recv(), Err(mpsc::TryRecvError::Empty)));
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            crate::native_files::poll_app(&mut state);
            poll(&mut state, &mut live);
            if let Ok(Some(reply)) = response.try_recv() {
                let reply: serde_json::Value = serde_json::from_str(&reply).unwrap();
                assert_ne!(reply["result"]["isError"], true);
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        let saved = rysmo_io::load(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved.root.mesh.edge_count(), 1);
        assert!(!state.editor.is_dirty());
        std::fs::remove_dir_all(directory).unwrap();
    }
}
