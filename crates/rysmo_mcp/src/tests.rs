use serde_json::{Value, json};

use crate::Session;

fn call(s: &mut Session, id: u64, name: &str, args: Value) -> Value {
    let msg = json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": name, "arguments": args}});
    serde_json::from_str(&s.handle_line(&msg.to_string()).expect("a reply")).unwrap()
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["result"]["isError"], json!(false), "tool failed: {v}");
    &v["result"]["structuredContent"]
}

#[test]
fn legacy_handshake_and_tool_list() {
    let mut s = Session::new();
    let r: Value = serde_json::from_str(
        &s.handle_line(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}"#)
            .unwrap(),
    )
    .unwrap();
    assert_eq!(r["result"]["protocolVersion"], "2025-06-18");
    assert!(s.handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
    let list: Value =
        serde_json::from_str(&s.handle_line(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#).unwrap()).unwrap();
    let names: Vec<&str> =
        list["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    for want in [
        "draw_rectangle",
        "push_pull",
        "describe_model",
        "make_component",
        "place_component",
        "paint",
        "undo",
        "export",
    ] {
        assert!(names.contains(&want), "missing {want}");
    }
    // An unknown version asked for in initialize gets the newest legacy one.
    let mut s = Session::new();
    let r: Value = serde_json::from_str(
        &s.handle_line(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2099-01-01"}}"#)
            .unwrap(),
    )
    .unwrap();
    assert_eq!(r["result"]["protocolVersion"], "2025-11-25");
}

#[test]
fn modern_requests_and_version_errors() {
    let mut s = Session::new();
    let d: Value = serde_json::from_str(
        &s.handle_line(r#"{"jsonrpc":"2.0","id":"d","method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}}}"#)
            .unwrap(),
    )
    .unwrap();
    assert!(d["result"]["supportedVersions"].as_array().unwrap().contains(&json!("2026-07-28")));
    let list: Value = serde_json::from_str(
        &s.handle_line(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}}}"#)
            .unwrap(),
    )
    .unwrap();
    assert_eq!(list["result"]["resultType"], "complete");
    let bad: Value = serde_json::from_str(
        &s.handle_line(r#"{"jsonrpc":"2.0","id":3,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"1900-01-01"}}}"#)
            .unwrap(),
    )
    .unwrap();
    assert_eq!(bad["error"]["code"], -32022);
    assert_eq!(bad["error"]["data"]["requested"], "1900-01-01");
}

#[test]
fn protocol_errors() {
    let mut s = Session::new();
    let r: Value = serde_json::from_str(&s.handle_line("{not json").unwrap()).unwrap();
    assert_eq!(r["error"]["code"], -32700);
    let r: Value =
        serde_json::from_str(&s.handle_line(r#"{"jsonrpc":"2.0","id":1,"method":"nope"}"#).unwrap()).unwrap();
    assert_eq!(r["error"]["code"], -32601);
    let r = call(&mut s, 2, "no_such_tool", json!({}));
    assert_eq!(r["error"]["code"], -32602);
    // A tool that fails reports it in the result, so the model can correct itself.
    let r = call(&mut s, 3, "push_pull", json!({"face": 999, "distance": 1.0}));
    assert_eq!(r["result"]["isError"], json!(true));
    assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("999"));
}

#[test]
fn build_a_box_with_a_component_and_undo() {
    let mut s = Session::new();
    let r = call(&mut s, 1, "draw_rectangle", json!({"corner": [0, 0, 0], "width": 2.0, "depth": 1.0}));
    let face = ok(&r)["faces"][0].as_u64().unwrap();
    let r = call(&mut s, 2, "push_pull", json!({"face": face, "distance": -1.0}));
    ok(&r);
    let d = call(&mut s, 3, "describe_model", json!({}));
    let data = ok(&d);
    assert_eq!(data["counts"]["faces"], 6);
    assert_eq!(data["bounds"]["max"], json!([2.0, 1.0, 1.0]));
    let all: Vec<u64> = data["faces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["id"].as_u64().unwrap())
        .chain(data["edges"].as_array().unwrap().iter().map(|e| e["id"].as_u64().unwrap()))
        .collect();
    let r = call(&mut s, 4, "make_component", json!({"elements": all, "name": "Crate"}));
    let def = ok(&r)["definition"].as_u64().unwrap();
    let r = call(&mut s, 5, "place_component", json!({"definition": def, "origin": [5, 0, 0], "rotation": 45}));
    ok(&r);
    let r = call(&mut s, 6, "add_material", json!({"name": "Pine", "color": [0.8, 0.7, 0.5]}));
    ok(&r);
    let inst = ok(&call(&mut s, 7, "describe_model", json!({})))["instances"][1]["id"].as_u64().unwrap();
    ok(&call(&mut s, 8, "paint", json!({"elements": [inst], "material": "Pine"})));
    assert_eq!(s.editor.doc().root.instances.len(), 2);
    ok(&call(&mut s, 9, "undo", json!({})));
    ok(&call(&mut s, 10, "undo", json!({})));
    ok(&call(&mut s, 11, "undo", json!({})));
    assert_eq!(s.editor.doc().root.instances.len(), 1);
    ok(&call(&mut s, 12, "redo", json!({})));
    assert_eq!(s.editor.doc().root.instances.len(), 2);
}

#[test]
fn draw_on_a_face_and_edit_inside_a_group() {
    let mut s = Session::new();
    let face =
        ok(&call(&mut s, 1, "draw_rectangle", json!({"corner": [0, 0, 0], "width": 1.0, "depth": 1.0})))["faces"][0]
            .as_u64()
            .unwrap();
    ok(&call(&mut s, 2, "push_pull", json!({"face": face, "distance": -1.0})));
    let top = ok(&call(&mut s, 3, "describe_model", json!({})))["faces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["normal"] == json!([0.0, 0.0, 1.0]))
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    let r = call(&mut s, 4, "draw_circle", json!({"centre": [0.5, 0.5, 1.0], "radius": 0.3, "face": top}));
    assert_eq!(ok(&r)["faces"].as_array().unwrap().len(), 1);
    let r = call(&mut s, 5, "draw_arc", json!({"start": [2, 0, 0], "end": [3, 0, 0], "bulge": 0.5, "segments": 8}));
    assert_eq!(ok(&r)["edges"].as_array().unwrap().len(), 8);
    let r = call(&mut s, 6, "draw_polygon", json!({"centre": [5, 0, 0], "radius": 0.5, "sides": 6}));
    assert_eq!(ok(&r)["faces"].as_array().unwrap().len(), 1);
    let poly = ok(&r)["faces"][0].as_u64().unwrap();
    let g = ok(&call(&mut s, 7, "make_group", json!({"elements": [poly]})))["instances"][0].as_u64().unwrap();
    ok(&call(&mut s, 8, "edit_component", json!({"instance": g})));
    let inside = call(&mut s, 9, "describe_model", json!({}));
    let hex = ok(&inside)["faces"][0]["id"].as_u64().unwrap();
    ok(&call(&mut s, 10, "push_pull", json!({"face": hex, "distance": -0.4})));
    ok(&call(&mut s, 11, "close_component", json!({})));
    assert!(s.editor.context().is_empty());
}

#[test]
fn duplicate_dimension_group_request_preserves_server_and_undo() {
    use rysmo_math::DVec3;
    use rysmo_model::Command;
    use rysmo_model::dimensions::*;
    let mut session = Session::new();
    let dimension = Dimension {
        measure: DimensionMeasure::Linear {
            from: DimensionAnchor { point: DVec3::ZERO, reference: None },
            to: DimensionAnchor { point: DVec3::X, reference: None },
            axis: None,
        },
        normal: DVec3::Z,
        offset: DVec3::Y,
        text: String::new(),
        alignment: Default::default(),
        font: Default::default(),
        text_position: Default::default(),
        endpoints: Default::default(),
    };
    let id = session.editor.apply(Command::AddDimension { dimension }).unwrap().dimensions[0];
    let request=json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"make_group","arguments":{"elements":[id.0,id.0]}}}).to_string();
    let before = session.editor.doc().clone();
    let reply: Value = serde_json::from_str(&session.handle_line(&request).unwrap()).unwrap();
    ok(&reply);
    ok(&call(&mut session, 2, "describe_model", json!({})));
    ok(&call(&mut session, 3, "undo", json!({})));
    assert_eq!(session.editor.doc(), &before);
}

#[test]
fn invalid_mcp_copy_counts_never_transform_the_original() {
    use rysmo_model::{Command, Element};
    let mut session = Session::new();
    let Element::Guide(id) =
        session.editor.apply(Command::AddGuidePoint { point: rysmo_math::DVec3::X }).unwrap().created[0]
    else {
        panic!()
    };
    let before = session.editor.doc().clone();
    let history = session.editor.history_position();
    for copies in
        [json!(4294967296u64), json!(4294967297u64), json!(u64::MAX), json!(-1), json!(1.5), json!("3"), json!(10001)]
    {
        for tool in ["rotate", "move"] {
            let response = call(
                &mut session,
                1,
                tool,
                json!({"elements": [id.0], "centre": [0,0,0], "offset": [1,0,0], "angle": 90, "copies": copies}),
            );
            assert_eq!(response["result"]["isError"], true, "{response}");
            assert_eq!(session.editor.doc(), &before);
            assert_eq!(session.editor.history_position(), history);
        }
    }
    ok(&call(&mut session, 2, "move", json!({"elements": [id.0], "offset": [1,0,0], "copies": 2})));
    assert_eq!(session.editor.doc().root.guides.len(), 3);
}

#[test]
fn an_empty_batch_is_an_invalid_request() {
    let reply: Value = serde_json::from_str(&Session::new().handle_line("[]").expect("a reply")).unwrap();
    assert_eq!(reply["error"]["code"], -32600);
}

#[test]
fn lines_without_a_readable_token_never_pass() {
    use crate::{Gate, check_token};
    for (line, code) in [("{not json", -32700), ("[]", -32600), (" [ ] ", -32600)] {
        let Gate::Reject(Some(reply)) = check_token(line, "secret") else { panic!("{line} was not refused") };
        assert_eq!(serde_json::from_str::<Value>(&reply).unwrap()["error"]["code"], code, "{line}");
    }
    assert_eq!(check_token("", "secret"), Gate::Reject(None));
}

#[test]
fn side_counts_are_checked_before_drawing() {
    let mut s = Session::new();
    let before = s.editor.doc().clone();
    // 4294967299 is 3 in the low 32 bits.
    for n in [json!(4294967299u64), json!(4097), json!(0), json!(-3), json!(5.5), json!("6")] {
        for (tool, key, args) in [
            ("draw_circle", "segments", json!({"centre": [0, 0, 0], "radius": 1})),
            ("draw_polygon", "sides", json!({"centre": [0, 0, 0], "radius": 1})),
            ("draw_arc", "segments", json!({"start": [0, 0, 0], "end": [1, 0, 0], "bulge": 0.2})),
        ] {
            let mut args = args;
            args[key] = n.clone();
            let r = call(&mut s, 1, tool, args);
            assert_eq!(r["result"]["isError"], true, "{tool} {n}: {r}");
            assert_eq!(s.editor.doc(), &before);
        }
    }
}

#[test]
fn huge_numbers_never_reach_the_model() {
    let mut s = Session::new();
    for (tool, args) in [
        ("draw_line", json!({"points": [[0, 0, 0], [1e200, 0, 0]]})),
        ("draw_line", json!({"points": [[1e308, 0, 0], [-1e308, 0, 0]]})),
        ("draw_rectangle", json!({"corner": [1e308, 0, 0], "u": [1e308, 0, 0], "v": [0, 1, 0]})),
        ("draw_circle", json!({"centre": [0, 0, 0], "radius": 1e300})),
        ("add_guide", json!({"point": [1e300, 0, 0]})),
    ] {
        let r = call(&mut s, 1, tool, args);
        assert_eq!(r["result"]["isError"], true, "{tool}: {r}");
        assert_eq!(s.editor.undo_depth(), 0, "{tool}");
    }
    let r = call(&mut s, 2, "draw_line", json!({"points": [[0, 0, 0], [1e6, 0, 0]]}));
    ok(&r);
    let text = ok(&call(&mut s, 3, "get_document_text", json!({})))["text"].as_str().unwrap().to_string();
    assert_eq!(&rysmo_io::load(&text).unwrap(), s.editor.doc());
}

#[test]
fn arguments_of_the_wrong_type_are_refused() {
    let mut s = Session::new();
    let face = ok(&call(&mut s, 1, "draw_rectangle", json!({"corner": [0, 0, 0], "width": 1, "depth": 1})))["faces"][0]
        .clone();
    ok(&call(&mut s, 2, "add_tag", json!({"name": "Walls"})));
    let before = s.editor.doc().clone();
    for (tool, args) in [
        ("draw_line", json!({"points": [[5, 0, 0], [6, 0, 0], [6, 1, 0]], "closed": "yes"})),
        ("draw_rectangle", json!({"corner": [5, 0, 0], "u": [1, 0, 0], "width": 2, "depth": 2})),
        ("push_pull", json!({"face": face, "distance": -1, "keep_base": 1})),
        ("paint", json!({"elements": [face], "material": null, "back": "true"})),
        ("set_tag", json!({"tag": "Walls", "visible": "no"})),
        ("set_tag", json!({"tag": "Walls", "name": 5})),
        ("make_component", json!({"elements": [face], "name": 5})),
        ("describe_model", json!({"detail": "brief"})),
        ("describe_model", json!({"limit": "10"})),
        ("describe_model", json!({"limit": -1})),
        ("new_document", json!({"units": 1, "discard_changes": true})),
    ] {
        let r = call(&mut s, 3, tool, args);
        assert_eq!(r["result"]["isError"], true, "{tool}: {r}");
        assert_eq!(s.editor.doc(), &before, "{tool}");
    }
}

fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("rysmo-mcp-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn unsaved_changes_are_only_dropped_when_asked() {
    let dir = folder("discard");
    let path = dir.join("model.rysmo").display().to_string();
    let mut s = Session::new();
    ok(&call(&mut s, 1, "draw_line", json!({"points": [[0, 0, 0], [1, 0, 0]]})));
    ok(&call(&mut s, 2, "save_document", json!({"path": path})));
    // Saved, so another model may replace it.
    ok(&call(&mut s, 3, "new_document", json!({})));
    ok(&call(&mut s, 4, "draw_line", json!({"points": [[0, 0, 0], [0, 1, 0]]})));
    let before = s.editor.doc().clone();
    for (tool, args) in [("new_document", json!({})), ("open_document", json!({"path": path}))] {
        let r = call(&mut s, 5, tool, args.clone());
        assert_eq!(r["result"]["isError"], true, "{tool}: {r}");
        assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("discard_changes"));
        assert_eq!(s.editor.doc(), &before);
    }
    ok(&call(&mut s, 6, "open_document", json!({"path": path, "discard_changes": true})));
    assert_eq!(s.editor.mesh().edge_count(), 1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn files_of_other_kinds_are_not_overwritten() {
    let dir = folder("overwrite");
    let mut s = Session::new();
    ok(&call(&mut s, 1, "draw_rectangle", json!({"corner": [0, 0, 0], "width": 1, "depth": 1})));
    for name in [".profile", "notes.txt"] {
        let path = dir.join(name);
        std::fs::write(&path, "mine").unwrap();
        let shown = path.display().to_string();
        for (tool, args) in [
            ("save_document", json!({"path": shown})),
            ("export", json!({"path": shown, "format": "stl"})),
            ("export", json!({"path": shown, "format": "glb"})),
        ] {
            let r = call(&mut s, 2, tool, args);
            assert_eq!(r["result"]["isError"], true, "{tool} {name}: {r}");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "mine");
        }
    }
    ok(&call(&mut s, 3, "export", json!({"path": dir.join("Box.GLB").display().to_string()})));
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[test]
fn only_regular_files_are_opened() {
    let mut s = Session::new();
    let r = call(&mut s, 1, "open_document", json!({"path": "/dev/null"}));
    assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("not a regular file"), "{r}");
}

#[test]
fn painting_faces_and_groups_together_is_one_undo_step() {
    let mut s = Session::new();
    let mut square = |id: u64, x: f64| {
        ok(&call(&mut s, id, "draw_rectangle", json!({"corner": [x, 0, 0], "width": 1, "depth": 1})))["faces"][0]
            .clone()
    };
    let (face, other) = (square(1, 0.0), square(2, 5.0));
    let group = ok(&call(&mut s, 3, "make_group", json!({"elements": [other]})))["instances"][0].clone();
    ok(&call(&mut s, 4, "add_material", json!({"name": "Pine", "color": [0.8, 0.7, 0.5]})));
    let (before, depth) = (s.editor.doc().clone(), s.editor.undo_depth());
    ok(&call(&mut s, 5, "paint", json!({"elements": [face, group], "material": "Pine"})));
    assert_eq!(s.editor.undo_depth(), depth + 1);
    assert!(s.editor.mesh().faces().all(|(_, f)| f.material.is_some()));
    assert!(s.editor.active().instances.values().all(|i| i.material.is_some()));
    ok(&call(&mut s, 6, "undo", json!({})));
    assert_eq!(s.editor.doc(), &before);
}

#[test]
fn describing_many_definitions_counts_their_uses_once() {
    use rysmo_math::{DMat4, DVec3};
    use rysmo_model::{Definition, DefinitionId, Document, Instance, InstanceId};
    let mut doc = Document::new();
    let n = 20_000;
    for id in 1..=n {
        doc.definitions.insert(DefinitionId(id), Definition::default().into());
        let instance = Instance {
            definition: DefinitionId(id),
            transform: DMat4::from_translation(DVec3::X * id as f64),
            name: String::new(),
            tag: None,
            material: None,
            hidden: false,
            glued_to: None,
            attributes: Default::default(),
        };
        doc.root_mut().instances.insert(InstanceId(100_000 + id), instance);
    }
    let mut s = Session::new();
    s.editor.replace_document(doc);
    let start = std::time::Instant::now();
    let r = call(&mut s, 1, "describe_model", json!({}));
    let took = start.elapsed();
    let definitions = ok(&r)["definitions"].as_array().unwrap();
    assert_eq!(definitions.len(), n as usize);
    assert!(definitions.iter().all(|d| d["instances"] == 1));
    // Walking every instance for every definition would take at least this long; a
    // sample of the walks keeps the test short and shares its load on the machine.
    let start = std::time::Instant::now();
    for id in 1..=n / 40 {
        assert_eq!(std::hint::black_box(s.editor.doc().instance_count(DefinitionId(id))), 1);
    }
    let walks = start.elapsed() * 40;
    assert!(took < walks / 2, "{took:?}, walks {walks:?}");
}
