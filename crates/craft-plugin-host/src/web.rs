//! Web-view panels: a panel a plugin makes of its own page, shown in the platform's web view (Android's
//! WebView, WebView2 or WebKit on the desktop, WKWebView on the iPad), for what rows and a drawn
//! picture can't do.
//!
//! - `ui.web_panel { id, title?, html: "panel.html", size: [width, height] }` shows it
//!   ([`read_panel`]): `html` is a page in its package's `assets/`, as `assets.read` takes it.
//! - Its page is served from the plugin's own origin ([`asset_host`]), only from its `assets/`
//!   ([`route`]), with a content policy ([`content_policy`]) that lets nothing else in: no other
//!   site's scripts, frames, forms or plugins. The internet only once the person lets the plugin
//!   (its Network switch), and then only the domains its manifest names, over https. The policy
//!   holds for every redirect too, so the web view's own following of them reaches nothing else.
//!   The page can't go anywhere but its own pages ([`navigates`]).
//! - Page and plugin talk in JSON. The page's `craft.post(data)` (the [`BRIDGE`] script, run before
//!   the page's own) reaches the plugin as a `web` message ([`web_message`]:
//!   `{ "type": "web", "panel", "data" }`). The plugin's `ui.web_post { panel, data }`
//!   ([`read_post`]) reaches the page as a `message` event whose `data` is `data`
//!   ([`deliver_script`]); posts before the page has loaded wait for it ([`Posts`]).
//! - `ui.close_panel` closes it, as it does the other kinds.

use std::collections::VecDeque;

use serde_json::{Value, json};

use crate::app::ApiError;
use crate::draw::{LARGEST_PANEL, SMALLEST_PANEL};
use crate::text::{safe_path, shows_plainly};

/// The most one message carries either way, in bytes of its JSON.
pub const MOST_MESSAGE: usize = 256 * 1024;

/// The most posts waiting for a page to load; past it the oldest go.
pub const MOST_WAITING: usize = 64;

/// A web-view panel as `ui.web_panel` asks for it.
#[derive(Clone, Debug, PartialEq)]
pub struct WebPanel {
    pub id: String,
    pub title: Option<String>,
    /// Its page, a path in its package's `assets/`.
    pub html: String,
    pub width: f32,
    pub height: f32,
}

/// The web-view panel `ui.web_panel` asks for, checked: an id as a rows panel's (lowercase letters,
/// digits, `-` and `_`, at most 64), a title of at most 60 characters, a page in its assets ending
/// `.html` or `.htm`, a size within [`SMALLEST_PANEL`] and [`LARGEST_PANEL`] each way, in points.
pub fn read_panel(args: &Value) -> Result<WebPanel, ApiError> {
    let id = args.get("id").and_then(Value::as_str).unwrap_or_default();
    let id_holds = !id.is_empty()
        && id.len() <= 64
        && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'));
    if !id_holds {
        return Err(ApiError::bad("`id` is lowercase letters, digits, - and _ (at most 64)"));
    }
    let title = match args.get("title") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let title = value.as_str().filter(|t| shows_plainly(t, 60));
            Some(title.ok_or_else(|| ApiError::bad("`title` is plain text of at most 60 characters"))?.to_owned())
        }
    };
    let html = args.get("html").and_then(Value::as_str).filter(|p| safe_path(p) && is_page(p));
    let html = html.ok_or_else(|| ApiError::bad("`html` is a page in its assets, ending .html or .htm"))?;
    let size = |value: &Value| {
        let n = value.as_f64()? as f32;
        (n.is_finite() && (SMALLEST_PANEL..=LARGEST_PANEL).contains(&n)).then_some(n)
    };
    let (width, height) = match args.get("size").and_then(Value::as_array).map(Vec::as_slice) {
        Some([w, h]) => (size(w), size(h)),
        _ => (None, None),
    };
    let (Some(width), Some(height)) = (width, height) else {
        return Err(ApiError::bad(format!("`size` is [width, height], each {SMALLEST_PANEL} to {LARGEST_PANEL}")));
    };
    Ok(WebPanel { id: id.to_owned(), title, html: html.to_owned(), width, height })
}

fn is_page(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".html") || lower.ends_with(".htm")
}

/// The host plugin `id`'s pages are served from, as `https://<host>/<path in its assets>`: its own,
/// so no two plugins share what a web view keeps per site, and under `.invalid`, which no name
/// server answers, so a request the app fails to catch reaches nobody. (A web view that can't serve
/// https itself, as WKWebView, uses a scheme of its own with the same host.)
pub fn asset_host(id: &str) -> String {
    format!("{id}.plugin.invalid")
}

/// Where a request a web-view panel's page makes goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    /// Served from its assets: this path in them.
    Asset(String),
    /// Let out to the internet, as the web view makes it.
    Network,
    /// Answered with nothing.
    Blocked,
}

/// Where request `url` from the page of a plugin served at `origin` (`scheme://host`, no slash at the
/// end) goes: its origin's paths to its assets (each a [`safe_path`] once its escapes are read; a
/// query or fragment left out); an https address the domains reach to the internet when `network`
/// holds them (the person let the plugin, and its manifest names them: see [`crate::network`]);
/// anything else nowhere.
pub fn route(origin: &str, network: Option<&[String]>, url: &str) -> Route {
    if let Some(rest) = url.strip_prefix(origin) {
        let Some(path) = rest.strip_prefix('/') else {
            return if rest.is_empty() { Route::Blocked } else { route_out(network, url) };
        };
        let path = path.split(['?', '#']).next().unwrap_or_default();
        return match percent_decoded(path) {
            Some(path) if safe_path(&path) => Route::Asset(path),
            _ => Route::Blocked,
        };
    }
    route_out(network, url)
}

fn route_out(network: Option<&[String]>, url: &str) -> Route {
    let Some(domains) = network else { return Route::Blocked };
    let https = url.get(..8).is_some_and(|s| s.eq_ignore_ascii_case("https://"));
    match crate::network::host_of(url) {
        // (none named lets out nothing: a page's requests are only ever to domains its manifest names)
        Some(host) if https && !domains.is_empty() && crate::network::reaches(domains, &host) => Route::Network,
        _ => Route::Blocked,
    }
}

/// `%xx` escapes read; none if one is cut short, isn't hex, or the bytes aren't UTF-8.
fn percent_decoded(text: &str) -> Option<String> {
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let digit = |b: Option<u8>| char::from(b?).to_digit(16);
            let (high, low) = (digit(bytes.next())?, digit(bytes.next())?);
            out.push(u8::try_from(high * 16 + low).ok()?);
        } else {
            out.push(byte);
        }
    }
    String::from_utf8(out).ok()
}

/// Whether the page of a plugin served at `origin` may go to `url`: only to its own pages (a link or
/// a form elsewhere, `window.open` or a redirect off its origin goes nowhere).
pub fn navigates(origin: &str, url: &str) -> bool {
    url.strip_prefix(origin).is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '?', '#']))
}

/// The content policy every page and script served from its assets carries (as the
/// `Content-Security-Policy` header): its own origin for everything, inline scripts and styles
/// allowed (a page in a package is its own), images, fonts and media also as `data:` and `blob:`;
/// no frames, objects, forms or `<base>`. With `network` (the person let it; the domains its
/// manifest names) it may also fetch from and show images of those domains, over https.
pub fn content_policy(network: Option<&[String]>) -> String {
    let mut out = String::new();
    if let Some(domains) = network {
        for domain in domains.iter().filter(|d| crate::network::valid_domain(d)) {
            out.push_str(" https://");
            out.push_str(domain);
        }
    }
    format!(
        "default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; \
         img-src 'self' data: blob:{out}; font-src 'self' data:; media-src 'self' data: blob:; \
         connect-src 'self'{out}; frame-src 'none'; child-src 'none'; worker-src 'self'; \
         object-src 'none'; form-action 'none'; base-uri 'none'"
    )
}

/// The type a file of its assets is served as, by its extension (`application/octet-stream` for
/// one the app doesn't know).
pub fn mime(path: &str) -> &'static str {
    let extension = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match extension.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "txt" => "text/plain; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "wasm" => "application/wasm",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "mp4" => "video/mp4",
        _ => "application/octet-stream",
    }
}

/// The script each platform runs in the page before its own: `craft.post(data)` sends `data` (any
/// JSON) to the plugin, whichever web view the page is in (Android's `CraftBridge` object, WebKit's
/// `craft` message handler, WebView2's `chrome.webview`); what the plugin posts arrives as a
/// `message` event on `window`.
pub const BRIDGE: &str = r#"(function () {
  if (window.craft) return;
  function send(text) {
    if (window.CraftBridge && window.CraftBridge.post) window.CraftBridge.post(text);
    else if (window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.craft) window.webkit.messageHandlers.craft.postMessage(text);
    else if (window.chrome && window.chrome.webview) window.chrome.webview.postMessage(text);
  }
  Object.defineProperty(window, "craft", {
    value: Object.freeze({ post: function (data) { send(JSON.stringify(data === undefined ? null : data)); } }),
  });
})();"#;

/// The message telling the plugin its page on panel `panel` posted `text` (the JSON the bridge sent;
/// text that isn't JSON arrives as that text), or why not (more than [`MOST_MESSAGE`]).
pub fn web_message(panel: &str, text: &str) -> Result<Value, ApiError> {
    if text.len() > MOST_MESSAGE {
        return Err(ApiError::new("too_big", format!("a page's message is at most {MOST_MESSAGE} bytes")));
    }
    let data = serde_json::from_str::<Value>(text).unwrap_or_else(|_| Value::String(text.to_owned()));
    Ok(json!({ "type": "web", "panel": panel, "data": data }))
}

/// What `ui.web_post` posts: to panel `panel`'s page, `data` as JSON text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebPost {
    pub panel: String,
    pub data: String,
}

/// `ui.web_post { panel, data }` checked: a panel named, `data` any JSON (null if left out) of at
/// most [`MOST_MESSAGE`] bytes.
pub fn read_post(args: &Value) -> Result<WebPost, ApiError> {
    let panel = args.get("panel").and_then(Value::as_str).filter(|p| !p.is_empty() && p.len() <= 64);
    let panel = panel.ok_or_else(|| ApiError::bad("`panel` names the web panel it posts to"))?;
    let data = args.get("data").cloned().unwrap_or(Value::Null).to_string();
    if data.len() > MOST_MESSAGE {
        return Err(ApiError::new("too_big", format!("a post is at most {MOST_MESSAGE} bytes")));
    }
    Ok(WebPost { panel: panel.to_owned(), data })
}

/// The script that hands the page `data` (JSON text, as [`WebPost::data`]) as a `message` event.
/// The two line breaks JSON allows in strings but older scripts don't are escaped.
pub fn deliver_script(data: &str) -> String {
    let data = data.replace('\u{2028}', "\\u2028").replace('\u{2029}', "\\u2029");
    format!("window.dispatchEvent(new MessageEvent(\"message\", {{ data: {data} }}));")
}

/// One web-view panel's posts to its page: handed over as they come once the page has loaded, kept
/// until then (at most [`MOST_WAITING`], the oldest going first).
#[derive(Debug, Default)]
pub struct Posts {
    loaded: bool,
    waiting: VecDeque<String>,
}

impl Posts {
    /// The plugin posted `data`: it, to hand the page now, or none while the page hasn't loaded.
    pub fn post(&mut self, data: String) -> Option<String> {
        if self.loaded {
            return Some(data);
        }
        if self.waiting.len() == MOST_WAITING {
            self.waiting.pop_front();
        }
        self.waiting.push_back(data);
        None
    }

    /// The page loaded: what waited for it, in order.
    pub fn loaded(&mut self) -> Vec<String> {
        self.loaded = true;
        self.waiting.drain(..).collect()
    }

    /// The page is loading again (reloaded, or went to another of its pages): posts wait for it.
    pub fn loading(&mut self) {
        self.loaded = false;
    }
}

#[cfg(test)]
mod tests;
