//! Web-view panels: the panel asked for, where its page's requests go, the policy it carries, and
//! its messages both ways.

use super::*;

const ORIGIN: &str = "https://com.example.curves.plugin.invalid";

fn domains(list: &[&str]) -> Vec<String> {
    list.iter().map(|d| (*d).to_owned()).collect()
}

#[test]
fn a_web_panel_reads_as_asked() {
    let panel =
        read_panel(&json!({ "id": "curves", "title": "Curves", "html": "ui/panel.html", "size": [320, 240.5] }));
    assert_eq!(
        panel.unwrap(),
        WebPanel {
            id: "curves".into(),
            title: Some("Curves".into()),
            html: "ui/panel.html".into(),
            width: 320.0,
            height: 240.5
        }
    );
    let untitled = read_panel(&json!({ "id": "a_1-b", "html": "Panel.HTM", "size": [40, 2000] })).unwrap();
    assert_eq!((untitled.title, untitled.html.as_str()), (None, "Panel.HTM"));
}

#[test]
fn a_web_panel_that_doesnt_hold_up_is_refused_saying_why() {
    let why = |args: Value| read_panel(&args).err().map(|e| e.message).unwrap_or_default();
    let fine = json!({ "id": "p", "html": "p.html", "size": [100, 100] });
    let with = |key: &str, value: Value| {
        let mut args = fine.clone();
        args[key] = value;
        args
    };
    assert!(read_panel(&fine).is_ok());
    for id in [json!(""), json!("Caps"), json!("a b"), json!("x".repeat(65)), json!(3)] {
        assert!(why(with("id", id)).contains("`id`"));
    }
    for html in ["../p.html", "/p.html", "p.js", "p.html/", ".p.html", "a/../p.html", "p .html"] {
        assert!(why(with("html", json!(html))).contains("`html`"), "{html}");
    }
    assert!(why(with("html", Value::Null)).contains("`html`"));
    assert!(why(with("title", json!("t".repeat(61)))).contains("`title`"));
    assert!(why(with("title", json!("a\nb"))).contains("`title`"));
    for size in [json!([39, 100]), json!([100, 2001]), json!([100]), json!("big"), json!([100, -5])] {
        assert!(why(with("size", size)).contains("`size`"));
    }
}

#[test]
fn each_plugin_s_pages_come_from_a_host_of_its_own_nobody_answers() {
    assert_eq!(asset_host("com.example.curves"), "com.example.curves.plugin.invalid");
    assert_ne!(asset_host("com.example.a"), asset_host("com.example.b"));
}

#[test]
fn its_origin_s_paths_are_its_assets_and_nothing_outside_them() {
    let asset = |path: &str| Route::Asset(path.to_owned());
    assert_eq!(route(ORIGIN, None, &format!("{ORIGIN}/panel.html")), asset("panel.html"));
    assert_eq!(route(ORIGIN, None, &format!("{ORIGIN}/js/app.js?v=2#top")), asset("js/app.js"));
    assert_eq!(route(ORIGIN, None, &format!("{ORIGIN}/my%2Dfile.css")), asset("my-file.css"));
    for path in
        ["", "/", "/../manifest.json", "/%2e%2e/manifest.json", "/a/%2E%2E/b", "/a//b", "/%zz", "/%4", "/%ff", "/x\\y"]
    {
        assert_eq!(route(ORIGIN, None, &format!("{ORIGIN}{path}")), Route::Blocked, "{path:?}");
    }
    // a host that only starts as its own is another site
    let net = domains(&["api.example.com"]);
    assert_eq!(route(ORIGIN, Some(&net), &format!("{ORIGIN}.evil.com/panel.html")), Route::Blocked);
    assert_eq!(route(ORIGIN, Some(&domains(&["*.evil.com"])), &format!("{ORIGIN}.evil.com/x")), Route::Network);
}

#[test]
fn the_internet_only_once_let_and_only_the_domains_named_over_https() {
    let net = domains(&["api.example.com", "*.tiles.example.org"]);
    let go = |network: Option<&[String]>, url: &str| route(ORIGIN, network, url);
    assert_eq!(go(Some(&net), "https://api.example.com/v1?q=1"), Route::Network);
    assert_eq!(go(Some(&net), "HTTPS://API.example.com/v1"), Route::Network);
    assert_eq!(go(Some(&net), "https://a.b.tiles.example.org/1.png"), Route::Network);
    // not let: nothing
    assert_eq!(go(None, "https://api.example.com/v1"), Route::Blocked);
    // let, but none named: nothing (a page's requests are only to domains named)
    assert_eq!(go(Some(&[]), "https://api.example.com/v1"), Route::Blocked);
    for url in [
        "http://api.example.com/v1",
        "https://example.com/",
        "https://api.example.com.evil.com/",
        "https://evil.com/?https://api.example.com/",
        "https://api.example.com@evil.com/",
        "https://api%2eexample.com/",
        "wss://api.example.com/",
        "file:///etc/passwd",
        "data:text/html,hi",
        "javascript:alert(1)",
    ] {
        assert_eq!(go(Some(&net), url), Route::Blocked, "{url}");
    }
}

#[test]
fn the_page_goes_only_to_its_own_pages() {
    assert!(navigates(ORIGIN, &format!("{ORIGIN}/other.html")));
    assert!(navigates(ORIGIN, ORIGIN));
    assert!(navigates(ORIGIN, &format!("{ORIGIN}?tab=2")));
    assert!(navigates(ORIGIN, &format!("{ORIGIN}#part")));
    for url in [
        "https://example.com/".to_owned(),
        format!("{ORIGIN}.evil.com/"),
        format!("{ORIGIN}:8080/"),
        "about:blank".to_owned(),
        "javascript:void(0)".to_owned(),
    ] {
        assert!(!navigates(ORIGIN, &url), "{url}");
    }
}

#[test]
fn the_policy_lets_in_only_its_own_and_the_domains_once_let() {
    let shut = content_policy(None);
    for part in [
        "default-src 'self'",
        "connect-src 'self';",
        "img-src 'self' data: blob:;",
        "frame-src 'none'",
        "object-src 'none'",
        "form-action 'none'",
        "base-uri 'none'",
    ] {
        assert!(shut.contains(part), "{part} in {shut}");
    }
    assert!(!shut.contains("https://"));
    let open = content_policy(Some(&domains(&["api.example.com", "*.tiles.example.org", "bad domain;script-src *"])));
    assert!(open.contains("connect-src 'self' https://api.example.com https://*.tiles.example.org;"), "{open}");
    assert!(open.contains("img-src 'self' data: blob: https://api.example.com https://*.tiles.example.org;"));
    // a domain that isn't one can't add to the policy
    assert!(!open.contains("script-src *") && !open.contains("bad"));
    assert!(open.contains("script-src 'self' 'unsafe-inline';"));
}

#[test]
fn assets_are_served_as_their_kind() {
    assert_eq!(mime("panel.html"), "text/html; charset=utf-8");
    assert_eq!(mime("a/b/App.JS"), "text/javascript; charset=utf-8");
    assert_eq!(mime("m.mjs"), "text/javascript; charset=utf-8");
    assert_eq!(mime("s.css"), "text/css; charset=utf-8");
    assert_eq!(mime("k.png"), "image/png");
    assert_eq!(mime("k.svg"), "image/svg+xml");
    assert_eq!(mime("e.wasm"), "application/wasm");
    assert_eq!(mime("f.woff2"), "font/woff2");
    assert_eq!(mime("noextension"), "application/octet-stream");
    assert_eq!(mime("x.exe"), "application/octet-stream");
}

#[test]
fn the_bridge_gives_the_page_one_way_to_post_on_every_web_view() {
    for part in
        ["CraftBridge.post", "messageHandlers.craft", "chrome.webview.postMessage", "JSON.stringify", "Object.freeze"]
    {
        assert!(BRIDGE.contains(part), "{part}");
    }
}

#[test]
fn a_page_s_post_reaches_the_plugin_as_a_web_message() {
    assert_eq!(
        web_message("curves", r#"{"points":[1,2]}"#).unwrap(),
        json!({ "type": "web", "panel": "curves", "data": { "points": [1, 2] } })
    );
    assert_eq!(web_message("p", "null").unwrap()["data"], Value::Null);
    // text that isn't JSON arrives as that text
    assert_eq!(web_message("p", "not json").unwrap()["data"], json!("not json"));
    let big = format!("\"{}\"", "x".repeat(MOST_MESSAGE));
    assert_eq!(web_message("p", &big).unwrap_err().code, "too_big");
}

#[test]
fn a_plugin_s_post_reaches_the_page_as_a_message_event() {
    let post = read_post(&json!({ "panel": "curves", "data": { "a": [1, "b\u{2028}"] } })).unwrap();
    assert_eq!(post.panel, "curves");
    assert_eq!(serde_json::from_str::<Value>(&post.data).unwrap(), json!({ "a": [1, "b\u{2028}"] }));
    let script = deliver_script(&post.data);
    assert!(script.starts_with("window.dispatchEvent(new MessageEvent(\"message\", { data: {"));
    assert!(script.contains("\\u2028") && !script.contains('\u{2028}'));
    assert_eq!(read_post(&json!({ "panel": "p" })).unwrap().data, "null");
    assert!(read_post(&json!({ "data": 1 })).unwrap_err().message.contains("`panel`"));
    let big = json!({ "panel": "p", "data": "x".repeat(MOST_MESSAGE) });
    assert_eq!(read_post(&big).unwrap_err().code, "too_big");
}

#[test]
fn posts_wait_for_the_page_to_load_and_then_go_in_order() {
    let mut posts = Posts::default();
    assert_eq!(posts.post("1".into()), None);
    assert_eq!(posts.post("2".into()), None);
    assert_eq!(posts.loaded(), ["1", "2"]);
    assert_eq!(posts.post("3".into()).as_deref(), Some("3"));
    posts.loading();
    for n in 0..MOST_WAITING + 5 {
        assert_eq!(posts.post(n.to_string()), None);
    }
    let waited = posts.loaded();
    assert_eq!(waited.len(), MOST_WAITING);
    assert_eq!(waited.first().map(String::as_str), Some("5"));
    assert!(posts.loaded().is_empty());
}
