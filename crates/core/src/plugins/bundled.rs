//! The plugins that come inside the app: each the packed file of its folder under `plugins/`, kept
//! in `crates/core/bundled-plugins/` (`python tools/pack_plugin.py --bundle` builds and writes
//! them), or a universal plugin (one file for every Craft app, built from the shared plugins'
//! sources) taken in as it is (`python tools/pack_plugin.py --take`, its SHA-256 in `<name>.made`). [`super::Plugins::new`] adds each to the plugin folder the first time the app comes with
//! it, off, and from then on it is like any imported plugin: the same file format, checked, kept and
//! run the same way. The app holds no code for any of them.

/// Each by its name (its folder's under `plugins/`, for those packed here), and its file.
pub(crate) const BUNDLED: &[(&str, &[u8])] = &[
    ("brush-engine", include_bytes!("../../bundled-plugins/brush-engine.craft-plugin")),
    ("colour-tools", include_bytes!("../../bundled-plugins/colour-tools.craft-plugin")),
    ("interface-look", include_bytes!("../../bundled-plugins/interface-look.craft-plugin")),
    ("keyboard-shortcuts", include_bytes!("../../bundled-plugins/keyboard-shortcuts.craft-plugin")),
    ("krita-brushes", include_bytes!("../../bundled-plugins/krita-brushes.craft-plugin")),
    ("smart-bones", include_bytes!("../../bundled-plugins/smart-bones.craft-plugin")),
    ("stamp-brushes", include_bytes!("../../bundled-plugins/stamp-brushes.craft-plugin")),
    ("storage-folder", include_bytes!("../../bundled-plugins/storage-folder.craft-plugin")),
];

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use super::*;
    use crate::plugins::package::{read_package, sha256};
    use crate::plugins::{Plugins, host};

    /// What to do when one of these fails.
    const REPACK: &str = "re-pack them: python tools/pack_plugin.py --bundle";

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    /// The files under `folder` as `prefix`-led paths, in name order, as the pack tool walks them.
    fn files_under(folder: &Path, prefix: &str, out: &mut Vec<(String, PathBuf)>) {
        let mut names: Vec<String> =
            std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        for name in names {
            if name.starts_with('.') || name == "target" || name == "dist" {
                continue;
            }
            let full = folder.join(&name);
            if full.is_dir() {
                files_under(&full, &format!("{prefix}{name}/"), out);
            } else {
                out.push((format!("{prefix}{name}"), full));
            }
        }
    }

    /// The SHA-256 the pack tool records of what plugin `name` is built from.
    fn sources_digest(name: &str) -> String {
        let mut stream = Vec::new();
        for (folder, label) in
            [(root().join("plugins").join(name), "plugin/"), (root().join("sdk/tooncraft-plugin"), "sdk/")]
        {
            let mut files = Vec::new();
            files_under(&folder, "", &mut files);
            for (path, full) in files {
                let data = std::fs::read(full).unwrap();
                let mut lf = Vec::with_capacity(data.len());
                let mut i = 0;
                while i < data.len() {
                    if data[i] == b'\r' && data.get(i + 1) == Some(&b'\n') {
                        i += 1;
                        continue;
                    }
                    lf.push(data[i]);
                    i += 1;
                }
                stream.extend_from_slice(format!("{label}{path}").as_bytes());
                stream.extend_from_slice(&(lf.len() as u64).to_le_bytes());
                stream.extend_from_slice(&lf);
            }
        }
        sha256(&stream)
    }

    #[test]
    fn each_bundled_file_is_its_folder_packed_from_the_sources_as_they_are() {
        let folders: Vec<String> = std::fs::read_dir(root().join("plugins"))
            .unwrap()
            .map(|e| e.unwrap())
            .filter(|e| e.path().join("manifest.json").is_file())
            .map(|e| e.file_name().into_string().unwrap())
            .collect();
        let bundled_dir = root().join("crates/core/bundled-plugins");
        let taken = |name: &str| bundled_dir.join(format!("{name}.made")).is_file();
        let packed_here = BUNDLED.iter().filter(|(name, _)| !taken(name)).count();
        assert_eq!(folders.len(), packed_here, "every plugin folder is bundled: {REPACK}");
        for (name, bytes) in BUNDLED {
            let package = read_package(bytes).unwrap_or_else(|why| panic!("{name}: {why:?}"));
            if taken(name) {
                // a universal plugin, taken in as it is: the file its note records, naming this app
                let made = std::fs::read_to_string(bundled_dir.join(format!("{name}.made"))).unwrap();
                let recorded = made.lines().next().unwrap_or_default().trim();
                assert_eq!(
                    recorded,
                    sha256(bytes),
                    "{name} changed since it was taken in: python tools/pack_plugin.py --take"
                );
                assert!(package.manifest.apps.contains_key("tooncraft"), "{name} names this app");
                assert!(package.manifest.id.starts_with("io.github.artcraftandroid."), "{name}");
                continue;
            }
            assert!(folders.contains(&(*name).to_owned()), "{name}");
            let manifest = std::fs::read_to_string(root().join("plugins").join(name).join("manifest.json")).unwrap();
            assert_eq!(String::from_utf8_lossy(&package.text), manifest.replace("\r\n", "\n"), "{name}: {REPACK}");
            let recorded =
                std::fs::read_to_string(root().join(format!("crates/core/bundled-plugins/{name}.sources"))).unwrap();
            assert_eq!(recorded.trim(), sources_digest(name), "{name}'s sources changed since it was packed: {REPACK}");
            assert!(package.manifest.id.starts_with("io.github.artcraftandroid."), "{name}");
        }
    }

    #[test]
    fn the_bundled_plugins_come_off_and_run_as_imported_ones_do() {
        let dir = crate::plugins::tests::store("bundled");
        let plugins = Plugins::kept_in(Some(dir.clone()), BUNDLED);
        let listed = plugins.plugins();
        assert_eq!(listed.len(), BUNDLED.len());
        // off, from the app, kept as any imported plugin is
        for p in &listed {
            assert!(!p.on && p.bundled && p.problem.is_none(), "{p:?}");
            assert!(dir.join(&p.id).join(&p.version).join("plugin.wasm").is_file());
        }
        assert!(plugins.restricted());
        // each starts as an imported plugin starts, Restricted mode on
        for p in &listed {
            assert_eq!(plugins.set_on(p.id.clone(), true), None, "{}", p.id);
        }
        for p in &listed {
            let ready = crate::plugins::tests::wait_for(Duration::from_secs(20), || {
                plugins
                    .plugins()
                    .iter()
                    .any(|q| q.id == p.id && !q.adds.is_empty() || q.id == p.id && !q.settings.is_empty())
            });
            assert!(ready, "{} put nothing in the app", p.id);
        }
        // each start ends with what it puts in the app all there (a loaded machine starts them slowly)
        let has = |end: &str, adds: &str| {
            plugins.plugins().iter().any(|p| p.id.ends_with(end) && p.adds.iter().any(|a| a == adds))
        };
        for (end, adds) in [
            ("interface-look", "the interface's colours"),
            ("keyboard-shortcuts", "8 keys"),
            ("colour-tools", "3 filters"),
            ("krita-brushes", "a brush engine for .kpp, .bundle, .myb files"),
            ("brush-engine", "a brush engine for .brush, .brushset, .brushlibrary files"),
        ] {
            assert!(crate::plugins::tests::wait_for(Duration::from_secs(20), || has(end, adds)), "{end}: {adds}");
        }
        let cards = plugins.plugins();
        let card = |end: &str| cards.iter().find(|p| p.id.ends_with(end)).unwrap().clone();
        assert_eq!(card("interface-look").settings.len(), 4);
        assert!(card("interface-look").adds.iter().any(|a| a == "the interface's colours"));
        assert!(card("keyboard-shortcuts").adds.iter().any(|a| a == "8 keys"), "{:?}", card("keyboard-shortcuts").adds);
        assert!(card("colour-tools").adds.iter().any(|a| a == "3 filters"), "{:?}", card("colour-tools").adds);
        assert_eq!(plugins.filters().len(), 3);
        // the look the plugin sets by default: its accent
        assert_eq!(plugins.look().accent, Some(0xFF9F0A));
        // removed, one stays removed at the next start; the others stay on
        assert!(plugins.remove("io.github.artcraftandroid.colour-tools".into()));
        plugins.stop_all();
        drop(plugins);
        let again = Plugins::kept_in(Some(dir.clone()), BUNDLED);
        assert_eq!(again.plugins().len(), BUNDLED.len() - 1);
        assert!(again.plugins().iter().all(|p| p.on));
        again.stop_all();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_stamp_brushes_come_into_the_brush_library_once() {
        let dir = crate::plugins::tests::store("stamps");
        let plugins = Plugins::kept_in(Some(dir.clone()), BUNDLED);
        let session = crate::Session::with_canvas(64, 48, 24);
        session.use_plugins(Arc::clone(&plugins));
        let collections = |s: &crate::Session| s.shared.state.lock().editor.library().collections.len();
        let before = collections(&session);
        assert_eq!(plugins.set_on("io.github.artcraftandroid.stamp-brushes".into(), true), None);
        assert!(crate::plugins::tests::wait_for(Duration::from_secs(20), || collections(&session) == before + 1));
        {
            let st = session.shared.state.lock();
            let lib = st.editor.library();
            let added = lib.collections.last().unwrap();
            assert_eq!(added.name, "Stamps");
            assert_eq!(added.brushes.len(), 5);
        }
        // a start after: not again
        plugins.stop_all();
        assert_eq!(plugins.set_on("io.github.artcraftandroid.stamp-brushes".into(), true), None);
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(collections(&session), before + 1);
        plugins.stop_all();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The bundled Smart Bones plugin.
    const SMART_BONES: &str = "io.github.artcraftandroid.smart-bones";

    fn undo_steps(session: &crate::Session) -> usize {
        session.shared.state.lock().editor.undo_steps()
    }

    /// What Smart Bones keeps in the open project under `key`.
    fn smart_kept(session: &crate::Session, key: &str) -> Option<serde_json::Value> {
        session.shared.state.lock().editor.plugin_data(SMART_BONES).and_then(|m| m.get(key).cloned())
    }

    /// Effect `effect`'s keys on layer `layer`.
    fn effect_keys(session: &crate::Session, layer: u64, effect: u64) -> tooncraft_engine::keyframes::Keyframes {
        let st = session.shared.state.lock();
        let (list, _) = st.editor.plugin_effects(layer).unwrap();
        list.iter().find(|e| e.id == effect).unwrap().keyframes.clone()
    }

    /// Effect `effect`'s key on `channel` at `frame` (as its keys count), if it has one there.
    fn key_at(session: &crate::Session, layer: u64, effect: u64, channel: &str, frame: i64) -> Option<f32> {
        let keys = effect_keys(session, layer, effect);
        let key = keys.channel(channel)?.keys.iter().find(|k| k.frame == frame)?.clone();
        match key.value {
            tooncraft_engine::keyframes::KeyValue::Float(v) => Some(v),
            _ => None,
        }
    }

    fn near(v: Option<f32>, want: f32) -> bool {
        v.is_some_and(|v| (v - want).abs() < 1e-3)
    }

    /// The person keys effect `effect`'s `channel` to `value` at `frame`: a step of theirs, then
    /// the plugins told.
    fn person_keys(session: &crate::Session, layer: u64, effect: u64, channel: &str, frame: i64, value: f32) {
        use tooncraft_engine::easing::Easing;
        use tooncraft_engine::keyframes::{FLOAT, KeyValue};
        assert!(session.shared.state.lock().editor.plugin_edit_effects(layer, |list| {
            let e = list.iter_mut().find(|e| e.id == effect).unwrap();
            e.keyframes.channel_mut(channel, FLOAT).unwrap().set(frame, KeyValue::Float(value), &Easing::default());
            true
        }));
        session.timeline();
    }

    /// The row of the panel showing whose label starts `with`.
    fn panel_row(plugins: &Plugins, with: &str) -> Option<u32> {
        use crate::plugins::panel::PanelRow;
        let panel = plugins.panel()?;
        let at = panel.rows().iter().position(|r| match r {
            PanelRow::Button { label } | PanelRow::Switch { label, .. } | PanelRow::Choice { label, .. } => {
                label.starts_with(with)
            }
            _ => false,
        })?;
        Some(at as u32)
    }

    /// The drawing layer of the current drawing with effects, and its Bones and Mesh effects' ids.
    fn rig_and_mesh(state: &mut host::HostState) -> (u64, u64, u64) {
        let layers = crate::plugins::api::call(state, "layers.list", serde_json::Value::Null).unwrap();
        for l in layers.as_array().unwrap() {
            let id = l["id"].as_u64().unwrap();
            let list = crate::plugins::api::call(state, "effects.list", serde_json::json!({ "layer": id })).unwrap();
            let of = |kind: &str| {
                list.as_array().unwrap().iter().find(|e| e["kind"] == kind).map(|e| e["id"].as_u64().unwrap())
            };
            if let (Some(rig), Some(mesh)) = (of("bones"), of("mesh")) {
                return (id, rig, mesh);
            }
        }
        panic!("no rigged layer: {layers}");
    }

    #[test]
    fn smart_bones_bend_a_mesh_as_its_bone_turns_in_the_persons_own_undo_step_and_after_a_reopen() {
        use serde_json::json;
        let dir = crate::plugins::tests::store("smart-bones");
        let plugins = Plugins::kept_in(Some(dir.clone()), BUNDLED);
        let session = crate::Session::with_canvas(64, 48, 24);
        session.use_plugins(Arc::clone(&plugins));
        assert_eq!(plugins.set_on(SMART_BONES.into(), true), None);
        let wait = Duration::from_secs(20);
        // started, and listening for changes
        let started = || {
            plugins.plugins().iter().any(|p| p.id == SMART_BONES && p.adds.iter().any(|a| a.starts_with("listens for")))
        };
        assert!(crate::plugins::tests::wait_for(wait, started));
        let host = plugins.host(SMART_BONES).unwrap();
        let mut state = host::HostState::bare(Arc::clone(&host));
        let (layer, rig, mesh) = crate::plugins::tests::rigged(&session, &mut state);
        let start = i64::from(session.shared.state.lock().editor.plugin_effects(layer).unwrap().1);
        let at = i64::from(session.shared.state.lock().editor.frame()) - start;
        // the person turns the bone a radian and moves a mesh point 10 px right there
        person_keys(&session, layer, rig, "brot,0", at, 1.0);
        person_keys(&session, layer, mesh, "cx,3", at, 50.0);
        // a pose added at that angle on the panel: kept in the project, as a step of its own
        assert!(plugins.run_command(format!("{SMART_BONES}:smart_bones"), String::new()));
        assert!(crate::plugins::tests::wait_for(wait, || panel_row(&plugins, "Add Pose").is_some()));
        let steps = undo_steps(&session);
        assert!(plugins.panel_touched(panel_row(&plugins, "Add Pose").unwrap(), 1.0));
        assert!(crate::plugins::tests::wait_for(wait, || smart_kept(&session, "baked").is_some()));
        assert!(crate::plugins::tests::wait_for(wait, || undo_steps(&session) == steps + 1));
        let bones = smart_kept(&session, "bones").unwrap();
        assert_eq!(bones[0]["layer"], json!({ "$id": layer }), "{bones}");
        let pose = &bones[0]["poses"][0];
        assert!((pose["turn"].as_f64().unwrap() - 1.0).abs() < 1e-4, "{bones}");
        assert_eq!(pose["meshes"][0]["points"], json!([[3, 10.0, 0.0]]), "{bones}");
        assert!(near(key_at(&session, layer, mesh, "cx,3", at), 50.0));
        // the person keys the bone half way back ten frames on: the mesh's keys follow over the
        // frames between, linear as the pose eases in, within the person's own step
        let steps = undo_steps(&session);
        person_keys(&session, layer, rig, "brot,0", at + 10, 0.5);
        assert_eq!(undo_steps(&session), steps + 1);
        assert!(crate::plugins::tests::wait_for(wait, || near(key_at(&session, layer, mesh, "cx,3", at + 10), 45.0)));
        assert!(near(key_at(&session, layer, mesh, "cx,3", at + 5), 47.5));
        assert!(near(key_at(&session, layer, mesh, "cy,3", at + 5), 40.0));
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(undo_steps(&session), steps + 1);
        // one undo takes back both, and it isn't written again behind it: redo brings both back
        assert!(session.undo());
        assert_eq!(key_at(&session, layer, rig, "brot,0", at + 10), None);
        assert_eq!(key_at(&session, layer, mesh, "cx,3", at + 10), None);
        session.timeline();
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(key_at(&session, layer, mesh, "cx,3", at + 10), None);
        assert!(session.redo());
        assert!(near(key_at(&session, layer, mesh, "cx,3", at + 10), 45.0));
        // saved and reopened: its objects have new ids, and it still drives the mesh
        let bytes = session.project_file().unwrap();
        assert!(session.open_project_file(bytes).is_ok());
        let (layer, rig, mesh) = rig_and_mesh(&mut state);
        let bones = smart_kept(&session, "bones").unwrap();
        assert_eq!((&bones[0]["layer"], &bones[0]["effect"]), (&json!({ "$id": layer }), &json!({ "$id": rig })));
        person_keys(&session, layer, rig, "brot,0", at + 20, 0.0);
        assert!(crate::plugins::tests::wait_for(wait, || near(key_at(&session, layer, mesh, "cx,3", at + 20), 40.0)));
        assert!(near(key_at(&session, layer, mesh, "cx,3", at + 15), 42.5));
        assert!(near(key_at(&session, layer, mesh, "cx,3", at + 10), 45.0));
        // turned off, it changes nothing
        assert_eq!(plugins.set_on(SMART_BONES.into(), false), None);
        assert!(crate::plugins::tests::wait_for(wait, || host.has_ended()));
        let before = effect_keys(&session, layer, mesh);
        person_keys(&session, layer, rig, "brot,0", at + 30, 1.0);
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(effect_keys(&session, layer, mesh), before);
        plugins.stop_all();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Timed in a process of its own: the host makes one module at a time for the whole process,
    /// so other tests' modules queued in front of these would be counted as their start.
    #[test]
    fn a_bundled_plugin_starts_in_milliseconds() {
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "plugins::bundled::tests::bundled_plugins_started_alone",
                "--exact",
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        println!("{said}");
        assert!(out.status.success(), "{said}{}", String::from_utf8_lossy(&out.stderr));
        assert!(said.contains("1 passed"), "{said}");
    }

    #[test]
    #[ignore = "run by a_bundled_plugin_starts_in_milliseconds"]
    fn bundled_plugins_started_alone() {
        for (name, bytes) in BUNDLED {
            let package = read_package(bytes).unwrap();
            let engine = craft_plugin_host::runtime::preferred();
            let most_first = if engine == craft_plugin_host::runtime::EngineKind::Compiler { 5000.0 } else { 1000.0 };
            // one that opens a door as it starts needs the app's list around it: started there,
            // until its door is open (the copy behind it started too)
            if crate::plugins::card::read(&package.text).is_some_and(|c| !c.engines.is_empty()) {
                let dir = crate::plugins::tests::store(&format!("bundled-start-{name}"));
                let plugins = Plugins::kept_in(Some(dir.clone()), &[(name, bytes)]);
                let id = package.manifest.id.clone();
                let start = || {
                    let started = Instant::now();
                    assert_eq!(plugins.set_on(id.clone(), true), None, "{name}");
                    let open = crate::plugins::tests::wait_for(Duration::from_secs(30), || {
                        !plugins.engines.engines().is_empty()
                    });
                    assert!(open, "{name}'s door");
                    let took = started.elapsed().as_secs_f64() * 1000.0;
                    let host = plugins.host(&id).unwrap();
                    assert_eq!(plugins.set_on(id.clone(), false), None);
                    assert!(crate::plugins::tests::wait_for(Duration::from_secs(10), || host.has_ended()));
                    took
                };
                let (first, again) = (start(), start());
                println!("{name}: started on the {engine:?}, its door open, in {first:.1} ms, again in {again:.1} ms");
                // (two modules readied: its own and the copy behind its door, the tests' load around)
                assert!(first < most_first * 2.0, "{name} took {first} ms to start");
                assert!(again < 3000.0, "{name} took {again} ms to start again");
                plugins.stop_all();
                let _ = std::fs::remove_dir_all(&dir);
                continue;
            }
            let code = &package.files.iter().find(|(p, _)| p == "plugin.wasm").unwrap().1;
            let shared = host::HostShared::new(
                package.manifest.id.clone(),
                package.manifest.name.clone(),
                package.manifest.version.clone(),
                None,
                std::sync::Weak::new(),
                crate::plugins::artwork::ToonApp::new(std::sync::Weak::new()).side(),
            );
            // the first start compiles it (the compiler, where it runs; the interpreter only readies
            // it); a second finds it compiled, as a restart does from the cache beside the plugins
            let start = || {
                let started = Instant::now();
                let running = host::Running::start(code, Arc::clone(&shared));
                assert!(running.is_ok(), "{name}");
                started.elapsed().as_secs_f64() * 1000.0
            };
            let (first, again) = (start(), start());
            println!(
                "{name}: {} KB module on the {engine:?}: checked, readied and started in {first:.1} ms, again in {again:.1} ms",
                code.len() / 1024
            );
            assert!(first < most_first, "{name} took {first} ms to start");
            assert!(again < 1000.0, "{name} took {again} ms to start again");
        }
    }
}
