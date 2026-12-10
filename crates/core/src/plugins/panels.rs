//! Drawn and web-view panels (`docs/plugins.md`, Panels): a panel a plugin draws itself
//! (`ui.draw_panel`; the shared host's [`craft_plugin_host::draw`]), painted by each interface with
//! its own painter from records ([`DrawnOp`]) with touches told back, and a panel of the plugin's own
//! page (`ui.web_panel`; [`craft_plugin_host::web`]) in the platform's web view, every request it
//! makes answered here, messages both ways. Either shows in place of a panel of rows.

use craft_plugin_host::{draw, web};
use serde_json::{Value, json};

use super::Plugins;
use super::api::{Answer, ApiError, text};
use super::host::{DrawnState, HostState, WebState};

// ---- the methods

fn mark(state: &HostState) {
    state.shared.mark_dirty();
}

/// `ui.draw_panel { id, title?, size }`: a panel it draws itself shown (in place of any panel it
/// showed), asked for its picture with a `draw` message. Shown again with the same id, it keeps its
/// picture until it draws anew.
pub(crate) fn ui_draw_panel(state: &HostState, args: &Value) -> Answer {
    let asked = draw::read_panel(args)?;
    let message = {
        let mut registry = state.shared.registry();
        registry.panel = None;
        registry.web = None;
        let drawn = match registry.drawn.take() {
            Some(mut was) if was.asked.id == asked.id => {
                (was.width, was.height) = (asked.width, asked.height);
                was.asked = asked;
                was
            }
            _ => DrawnState::new(asked),
        };
        registry.drawn.insert(drawn).ask()
    };
    if let Some(message) = message {
        state.shared.post(message);
    }
    if let Some(plugins) = state.shared.plugins.upgrade() {
        plugins.claim_panel(&state.shared);
    }
    mark(state);
    Ok(json!({ "shown": true }))
}

/// `ui.draw { panel, ops }`, on a `draw` message for that panel: its picture, shown once it holds
/// up (else the last good one stays, and the error says what doesn't). One answers each `draw`.
pub(crate) fn ui_draw(state: &HostState, args: &Value) -> Answer {
    let panel = text(args, "panel")?;
    let (next, problem) = {
        let mut registry = state.shared.registry();
        let drawn = registry.drawn.as_mut().filter(|d| d.asked.id == panel);
        let drawn = drawn.ok_or_else(|| ApiError::not_found(format!("no drawn panel `{panel}` shows")))?;
        if !drawn.on_draw || drawn.drew {
            return Err(ApiError::bad("`ui.draw` answers a `draw` message for its panel, once"));
        }
        drawn.drew = true;
        let next = drawn.drawing.answered(Some(args)).then(|| drawn.message());
        (next, drawn.drawing.problem().is_some())
    };
    if let Some(next) = next {
        state.shared.post(next);
    }
    mark(state);
    if problem {
        // (read again for its error: only when it doesn't hold up)
        draw::read(args)?;
    }
    Ok(json!({}))
}

/// `ui.redraw { panel }`: a new `draw` asked for (its picture changed).
pub(crate) fn ui_redraw(state: &HostState, args: &Value) -> Answer {
    let panel = text(args, "panel")?;
    let message = {
        let mut registry = state.shared.registry();
        let drawn = registry.drawn.as_mut().filter(|d| d.asked.id == panel);
        drawn.ok_or_else(|| ApiError::not_found(format!("no drawn panel `{panel}` shows")))?.ask()
    };
    if let Some(message) = message {
        state.shared.post(message);
    }
    Ok(json!({}))
}

/// `ui.web_panel { id, title?, html, size }`: a panel of its own page shown in the platform's web
/// view (in place of any panel it showed), the page a file in its assets. Shown again with the same
/// id, its page keeps what it was posted.
pub(crate) fn ui_web_panel(state: &HostState, args: &Value) -> Answer {
    let asked = web::read_panel(args)?;
    let shared = &state.shared;
    let store = shared.store.as_deref().ok_or_else(|| ApiError::unsupported("no plugin folder"))?;
    if super::package::read_asset(store, &shared.id, &shared.version, &asked.html).is_none() {
        return Err(ApiError::not_found(format!("its assets hold no page `{}`", asked.html)));
    }
    {
        let mut registry = shared.registry();
        registry.panel = None;
        registry.drawn = None;
        match registry.web.as_mut() {
            Some(was) if was.asked.id == asked.id => was.asked = asked,
            _ => registry.web = Some(WebState::new(asked)),
        }
    }
    if let Some(plugins) = shared.plugins.upgrade() {
        plugins.claim_panel(shared);
    }
    mark(state);
    Ok(json!({ "shown": true }))
}

/// `ui.web_post { panel, data }`: `data` handed to its page as a `message` event, once it has
/// loaded.
pub(crate) fn ui_web_post(state: &HostState, args: &Value) -> Answer {
    let post = web::read_post(args)?;
    let ready = {
        let mut registry = state.shared.registry();
        let shown = registry.web.as_mut().filter(|w| w.asked.id == post.panel);
        let shown = shown.ok_or_else(|| ApiError::not_found(format!("no web panel `{}` shows", post.panel)))?;
        shown.post(post.data)
    };
    if ready {
        // (the interface takes it as it is woken)
        mark(state);
    }
    Ok(json!({}))
}

// ---- drawn panels as the interfaces paint them

/// A rectangle on a drawn panel: its top left, width and height, in points.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct DrawnRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Where text sits about its point: starting there, centred on it, or ending there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum DrawnAlign {
    Start,
    Middle,
    End,
}

/// One thing a drawn panel's picture draws, in order. Colours are 0xRRGGBBAA; sizes in points.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum DrawnOp {
    /// A rectangle, its corners rounded by `radius` (0: square), filled, outlined `width` wide, or
    /// both (fill first).
    Rect { rect: DrawnRect, radius: f32, fill: Option<u32>, stroke: Option<u32>, width: f32 },
    /// A line `width` wide, its ends square.
    Line { x1: f32, y1: f32, x2: f32, y2: f32, colour: u32, width: f32 },
    /// Straight lines through `points` (x then y of each), closed back to the first if `closed`;
    /// filled, outlined `width` wide, or both (fill first).
    Path { points: Vec<f32>, closed: bool, fill: Option<u32>, stroke: Option<u32>, width: f32 },
    /// `text` on its baseline at (`x`, `y`), `size` points high, placed about it by `align`.
    Text { x: f32, y: f32, text: String, size: f32, colour: u32, align: DrawnAlign },
    /// One of the plugin's assets ([`Plugins::drawn_panel_image`]: a picture file) drawn into
    /// `rect`, stretched to it.
    Image { asset: String, rect: DrawnRect },
    /// What follows drawn only inside `rect` (none: the whole panel again), until the next clip.
    Clip { rect: Option<DrawnRect> },
}

/// A drawn panel a plugin shows, as the interface paints it: under a bar with its title and Done,
/// where a panel of rows shows, `width` by `height` points.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct DrawnPanel {
    /// The plugin whose it is: the images its picture draws are this plugin's.
    pub plugin: String,
    pub id: String,
    /// Its title; empty for none.
    pub title: String,
    pub width: f32,
    pub height: f32,
    /// Its picture: the last good one the plugin drew (none before its first; the panel shows
    /// empty until then).
    pub ops: Vec<DrawnOp>,
}

/// What a touch on a drawn panel does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum DrawnPointer {
    Down,
    Move,
    Up,
    /// The touch went to something else (a gesture took it, the panel closed).
    Cancel,
}

fn rect(r: draw::Rect) -> DrawnRect {
    DrawnRect { x: r.x, y: r.y, width: r.width, height: r.height }
}

fn op(op: &draw::Op) -> DrawnOp {
    match op {
        draw::Op::Rect { rect: r, radius, paint } => DrawnOp::Rect {
            rect: rect(*r),
            radius: *radius,
            fill: paint.fill.map(|c| c.0),
            stroke: paint.stroke.map(|c| c.0),
            width: paint.width,
        },
        draw::Op::Line { from, to, colour, width } => {
            DrawnOp::Line { x1: from[0], y1: from[1], x2: to[0], y2: to[1], colour: colour.0, width: *width }
        }
        draw::Op::Path { points, closed, paint } => DrawnOp::Path {
            points: points.iter().flatten().copied().collect(),
            closed: *closed,
            fill: paint.fill.map(|c| c.0),
            stroke: paint.stroke.map(|c| c.0),
            width: paint.width,
        },
        draw::Op::Text { at, text, size, colour, align } => DrawnOp::Text {
            x: at[0],
            y: at[1],
            text: text.clone(),
            size: *size,
            colour: colour.0,
            align: match align {
                draw::Align::Start => DrawnAlign::Start,
                draw::Align::Middle => DrawnAlign::Middle,
                draw::Align::End => DrawnAlign::End,
            },
        },
        draw::Op::Image { asset, rect: r } => DrawnOp::Image { asset: asset.clone(), rect: rect(*r) },
        draw::Op::Clip(r) => DrawnOp::Clip { rect: r.map(rect) },
    }
}

// ---- web panels as the interfaces show them

/// A web-view panel a plugin shows, as the interface shows it: under a bar with its title and
/// Done, where a panel of rows shows, `width` by `height` points, its page loaded from `page_url`.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct WebPanel {
    /// The plugin whose it is.
    pub plugin: String,
    pub id: String,
    /// Its title; empty for none.
    pub title: String,
    pub width: f32,
    pub height: f32,
    /// The host its pages are served from (its own, under `.invalid`).
    pub origin_host: String,
    /// Its page, a path in the plugin's assets.
    pub page: String,
    /// Its page's address: `https://<origin_host>/<page>`, escaped.
    pub page_url: String,
    /// The content policy its page carries now (the network as the person lets it).
    pub policy: String,
    /// The script to run in the page before its own (`craft.post`).
    pub bridge: String,
}

/// How the interface answers a request the panel's page makes.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum WebAnswer {
    /// One of its assets: these bytes, of this type (`Content-Type`), with this content policy
    /// (`Content-Security-Policy`).
    Asset { bytes: Vec<u8>, mime: String, policy: String },
    /// A path of its origin its assets don't hold: answered "not found", empty.
    Missing,
    /// Let out to the internet: the web view makes it itself.
    Network,
    /// Answered "forbidden", empty: a request it may not make.
    Blocked,
}

/// `path` as a URL's path: anything but letters, digits, `-._~/` escaped.
fn escaped(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'/') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The plugin whose web panel shows, as its requests are answered.
struct Shown {
    host: std::sync::Arc<super::host::HostShared>,
    /// The host its pages are served from.
    origin_host: String,
    /// The domains its page may reach: none until the person let it use the network, then those
    /// its manifest names.
    network: Option<Vec<String>>,
}

impl Plugins {
    /// The plugin whose panel shows, if one does.
    fn panel_host(&self) -> Option<std::sync::Arc<super::host::HostShared>> {
        super::lock(&self.panel).clone()
    }

    /// The plugin whose web panel shows, if one does.
    fn web_shown(&self) -> Option<Shown> {
        let host = self.panel_host()?;
        host.registry().web.as_ref()?;
        let network = if self.network_allowed(&host.id) { self.network_of(&host.id).map(|(_, d)| d) } else { None };
        let origin_host = web::asset_host(&host.id);
        Some(Shown { host, origin_host, network })
    }
}

#[uniffi::export]
impl Plugins {
    /// The drawn panel a plugin shows (`ui.draw_panel`), if one does. Read again as the app is
    /// woken: a new picture, a new size or title.
    pub fn drawn_panel(&self) -> Option<DrawnPanel> {
        let host = self.panel_host()?;
        let registry = host.registry();
        let drawn = registry.drawn.as_ref()?;
        let ops = drawn.drawing.picture().map(|picture| picture.iter().map(op).collect()).unwrap_or_default();
        Some(DrawnPanel {
            plugin: host.id.clone(),
            id: drawn.asked.id.clone(),
            title: drawn.asked.title.clone().unwrap_or_default(),
            width: drawn.width,
            height: drawn.height,
            ops,
        })
    }

    /// A touch on the drawn panel showing, at (`x`, `y`) in its points from its top left, with the
    /// pen's `pressure` (0 to 1) if it has one: told to its plugin as a `pointer` message (moves
    /// waiting folded into the latest). False if no drawn panel shows.
    pub fn drawn_panel_pointer(&self, pointer: DrawnPointer, x: f32, y: f32, pressure: Option<f32>) -> bool {
        let Some(host) = self.panel_host() else { return false };
        let Some(id) = host.registry().drawn.as_ref().map(|d| d.asked.id.clone()) else { return false };
        if !(x.is_finite() && y.is_finite()) {
            return false;
        }
        let kind = match pointer {
            DrawnPointer::Down => draw::Pointer::Down,
            DrawnPointer::Move => draw::Pointer::Move,
            DrawnPointer::Up => draw::Pointer::Up,
            DrawnPointer::Cancel => draw::Pointer::Cancel,
        };
        let message = draw::pointer_message(&id, kind, [x, y], pressure);
        if pointer == DrawnPointer::Move {
            host.post_move(message);
        } else {
            host.post(message);
        }
        true
    }

    /// The size the interface shows the drawn panel at, in points (kept within the sizes a drawn
    /// panel may be): a new one asks its plugin for a picture at it.
    pub fn drawn_panel_size(&self, width: f32, height: f32) {
        let Some(host) = self.panel_host() else { return };
        if !(width.is_finite() && height.is_finite()) {
            return;
        }
        let (width, height) = (
            width.clamp(draw::SMALLEST_PANEL, draw::LARGEST_PANEL),
            height.clamp(draw::SMALLEST_PANEL, draw::LARGEST_PANEL),
        );
        let message = {
            let mut registry = host.registry();
            let Some(drawn) = registry.drawn.as_mut() else { return };
            if (drawn.width - width).abs() < 0.5 && (drawn.height - height).abs() < 0.5 {
                return;
            }
            (drawn.width, drawn.height) = (width, height);
            drawn.ask()
        };
        if let Some(message) = message {
            host.post(message);
        }
    }

    /// One of the assets of the plugin whose drawn panel shows (an image its picture draws), as its
    /// package holds it, for the interface to decode once and keep by its path; none if it has no
    /// such asset or no drawn panel shows.
    pub fn drawn_panel_image(&self, asset: String) -> Option<Vec<u8>> {
        let host = self.panel_host()?;
        host.registry().drawn.as_ref()?;
        let store = host.store.as_deref()?;
        super::package::read_asset(store, &host.id, &host.version, &asset)
    }

    /// The web-view panel a plugin shows (`ui.web_panel`), if one does. Read again as the app is
    /// woken: a new page, size or title, or the network let.
    pub fn web_panel(&self) -> Option<WebPanel> {
        let Shown { host, origin_host, network } = self.web_shown()?;
        let registry = host.registry();
        let asked = &registry.web.as_ref()?.asked;
        Some(WebPanel {
            plugin: host.id.clone(),
            id: asked.id.clone(),
            title: asked.title.clone().unwrap_or_default(),
            width: asked.width,
            height: asked.height,
            page_url: format!("https://{origin_host}/{}", escaped(&asked.html)),
            origin_host,
            page: asked.html.clone(),
            policy: web::content_policy(network.as_deref()),
            bridge: web::BRIDGE.to_owned(),
        })
    }

    /// How to answer request `url` the web panel's page makes (every one, the page itself first):
    /// one of its assets, the internet (only https to the domains its manifest names, once the
    /// person let it), or nothing. Blocked if no web panel shows.
    pub fn web_panel_request(&self, url: String) -> WebAnswer {
        let Some(Shown { host, origin_host, network }) = self.web_shown() else { return WebAnswer::Blocked };
        match web::route(&format!("https://{origin_host}"), network.as_deref(), &url) {
            web::Route::Asset(path) => {
                let read =
                    host.store.as_deref().and_then(|s| super::package::read_asset(s, &host.id, &host.version, &path));
                match read {
                    Some(bytes) => WebAnswer::Asset {
                        bytes,
                        mime: web::mime(&path).to_owned(),
                        policy: web::content_policy(network.as_deref()),
                    },
                    None => WebAnswer::Missing,
                }
            }
            web::Route::Network => WebAnswer::Network,
            web::Route::Blocked => WebAnswer::Blocked,
        }
    }

    /// Whether the web panel's page may go to `url` (a link, a form, a redirect, a new window): only
    /// to its own pages. False if no web panel shows.
    pub fn web_panel_navigates(&self, url: String) -> bool {
        let Some(shown) = self.web_shown() else { return false };
        web::navigates(&format!("https://{}", shown.origin_host), &url)
    }

    /// The web panel's page started loading (or loading again): what its plugin posts waits for it.
    pub fn web_panel_loading(&self) {
        let Some(host) = self.panel_host() else { return };
        if let Some(shown) = host.registry().web.as_mut() {
            shown.loading();
        }
    }

    /// The web panel's page loaded: the scripts that hand it what its plugin posted meanwhile, in
    /// order, to run in it now.
    pub fn web_panel_loaded(&self) -> Vec<String> {
        let Some(host) = self.panel_host() else { return Vec::new() };
        let mut registry = host.registry();
        let Some(shown) = registry.web.as_mut() else { return Vec::new() };
        shown.posts.loaded().iter().map(|data| web::deliver_script(data)).collect()
    }

    /// What the plugin posted to its loaded page since this was last read, as scripts to run in it,
    /// in order (read as the app is woken).
    pub fn take_web_scripts(&self) -> Vec<String> {
        let Some(host) = self.panel_host() else { return Vec::new() };
        let mut registry = host.registry();
        let Some(shown) = registry.web.as_mut() else { return Vec::new() };
        shown.ready.drain(..).map(|data| web::deliver_script(&data)).collect()
    }

    /// The web panel's page posted `text` (`craft.post`): told to its plugin as a `web` message.
    /// False if no web panel shows or it is too big.
    pub fn web_panel_message(&self, text: String) -> bool {
        let Some(host) = self.panel_host() else { return false };
        let Some(panel) = host.registry().web.as_ref().map(|w| w.asked.id.clone()) else { return false };
        let Ok(message) = web::web_message(&panel, &text) else { return false };
        host.post(message);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_s_path_is_escaped() {
        assert_eq!(escaped("ui/panel one.html"), "ui/panel%20one.html");
        assert_eq!(escaped("ä.html"), "%C3%A4.html");
    }
}
