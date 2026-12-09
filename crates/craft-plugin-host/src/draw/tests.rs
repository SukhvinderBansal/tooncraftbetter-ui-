//! Drawn panels: a display list checked into ops, the panel asked for, touches told, and one draw
//! out at a time.

use super::*;

fn ops(list: Value) -> Result<Vec<Op>, ApiError> {
    read(&json!({ "ops": list }))
}

fn why(list: Value) -> String {
    ops(list).err().map(|e| e.message).unwrap_or_default()
}

#[test]
fn a_display_list_reads_into_the_ops_the_app_paints() {
    let read = ops(json!([
        { "op": "rect", "rect": [0, 0, 200, 100], "fill": "#202020" },
        { "op": "round_rect", "rect": [10, 10, 80, 30], "radius": 6, "stroke": "#ffffff80" },
        { "op": "line", "from": [0, 50], "to": [200, 50.5], "stroke": "#FF3B30", "width": 2 },
        { "op": "path", "points": [[0, 0], [10, 20], [30, 5]], "closed": true, "fill": "#34c75940", "stroke": "#000000" },
        { "op": "text", "at": [10, 90], "text": "Hello", "align": "middle" },
        { "op": "image", "asset": "icons/knob.png", "rect": [150, 10, 40, 40] },
        { "op": "clip", "rect": [0, 0, 100, 100] },
        { "op": "sparkle", "anything": true },
        { "op": "unclip" },
    ]))
    .unwrap();
    let opaque = |rgb: u32| Some(Colour((rgb << 8) | 0xff));
    let r = |x, y, width, height| Rect { x, y, width, height };
    assert_eq!(
        read,
        [
            Op::Rect {
                rect: r(0.0, 0.0, 200.0, 100.0),
                radius: 0.0,
                paint: Paint { fill: opaque(0x202020), stroke: None, width: 1.0 }
            },
            Op::Rect {
                rect: r(10.0, 10.0, 80.0, 30.0),
                radius: 6.0,
                paint: Paint { fill: None, stroke: Some(Colour(0xffff_ff80)), width: 1.0 },
            },
            Op::Line { from: [0.0, 50.0], to: [200.0, 50.5], colour: Colour(0xff3b_30ff), width: 2.0 },
            Op::Path {
                points: vec![[0.0, 0.0], [10.0, 20.0], [30.0, 5.0]],
                closed: true,
                paint: Paint { fill: Some(Colour(0x34c7_5940)), stroke: opaque(0), width: 1.0 },
            },
            Op::Text {
                at: [10.0, 90.0],
                text: "Hello".into(),
                size: 13.0,
                colour: Colour(0xffff_ffff),
                align: Align::Middle
            },
            Op::Image { asset: "icons/knob.png".into(), rect: r(150.0, 10.0, 40.0, 40.0) },
            Op::Clip(Some(r(0.0, 0.0, 100.0, 100.0))),
            Op::Clip(None),
        ],
        "an op of a newer app passed over"
    );
    assert_eq!(ops(json!([])).unwrap(), []);
}

#[test]
fn an_op_that_doesn_t_hold_up_refuses_the_picture_and_says_which() {
    assert_eq!(read(&json!({})).err().map(|e| e.code), Some("bad_arguments"));
    assert!(why(json!([{ "rect": [0, 0, 1, 1] }])).starts_with("ops[0]: `op`"));
    let cases = [
        (json!({ "op": "rect", "rect": [0, 0, 1, 1] }), "`fill`, a `stroke`"),
        (json!({ "op": "rect", "rect": [0, 0, -1, 1], "fill": "#000000" }), "`rect`"),
        (json!({ "op": "rect", "rect": [0, 0, 1], "fill": "#000000" }), "`rect`"),
        (json!({ "op": "rect", "rect": [0, 0, 1e9, 1], "fill": "#000000" }), "`rect`"),
        (json!({ "op": "rect", "rect": [0, 0, 1, 1], "fill": "red" }), "`fill` is a colour"),
        (json!({ "op": "rect", "rect": [0, 0, 1, 1], "fill": "#12345" }), "`fill` is a colour"),
        (json!({ "op": "rect", "rect": [0, 0, 1, 1], "fill": "#+12345" }), "`fill` is a colour"),
        (json!({ "op": "round_rect", "rect": [0, 0, 1, 1], "fill": "#000000" }), "`radius`"),
        (json!({ "op": "round_rect", "rect": [0, 0, 1, 1], "radius": -1, "fill": "#000000" }), "`radius`"),
        (json!({ "op": "line", "from": [0, 0], "to": [1, 1] }), "`stroke`"),
        (json!({ "op": "line", "from": [0, 0], "to": [1, 1], "stroke": "#000000", "width": 0 }), "`width`"),
        (json!({ "op": "line", "from": [0, 0], "to": [1, 1], "stroke": "#000000", "width": 101 }), "`width`"),
        (json!({ "op": "line", "from": [0, "a"], "to": [1, 1], "stroke": "#000000" }), "`from`"),
        (json!({ "op": "path", "points": [[0, 0]], "fill": "#000000" }), "two points"),
        (json!({ "op": "path", "points": [[0, 0], [1]], "fill": "#000000" }), "each of `points`"),
        (json!({ "op": "text", "at": [0, 0], "text": "a\u{0}b" }), "control"),
        (json!({ "op": "text", "at": [0, 0], "text": "a", "size": 0.5 }), "`size`"),
        (json!({ "op": "text", "at": [0, 0], "text": "a", "align": "left" }), "`align`"),
        (json!({ "op": "image", "asset": "../plugin.wasm", "rect": [0, 0, 1, 1] }), "`asset`"),
        (json!({ "op": "image", "asset": "/etc/passwd", "rect": [0, 0, 1, 1] }), "`asset`"),
        (json!({ "op": "clip" }), "`rect`"),
    ];
    for (op, says) in cases {
        let message = why(json!([{ "op": "unclip" }, op.clone()]));
        assert!(message.starts_with("ops[1]: ") && message.contains(says), "{op}: {message}");
    }
}

#[test]
fn a_picture_is_kept_within_its_limits() {
    let many: Vec<Value> = (0..=MOST_OPS).map(|_| json!({ "op": "unclip" })).collect();
    assert_eq!(ops(json!(many)).err().map(|e| e.code), Some("too_big"));
    let line: Vec<Value> = (0..MOST_POINTS / 2 + 1).map(|i| json!([i % 100, 0])).collect();
    let path = json!({ "op": "path", "points": line, "stroke": "#000000" });
    assert!(ops(json!([path.clone()])).is_ok());
    assert_eq!(ops(json!([path.clone(), path])).err().map(|e| e.code), Some("too_big"));
    let words = "w".repeat(MOST_TEXT / 2 + 1);
    let text = json!({ "op": "text", "at": [0, 0], "text": words });
    assert!(ops(json!([text.clone()])).is_ok());
    assert_eq!(ops(json!([text.clone(), text])).err().map(|e| e.code), Some("too_big"));
}

#[test]
fn a_drawn_panel_is_asked_for_by_id_and_size_and_touches_come_back_in_its_points() {
    let panel = read_panel(&json!({ "id": "curve", "title": "Curve", "size": [320, 200.5] })).unwrap();
    assert_eq!(panel, DrawPanel { id: "curve".into(), title: Some("Curve".into()), width: 320.0, height: 200.5 });
    assert_eq!(read_panel(&json!({ "id": "b-c_1", "size": [40, 2000] })).unwrap().title, None);
    for bad in [
        json!({ "size": [100, 100] }),
        json!({ "id": "a b", "size": [100, 100] }),
        json!({ "id": "Curve", "size": [100, 100] }),
        json!({ "id": "x".repeat(65), "size": [100, 100] }),
        json!({ "id": "a", "size": [39, 100] }),
        json!({ "id": "a", "size": [100, 2001] }),
        json!({ "id": "a", "size": [100] }),
        json!({ "id": "a", "title": "t\u{202e}", "size": [100, 100] }),
        json!({ "id": "a", "title": 3, "size": [100, 100] }),
    ] {
        assert_eq!(read_panel(&bad).err().map(|e| e.code), Some("bad_arguments"), "{bad}");
    }
    assert_eq!(
        draw_message("curve", 320.0, 200.0),
        json!({ "type": "draw", "panel": "curve", "width": 320.0, "height": 200.0 })
    );
    assert_eq!(
        pointer_message("curve", Pointer::Down, [10.0, 20.5], Some(1.5)),
        json!({ "type": "pointer", "panel": "curve", "pointer": "down", "x": 10.0, "y": 20.5, "pressure": 1.0 })
    );
    assert_eq!(
        pointer_message("curve", Pointer::Cancel, [0.0, 0.0], Some(f32::NAN)),
        json!({ "type": "pointer", "panel": "curve", "pointer": "cancel", "x": 0.0, "y": 0.0 })
    );
}

#[test]
fn one_draw_is_out_at_a_time_and_the_last_good_picture_stays() {
    let mut drawing = Drawing::default();
    assert_eq!(drawing.picture(), None);
    assert!(drawing.ask(), "the first goes at once");
    assert!(!drawing.ask() && !drawing.ask(), "asks while it's out wait");
    let good = json!({ "ops": [{ "op": "unclip" }] });
    assert!(drawing.answered(Some(&good)), "one more follows, for all the asks while it was out");
    assert_eq!(drawing.picture().as_deref().map(Vec::len), Some(1));
    assert!(!drawing.answered(Some(&json!({ "ops": 3 }))), "nothing more was asked");
    assert_eq!(drawing.picture().as_deref().map(Vec::len), Some(1), "the last good one stays");
    assert_eq!(drawing.problem(), Some("`ops` is a list"));
    assert!(drawing.ask());
    assert!(!drawing.answered(None));
    assert_eq!(drawing.problem(), Some("it didn't answer"));
    assert!(drawing.ask());
    assert!(!drawing.answered(Some(&json!({ "ops": [] }))));
    assert_eq!((drawing.picture().as_deref().map(Vec::len), drawing.problem()), (Some(0), None));
}
