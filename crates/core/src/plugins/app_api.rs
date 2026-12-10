//! The generated part of plugins' app API: `app.canvas.<method>` and `app.plugins.<method>`, every
//! method the app's own screens call on the session and on the plugins, its arguments by name and
//! its answer as JSON. Made from the source as the core is built (`build_app_api.rs`), so a method
//! the app gains is there for plugins at once; these may change with the app (`TIER`), unlike the
//! hand-written methods (`docs/plugins.md`), which are only ever added to. `app.api` lists them,
//! and those left out with why.

use serde_json::{Value, json};

/// A method of the generated API: its name, each argument's name and type, its answer's type, and
/// the first paragraph of its documentation.
pub(crate) struct ApiMethod {
    pub name: &'static str,
    pub args: &'static [(&'static str, &'static str)],
    pub answer: &'static str,
    pub doc: &'static str,
}

/// What the generated methods promise: no more than this version of the app.
pub(crate) const TIER: &str = "may change with the app";

/// Argument `name` of `args`, as type `T` (missing is null: none, for an optional one).
fn arg<T: serde::de::DeserializeOwned>(args: &Value, name: &str) -> Result<T, String> {
    let value = args.get(name).cloned().unwrap_or(Value::Null);
    serde_json::from_value(value).map_err(|e| format!("`{name}`: {e}"))
}

/// `value` as an answer.
fn answer<T: serde::Serialize>(value: T) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|e| e.to_string())
}

include!(concat!(env!("OUT_DIR"), "/app_api.rs"));

/// What `app.api` answers: the generated methods (name, arguments, answer, words) and what they
/// promise, and the methods left out with why.
pub(crate) fn listing() -> Value {
    let methods: Vec<Value> = methods()
        .into_iter()
        .map(|m| {
            let args: Vec<Value> = m.args.iter().map(|(name, ty)| json!({ "name": name, "type": ty })).collect();
            json!({ "name": m.name, "args": args, "answer": m.answer, "doc": m.doc })
        })
        .collect();
    let left: Vec<Value> = left_out().into_iter().map(|(name, why)| json!({ "name": name, "why": why })).collect();
    json!({ "tier": TIER, "methods": methods, "left_out": left })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_s_own_methods_are_listed_with_their_arguments_and_those_left_out_say_why() {
        let all = methods();
        assert!(all.len() > 250, "{} methods", all.len());
        let named = |name: &str| all.iter().find(|m| m.name == name);
        let rename = named("app.canvas.rename_layer").expect("rename_layer");
        assert_eq!(rename.args, &[("index", "u32"), ("name", "String")]);
        assert_eq!(rename.answer, "()");
        // its words, the first paragraph of its documentation
        let opacity = named("app.canvas.layer_opacity").expect("layer_opacity");
        assert!(opacity.doc.starts_with("The selected row's opacity"), "{}", opacity.doc);
        assert!(!opacity.doc.contains('\n'));
        assert!(named("app.plugins.running_count").is_some());
        // none twice, the platform's and the interface's own left out
        let mut names: Vec<&str> = all.iter().map(|m| m.name).collect();
        names.sort_unstable();
        let count = names.len();
        names.dedup();
        assert_eq!(names.len(), count, "a method twice");
        let left = left_out();
        let why = |name: &str| left.iter().find(|(n, _)| *n == name).map(|(_, why)| *why);
        assert_eq!(why("app.canvas.attach_window"), Some("the platform's window"));
        assert_eq!(why("app.plugins.set_on"), Some("the plugins' list, the person's"));
        assert_eq!(why("app.canvas.undo"), Some("the person's own (commands.run runs the app's)"));
        assert_eq!(why("app.canvas.take_gradient_delete"), Some("what the interface takes to show"));
        assert!(named("app.canvas.undo").is_none() && named("app.plugins.install").is_none());
        // nothing that names a place on disk: plugins reach files only through their own folders
        for name in ["app.canvas.save_project", "app.plugins.install_path"] {
            assert!(named(name).is_none(), "{name}");
            assert!(why(name).is_some_and(|w| w.contains("place on disk")), "{name}: {:?}", why(name));
        }
        assert!(all.iter().all(|m| m.args.iter().all(|(arg, _)| !arg.contains("path") && !arg.contains("folder"))));
        // one whose types JSON doesn't carry says which
        assert!(left.iter().any(|(_, why)| why.contains("JSON doesn't carry")), "{left:?}");
        let listed = listing();
        assert_eq!(listed["tier"], TIER);
        assert_eq!(listed["methods"].as_array().map(Vec::len), Some(all.len()));
    }

    #[test]
    fn a_generated_method_takes_its_arguments_by_name_and_answers_as_json() {
        let s = crate::Session::with_canvas(64, 48, 24);
        let renamed = call_canvas(&s, "rename_layer", &json!({ "index": 0, "name": "Sky" }));
        assert_eq!(renamed, Some(Ok(Value::Null)));
        // an answer of none is null, and a getter's answer what it gives
        assert_eq!(call_canvas(&s, "set_layer_opacity", &json!({ "opacity": 0.5 })), Some(Ok(Value::Null)));
        assert_eq!(call_canvas(&s, "layer_opacity", &json!({})), Some(Ok(json!(0.5))));
        // an argument missing or of another type says which
        let missing = call_canvas(&s, "rename_layer", &json!({ "index": 0 })).unwrap().unwrap_err();
        assert!(missing.starts_with("`name`"), "{missing}");
        let wrong = call_canvas(&s, "rename_layer", &json!({ "index": "one", "name": "Sky" })).unwrap().unwrap_err();
        assert!(wrong.starts_with("`index`"), "{wrong}");
        // none of that name, and none left out, is called
        assert_eq!(call_canvas(&s, "explode", &json!({})), None);
        assert_eq!(call_canvas(&s, "attach_window", &json!({ "window": 1, "width": 1, "height": 1 })), None);
        assert_eq!(call_canvas(&s, "undo", &json!({})), None);
    }
}
