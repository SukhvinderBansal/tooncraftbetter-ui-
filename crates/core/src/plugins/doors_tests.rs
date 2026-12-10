//! The doors plugins reach beyond rows and the project: drawn and web panels, folders they ask for,
//! the network as a permission, stepping in on the app's commands, background jobs, GPU compute
//! and the events added with them, each through a module written out as a plugin would be built.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::tests::{Do, last_message, manifest, open, package_of, scripted, scripted_with_job, wait_for};
use super::*;
use crate::Session;

/// What the platform was asked: folders for plugins, and the addresses fetched.
#[derive(Default)]
struct Fake {
    asks: Mutex<Vec<(String, u64)>>,
    fetched: Mutex<Vec<String>>,
}

impl PluginPlatform for Fake {
    fn wake(&self) {}

    fn fetch(&self, request: PluginRequest) -> PluginResponse {
        self.fetched.lock().unwrap().push(request.url.clone());
        if request.url.ends_with("/moved") {
            let to = PluginHeader { name: "Location".into(), value: "https://elsewhere.example.net/x".into() };
            return PluginResponse { status: 302, headers: vec![to], body: Vec::new(), error: None };
        }
        PluginResponse { status: 200, headers: Vec::new(), body: b"hi".to_vec(), error: None }
    }

    fn pick_file(&self, _: String, _: u64, _: Vec<String>) -> bool {
        false
    }

    fn pick_folder(&self, _: String) -> bool {
        false
    }

    fn pick_plugin_folder(&self, plugin: String, request: u64) -> bool {
        self.asks.lock().unwrap().push((plugin, request));
        true
    }
}

/// `code` with `manifest` and `extra` files imported and turned on, the fake platform given, and a
/// session it works on.
fn running_as(
    name: &str,
    manifest: &Value,
    code: &[u8],
    extra: &[(&str, &[u8])],
) -> (Arc<Plugins>, Arc<Session>, Arc<Fake>, std::path::PathBuf) {
    let (plugins, dir) = open(name);
    let fake = Arc::new(Fake::default());
    plugins.use_platform(Arc::clone(&fake) as Arc<dyn PluginPlatform>);
    assert_eq!(plugins.install(package_of(manifest, code, extra)), None);
    let session = Session::with_canvas(64, 48, 24);
    session.use_plugins(Arc::clone(&plugins));
    let id = manifest["id"].as_str().unwrap().to_owned();
    assert_eq!(plugins.set_on(id.clone(), true), None);
    assert!(wait_for(Duration::from_secs(10), || plugins.host(&id).is_some_and(|h| h.idle())));
    (plugins, session, fake, dir)
}

fn done(plugins: &Plugins, dir: &std::path::Path) {
    plugins.stop_all();
    let _ = std::fs::remove_dir_all(dir);
}

fn told(plugins: &Plugins, id: &str, kind: &str) -> bool {
    wait_for(Duration::from_secs(5), || last_message(plugins, id).is_some_and(|m| m["type"] == kind))
}

#[test]
fn a_drawn_panel_shows_the_picture_its_plugin_draws_and_tells_it_its_touches_and_size() {
    let start = [Do::Call("ui.draw_panel", json!({ "id": "curve", "title": "Curve", "size": [200, 100] }))];
    let each = [Do::Call(
        "ui.draw",
        json!({ "panel": "curve", "ops": [
            { "op": "rect", "rect": [0, 0, 200, 100], "fill": "#202020" },
            { "op": "line", "from": [0, 50], "to": [200, 50], "stroke": "#ff3b30", "width": 2 },
            { "op": "sparkle", "at": [1, 1] }
        ] }),
    )];
    let (plugins, _session, _, dir) =
        running_as("drawn", &manifest("jane.drawn", "1.0.0"), &scripted(&start, &each), &[]);
    assert!(wait_for(Duration::from_secs(5), || plugins.drawn_panel().is_some_and(|p| !p.ops.is_empty())));
    let panel = plugins.drawn_panel().unwrap();
    assert_eq!((panel.title.as_str(), panel.width, panel.height), ("Curve", 200.0, 100.0));
    // the op it doesn't know passed over
    assert_eq!(panel.ops.len(), 2);
    assert!(matches!(panel.ops[0], DrawnOp::Rect { fill: Some(0x2020_20ff), .. }));
    assert!(plugins.panel().is_none(), "no panel of rows shows in its place");
    // a touch, in its points
    assert!(plugins.drawn_panel_pointer(DrawnPointer::Down, 10.0, 20.0, Some(0.5)));
    assert!(told(&plugins, "jane.drawn", "pointer"));
    let touch = last_message(&plugins, "jane.drawn").unwrap();
    assert_eq!(
        (touch["pointer"].as_str(), touch["x"].as_f64(), touch["y"].as_f64()),
        (Some("down"), Some(10.0), Some(20.0))
    );
    // laid out smaller: asked to draw for it
    plugins.drawn_panel_size(150.0, 80.0);
    assert!(wait_for(Duration::from_secs(5), || last_message(&plugins, "jane.drawn")
        .is_some_and(|m| m["type"] == "draw" && m["width"] == 150.0)));
    assert_eq!(plugins.drawn_panel().unwrap().width, 150.0);
    // closed by the person: its plugin told
    plugins.close_panel();
    assert!(plugins.drawn_panel().is_none());
    assert!(told(&plugins, "jane.drawn", "panel_closed"));
    done(&plugins, &dir);
}

#[test]
fn a_web_panel_serves_only_its_plugins_assets_and_carries_messages_both_ways() {
    let start = [
        Do::Call("ui.web_panel", json!({ "id": "notes", "title": "Notes", "html": "panel.html", "size": [300, 200] })),
        Do::Call("ui.web_post", json!({ "panel": "notes", "data": { "hello": 1 } })),
    ];
    let page: &[u8] = b"<!doctype html><p>Notes</p>";
    let (plugins, _session, _, dir) = running_as(
        "web",
        &manifest("jane.web", "1.0.0"),
        &scripted(&start, &[]),
        &[("assets/panel.html", page), ("assets/app.js", b"1")],
    );
    assert!(wait_for(Duration::from_secs(5), || plugins.web_panel().is_some()));
    let panel = plugins.web_panel().unwrap();
    assert_eq!(panel.page_url, "https://jane.web.plugin.invalid/panel.html");
    assert!(panel.policy.contains("default-src"), "{}", panel.policy);
    // its page, from its assets, with its policy; what it hasn't, missing; anything else, blocked
    match plugins.web_panel_request(panel.page_url.clone()) {
        WebAnswer::Asset { bytes, mime, .. } => {
            assert_eq!((bytes.as_slice(), mime.starts_with("text/html")), (page, true))
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(plugins.web_panel_request("https://jane.web.plugin.invalid/none.css".into()), WebAnswer::Missing);
    assert_eq!(plugins.web_panel_request("https://example.com/track.js".into()), WebAnswer::Blocked);
    assert!(plugins.web_panel_navigates("https://jane.web.plugin.invalid/other.html".into()));
    assert!(!plugins.web_panel_navigates("https://example.com/".into()));
    // what it posted before the page loaded waits for it
    plugins.web_panel_loading();
    let scripts = plugins.web_panel_loaded();
    assert_eq!(scripts.len(), 1);
    assert!(scripts[0].contains("hello"), "{}", scripts[0]);
    // the page's post reaches the plugin
    assert!(plugins.web_panel_message(json!({ "saved": true }).to_string()));
    assert!(told(&plugins, "jane.web", "web"));
    assert_eq!(last_message(&plugins, "jane.web").unwrap()["data"], json!({ "saved": true }));
    done(&plugins, &dir);
}

#[test]
fn a_folder_a_plugin_asks_for_is_granted_shown_on_its_card_and_taken_back() {
    let start = [Do::Call("files.pick_folder", json!({}))];
    let (plugins, _session, fake, dir) =
        running_as("pick-folder", &manifest("jane.sync", "1.0.0"), &scripted(&start, &[]), &[]);
    let asked = fake.asks.lock().unwrap().clone();
    assert_eq!(asked.len(), 1);
    let (plugin, request) = asked[0].clone();
    assert_eq!(plugin, "jane.sync");
    let folder = dir.join("outside");
    std::fs::create_dir_all(&folder).unwrap();
    plugins.plugin_folder_picked(plugin, request, Some(folder.to_string_lossy().into_owned()), "Sync".into());
    assert!(told(&plugins, "jane.sync", "folder_picked"));
    let picked = last_message(&plugins, "jane.sync").unwrap();
    assert_eq!((picked["request"].as_u64(), picked["folder"].as_str()), (Some(request), Some("f1")));
    // on its card, a folder row; it reaches it by its handle
    let card = plugins.plugins().into_iter().find(|p| p.id == "jane.sync").unwrap();
    let row = card.settings.iter().find(|s| s.key() == "jane.sync/folders/f1").cloned();
    assert!(matches!(row, Some(PluginSetting::Folder { chosen: Some(ref name), .. }) if name == "Sync"), "{row:?}");
    let host = plugins.host("jane.sync").unwrap();
    let mut state = host::HostState::bare(Arc::clone(&host));
    let data = api::base64(b"kept");
    assert!(api::call(&mut state, "files.write", json!({ "folder": "f1", "path": "a.txt", "data": data })).is_ok());
    assert_eq!(std::fs::read(folder.join("a.txt")).unwrap(), b"kept");
    // cancelled: told so, nothing granted
    plugins.plugin_folder_picked("jane.sync".into(), 99, None, String::new());
    assert!(wait_for(Duration::from_secs(5), || last_message(&plugins, "jane.sync")
        .is_some_and(|m| m["request"] == 99 && m["folder"].is_null())));
    // taken back on its card: it reaches it no more
    assert!(plugins.forget_folder("jane.sync/folders/f1".into()));
    assert!(api::call(&mut state, "files.list", json!({ "folder": "f1" })).is_err());
    let card = plugins.plugins().into_iter().find(|p| p.id == "jane.sync").unwrap();
    assert!(!card.settings.iter().any(|s| s.key().contains("/folders/")));
    done(&plugins, &dir);
}

#[test]
fn the_network_is_reached_only_once_the_person_lets_a_plugin_and_only_where_its_manifest_says() {
    let mut m = manifest("jane.net", "1.0.0");
    m["network"] = json!(["api.example.com"]);
    let start = [Do::Call("http.request", json!({ "url": "https://api.example.com/today" }))];
    let (plugins, _session, fake, dir) = running_as("network", &m, &scripted(&start, &[]), &[]);
    // its first request wasn't made: its card shows the Network switch, off
    assert!(fake.fetched.lock().unwrap().is_empty());
    let card = plugins.plugins().into_iter().find(|p| p.id == "jane.net").unwrap();
    let switch = card.settings.iter().find(|s| s.key() == "jane.net/network").cloned();
    assert!(
        matches!(switch, Some(PluginSetting::Switch { on: false, ref label, .. }) if label == "Network: api.example.com"),
        "{switch:?}"
    );
    // let: told, and its request made now answered
    assert!(plugins.set_switch("jane.net/network".into(), true));
    assert!(told(&plugins, "jane.net", "network"));
    assert_eq!(last_message(&plugins, "jane.net").unwrap()["allowed"], true);
    let host = plugins.host("jane.net").unwrap();
    let mut state = host::HostState::bare(Arc::clone(&host));
    assert!(api::call(&mut state, "http.request", json!({ "url": "https://api.example.com/today" })).is_ok());
    assert!(told(&plugins, "jane.net", "http"));
    let answer = last_message(&plugins, "jane.net").unwrap();
    assert_eq!((answer["status"].as_u64(), answer["url"].as_str()), (Some(200), Some("https://api.example.com/today")));
    assert_eq!(fake.fetched.lock().unwrap().as_slice(), ["https://api.example.com/today"]);
    // a domain its manifest doesn't name, never; a redirect to one is not followed
    let outside = api::call(&mut state, "http.request", json!({ "url": "https://elsewhere.example.net/" }));
    assert_eq!(outside.unwrap_err().code, "not_allowed");
    assert!(api::call(&mut state, "http.request", json!({ "url": "https://api.example.com/moved" })).is_ok());
    assert!(wait_for(Duration::from_secs(5), || fake.fetched.lock().unwrap().len() == 2));
    std::thread::sleep(Duration::from_millis(100));
    assert!(!fake.fetched.lock().unwrap().iter().any(|u| u.contains("elsewhere")));
    // turned off again: refused
    assert!(plugins.set_switch("jane.net/network".into(), false));
    let refused = api::call(&mut state, "http.request", json!({ "url": "https://api.example.com/today" }));
    assert_eq!(refused.unwrap_err().code, "not_allowed");
    done(&plugins, &dir);
}

#[test]
fn a_plugin_steps_in_on_the_apps_commands_however_a_person_runs_them() {
    let start = [
        Do::Call("commands.replace", json!({ "name": "edit.undo" })),
        Do::Call("commands.wrap", json!({ "name": "edit.redo" })),
    ];
    let (plugins, session, _, dir) =
        running_as("dispatch", &manifest("jane.steps", "1.0.0"), &scripted(&start, &[]), &[]);
    *lock(&plugins.instead_budget_for_tests) = Some(Duration::from_millis(300));
    session.add_drawing();
    let rows = session.timeline().rows.len();
    let drawings = |s: &Session| s.shared.state.lock().editor.layers_count();
    let had = drawings(&session);
    // replaced: the app's own isn't done, the plugin is told instead, and taking it (its message
    // done without passing) the command is its
    assert!(!session.undo());
    assert!(told(&plugins, "jane.steps", "instead"));
    assert_eq!(last_message(&plugins, "jane.steps").unwrap()["command"], "edit.undo");
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!((session.timeline().rows.len(), drawings(&session)), (rows, had));
    // wrapped: told before and after, the app's own done
    session.redo();
    assert!(told(&plugins, "jane.steps", "after"));
    // a plugin that stops gives the app its commands back
    let host = plugins.host("jane.steps").unwrap();
    let mut state = host::HostState::bare(Arc::clone(&host));
    let wrapped = api::call(&mut state, "commands.wrapped", json!({})).unwrap();
    assert_eq!(wrapped.as_array().map(Vec::len), Some(2), "{wrapped}");
    assert!(plugins.set_on("jane.steps".into(), false).is_none());
    assert!(session.undo());
    assert_eq!(drawings(&session), had - 1);
    done(&plugins, &dir);
}

#[test]
fn a_replaced_command_goes_ahead_when_its_plugin_lets_it_or_takes_too_long() {
    let start = [Do::Call("commands.replace", json!({ "name": "edit.undo" }))];
    // it lets the first call go ahead (the dispatcher numbers calls from 1)
    let each = [Do::Call("commands.pass", json!({ "call": 1 }))];
    let (plugins, session, _, dir) =
        running_as("dispatch-pass", &manifest("jane.pass", "1.0.0"), &scripted(&start, &each), &[]);
    *lock(&plugins.instead_budget_for_tests) = Some(Duration::from_millis(300));
    session.add_drawing();
    let drawings = |s: &Session| s.shared.state.lock().editor.layers_count();
    let had = drawings(&session);
    assert!(!session.undo());
    assert!(wait_for(Duration::from_secs(5), || drawings(&session) == had - 1), "let go ahead");
    done(&plugins, &dir);
}

#[test]
fn a_background_job_runs_on_its_own_worker_and_answers_its_plugin() {
    let start = [Do::Call("jobs.start", json!({ "name": "count", "input": { "n": 3 } }))];
    let job = [Do::Call("jobs.progress", json!({ "done": 0.5 })), Do::Call("jobs.answer", json!({ "result": 42 }))];
    let code = scripted_with_job(&start, &[], Some(&job));
    let (plugins, _session, _, dir) = running_as("jobs", &manifest("jane.jobs", "1.0.0"), &code, &[]);
    assert!(
        wait_for(Duration::from_secs(10), || last_message(&plugins, "jane.jobs").is_some_and(|m| m["type"] == "job"))
    );
    let answer = last_message(&plugins, "jane.jobs").unwrap();
    assert_eq!((answer["name"].as_str(), answer["result"].as_i64()), (Some("count"), Some(42)), "{answer}");
    // done: off its card
    let card = plugins.plugins().into_iter().find(|p| p.id == "jane.jobs").unwrap();
    assert!(!card.settings.iter().any(|s| s.key().contains("/jobs/")));
    // a plugin's job with no export for it says so
    let plain = scripted(&start, &[]);
    let (other, _s, _, other_dir) = running_as("jobs-none", &manifest("jane.nojob", "1.0.0"), &plain, &[]);
    assert!(
        wait_for(Duration::from_secs(10), || last_message(&other, "jane.nojob").is_some_and(|m| m["type"] == "job"))
    );
    assert_eq!(last_message(&other, "jane.nojob").unwrap()["error"], "unsupported");
    done(&other, &other_dir);
    done(&plugins, &dir);
}

#[test]
fn gpu_compute_is_read_and_refused_where_the_app_runs_none() {
    let (plugins, _session, _, dir) = running_as("gpu", &manifest("jane.gpu", "1.0.0"), &scripted(&[], &[]), &[]);
    let host = plugins.host("jane.gpu").unwrap();
    let mut state = host::HostState::bare(Arc::clone(&host));
    let args = json!({ "code": "fn work(i: u32) { store(0u, i, i); }", "items": 4,
        "buffers": [{ "name": "out", "size": 16 }], "outputs": [{ "buffer": "out" }] });
    let answer = api::call(&mut state, "gpu.compute", args);
    assert_eq!(answer.unwrap_err().code, "unsupported");
    // a request that doesn't hold up is refused first
    let bad = api::call(&mut state, "gpu.compute", json!({ "code": "", "items": "four" }));
    assert_eq!(bad.unwrap_err().code, "bad_arguments");
    done(&plugins, &dir);
}

/// Plugin `host` listening for `name` alone.
fn only(state: &mut host::HostState, name: &str) {
    let all = ["stroke.start", "layer.select", "layer.delete", "selection.change", "brush.change", "view.change"];
    api::call(state, "events.unsubscribe", json!({ "events": all })).unwrap();
    api::call(state, "events.subscribe", json!({ "events": [name] })).unwrap();
}

#[test]
fn a_plugin_is_told_the_events_added_with_the_doors() {
    let (plugins, session, _, dir) =
        running_as("more-events", &manifest("jane.watch", "1.0.0"), &scripted(&[], &[]), &[]);
    let host = plugins.host("jane.watch").unwrap();
    let mut state = host::HostState::bare(Arc::clone(&host));
    let event = |name: &str| {
        wait_for(Duration::from_secs(5), || last_message(&plugins, "jane.watch").is_some_and(|m| m["event"] == name))
    };
    // a layer added and chosen: told which
    only(&mut state, "layer.select");
    session.add_drawing();
    session.add_drawing_layer();
    let id = session.shared.state.lock().editor.painted_layer_id().unwrap();
    assert!(wait_for(Duration::from_secs(5), || last_message(&plugins, "jane.watch")
        .is_some_and(|m| m["event"] == "layer.select" && m["id"] == id)));
    // a layer gone (by undo): told its id
    only(&mut state, "layer.delete");
    assert!(session.undo());
    assert!(event("layer.delete"));
    assert_eq!(last_message(&plugins, "jane.watch").unwrap()["id"], id);
    // the selection
    only(&mut state, "selection.change");
    {
        let mut st = session.shared.state.lock();
        assert!(st.editor.plugin_select([4.0, 4.0, 10.0, 10.0], false));
        plugins.notice_changes(&st);
    }
    assert!(event("selection.change"));
    assert_eq!(last_message(&plugins, "jane.watch").unwrap()["empty"], false);
    // the view
    only(&mut state, "view.change");
    session.flip_canvas(true);
    assert!(event("view.change"));
    assert!(last_message(&plugins, "jane.watch").unwrap()["zoom"].as_f64().is_some_and(|z| z > 0.0));
    // the brush
    only(&mut state, "brush.change");
    {
        let mut st = session.shared.state.lock();
        st.editor.pick_tool(crate::editor::Tool::Brush);
        plugins.notice_changes(&st);
        let next = if st.editor.brush_place().is_some_and(|(_, b)| b == 0) { 1 } else { 0 };
        st.editor.pick_brush(next);
        plugins.notice_changes(&st);
    }
    assert!(event("brush.change"));
    assert_eq!(last_message(&plugins, "jane.watch").unwrap()["tool"], "brush");
    // a stroke starting
    only(&mut state, "stroke.start");
    {
        let mut st = session.shared.state.lock();
        assert!(st.editor.stroke_begin(tooncraft_engine::geom::Vec2::new(10.0, 10.0), 0.5));
        plugins.notice_changes(&st);
        st.editor.stroke_end();
    }
    assert!(event("stroke.start"));
    done(&plugins, &dir);
}

#[test]
fn the_app_s_own_methods_called_by_a_plugin_are_one_undo_step_and_those_left_out_are_unknown() {
    let each = [
        Do::Call("app.canvas.add_layer", json!({})),
        Do::Call("app.canvas.set_layer_opacity", json!({ "opacity": 0.25 })),
        Do::Call("app.canvas.undo", json!({})),
        Do::Call("app.canvas.layer_opacity", json!({})),
    ];
    // listening for what its own calls change: told, it would add a row for each telling
    let start = [
        Do::Call("commands.register", json!({ "name": "go", "label": "Go" })),
        Do::Call("events.subscribe", json!({ "events": ["layer.add", "layer.select"] })),
    ];
    let (plugins, session, _, dir) =
        running_as("app-api", &manifest("jane.api", "1.0.0"), &scripted(&start, &each), &[]);
    let steps = session.shared.state.lock().editor.undo_steps();
    let rows = session.timeline().rows.len();
    let opacity = session.layer_opacity();
    assert!(wait_for(Duration::from_secs(5), || plugins.commands().iter().any(|c| c.name == "jane.api:go")));
    assert!(plugins.run_command("jane.api:go".into(), String::new()));
    assert!(wait_for(Duration::from_secs(10), || session.timeline().rows.len() == rows + 1));
    assert!(told(&plugins, "jane.api", "command"));
    assert!(wait_for(Duration::from_secs(5), || plugins.host("jane.api").is_some_and(|h| h.idle())));
    // its own changes told it nothing
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(session.timeline().rows.len(), rows + 1);
    assert_eq!(last_message(&plugins, "jane.api").unwrap()["type"], "command");
    // both in, the plugin's undo not run: one step, which one undo takes back whole
    assert_eq!(session.layer_opacity(), 0.25);
    assert_eq!(session.shared.state.lock().editor.undo_steps(), steps + 1);
    // (no longer listening: the undo's tellings would set it going again)
    let mut state = super::host::HostState::bare(plugins.host("jane.api").unwrap());
    super::api::call(&mut state, "events.unsubscribe", json!({ "events": ["layer.add", "layer.select"] })).unwrap();
    assert!(session.undo());
    assert_eq!(session.timeline().rows.len(), rows);
    assert_eq!(session.layer_opacity(), opacity);
    // the list, and what is left out and why
    let listed = super::api::call(&mut state, "app.api", Value::Null).unwrap();
    let names: Vec<&str> = listed["methods"].as_array().unwrap().iter().filter_map(|m| m["name"].as_str()).collect();
    assert!(names.contains(&"app.canvas.set_layer_opacity") && !names.contains(&"app.canvas.undo"));
    let undo = super::api::call(&mut state, "app.canvas.undo", Value::Null).unwrap_err();
    assert_eq!(undo.code, "unknown_method");
    let bad = super::api::call(&mut state, "app.canvas.set_layer_opacity", json!({ "opacity": "half" })).unwrap_err();
    assert_eq!(bad.code, "bad_arguments");
    let running = super::api::call(&mut state, "app.plugins.running_count", Value::Null).unwrap();
    assert_eq!(running, json!(plugins.running_count()));
    let install = super::api::call(&mut state, "app.plugins.install", json!({ "bytes": [] })).unwrap_err();
    assert_eq!(install.code, "unknown_method");
    state.end_step();
    done(&plugins, &dir);
}
