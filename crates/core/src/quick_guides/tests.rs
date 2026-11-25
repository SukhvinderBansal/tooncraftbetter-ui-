use super::*;
use crate::{SettingsButton, SettingsControl, SettingsOutcome};

#[test]
fn each_guide_shows_once_and_a_second_due_meanwhile_is_lost() {
    let mut g = Guides::default();
    assert!(g.offer(QuickGuide::Editor, 1.0));
    assert_eq!(g.shown, 1);
    // its bit is kept even while it shows: it won't come again
    g.showing = None;
    assert!(!g.offer(QuickGuide::Editor, 2.0));
    // the first effect a Parallax: its card, then the effects' is lost with its bit set
    assert!(g.offer(QuickGuide::Parallax, 3.0));
    assert!(!g.offer(QuickGuide::Effects, 3.0));
    assert_eq!((g.shown, g.showing.map(|s| s.guide)), (1 | 8 | 2, Some(QuickGuide::Parallax)));
    // the IK loop's has no bit: it shows whenever asked (when nothing else shows)
    g.showing = None;
    assert!(g.offer(QuickGuide::IkLoop, 4.0));
    assert!(!g.offer(QuickGuide::PixelLayer, 5.0) && g.shown & 4 == 4);
}

#[test]
fn the_card_is_laid_out_as_measured() {
    let s = Showing { guide: QuickGuide::Effects, page: 1, since: 0.0 };
    // portrait 744 × 1133: the card x 63–681, y 319.5–813.5
    let v = guide_view(s, 744.0, 1133.0, 0.0, false);
    assert_eq!(v.card, Bounds { x: 63.0, y: 319.5, width: 618.0, height: 494.0 });
    assert_eq!((v.radius, v.fill, v.dim), (10.0, 0x191919, 0.48));
    assert_eq!(v.caption_box, Bounds { x: 92.0, y: 341.5, width: 500.0, height: 18.0 });
    assert_eq!(v.title_box, Bounds { x: 92.0, y: 359.5, width: 500.0, height: 48.0 });
    assert_eq!(v.text_box, Bounds { x: 92.0, y: 419.5, width: 560.0, height: 75.0 });
    // the buttons 100 × 30, 29 in and 17 up; the dots 11 across, 18 apart, on the buttons' middle
    assert_eq!(v.skip, Some(Bounds { x: 92.0, y: 766.5, width: 100.0, height: 30.0 }));
    assert_eq!(v.next, Bounds { x: 552.0, y: 766.5, width: 100.0, height: 30.0 });
    assert_eq!((v.next_label.as_str(), v.page), ("Done", 1));
    assert_eq!(v.dots.len(), 2);
    assert_eq!(v.dots[0], Bounds { x: 357.5, y: 776.0, width: 11.0, height: 11.0 });
    assert_eq!(v.dots[1].x - v.dots[0].x, 18.0);
    // the picture 400 × 300 on the card's middle
    assert_eq!(v.picture, Bounds { x: 172.0, y: 416.5, width: 400.0, height: 300.0 });
    // the body and buttons: the foreground at 70 % and 90 % over the card (#AFAFAF, #D9D9D9 measured)
    assert_eq!((v.text_colour, v.button_colour), (0xAEAEAE, 0xD9D9D9), "measured #AFAFAF and #D9D9D9");
    // a wide picture is shrunk to 0.9 of the card; a one-page guide has no Skip and no dots
    let p = guide_view(Showing { guide: QuickGuide::Parallax, page: 0, since: 0.0 }, 1133.0, 744.0, 0.0, false);
    assert!((p.picture_scale - 556.2 / 560.0).abs() < 1e-5);
    assert_eq!((p.skip, p.dots.len(), p.next_label.as_str()), (None, 0, "Done"));
    let first = guide_view(Showing { guide: QuickGuide::Editor, page: 0, since: 0.0 }, 744.0, 1133.0, 0.0, false);
    assert_eq!(
        (first.caption.as_str(), first.title.as_str(), first.next_label.as_str()),
        ("Overview", "Tools", "Next")
    );
    // the light theme's card
    assert_eq!(guide_view(s, 744.0, 1133.0, 0.0, true).fill, 0xBEBEBE);
}

#[test]
fn the_pictures_move_with_their_clocks() {
    let th = chrome::theme_of(false);
    // the effects' picture: the FX highlight on for the first half of its 4 s, off for the second
    let lit = |t: f32| {
        picture(QuickGuide::Effects, 0, t, th)
            .iter()
            .any(|s| matches!(s, GuideShape::Rect { x, alpha, .. } if *x == 120.0 && *alpha == 1.0))
    };
    assert!(lit(0.5) && !lit(2.5) && lit(4.5));
    // the pixel layer's scribble slides by (−80, −30) between 0.5 and 1.5 s
    let first_x = |t: f32| {
        picture(QuickGuide::PixelLayer, 0, t, th)
            .iter()
            .find_map(|s| match s {
                GuideShape::Line { points, width, .. } if *width == 7.0 => points.first().copied(),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(first_x(0.2), 130.0);
    assert!((first_x(2.0) - 50.0).abs() < 1e-4);
    // the parallax rows come one by one in its first 5 s, then the camera pans
    let rows = |t: f32| {
        picture(QuickGuide::Parallax, 0, t, th).iter().filter(|s| matches!(s, GuideShape::Skyline { .. })).count()
    };
    assert_eq!((rows(0.1), rows(2.6), rows(4.9), rows(7.0)), (1, 5, 8, 8));
    let label = |t: f32| {
        picture(QuickGuide::Parallax, 0, t, th).iter().find_map(|s| match s {
            GuideShape::Label { text, .. } => Some(text.clone()),
            _ => None,
        })
    };
    assert_eq!(label(0.1).as_deref(), Some("Depth: 88%"));
    assert_eq!(label(4.9).as_deref(), Some("Depth: 0%"));
    assert_eq!(label(7.0), None);
}

#[test]
fn the_session_shows_them_once_kept_with_the_settings_until_reset() {
    let dir = std::env::temp_dir().join(format!("tooncraft-guides-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let s = Session::with_canvas(64, 64, 24);
    s.set_settings_folder(dir.to_string_lossy().into_owned());
    s.editor_shown();
    let v = s.quick_guide(744.0, 1133.0).expect("the editor's guide");
    assert_eq!((v.guide, v.page), (QuickGuide::Editor, 0));
    s.quick_guide_next();
    assert_eq!(s.quick_guide(744.0, 1133.0).unwrap().page, 1);
    s.quick_guide_page(2);
    assert_eq!(s.quick_guide(744.0, 1133.0).unwrap().next_label, "Done");
    s.quick_guide_next();
    assert!(s.quick_guide(744.0, 1133.0).is_none());
    // the next run doesn't show it again
    let again = Session::with_canvas(64, 64, 24);
    again.set_settings_folder(dir.to_string_lossy().into_owned());
    again.editor_shown();
    assert!(again.quick_guide(744.0, 1133.0).is_none());
    // the first effect: the effects' guide; Skip closes it
    assert!(again.add_effect(false, tooncraft_engine::effects::GAUSSIAN_BLUR));
    assert_eq!(again.quick_guide(744.0, 1133.0).map(|v| v.guide), Some(QuickGuide::Effects));
    again.quick_guide_skip();
    assert!(again.add_effect(false, tooncraft_engine::effects::GAUSSIAN_BLUR));
    assert!(again.quick_guide(744.0, 1133.0).is_none());
    // the first Parallax still has its own
    assert!(again.add_effect(false, tooncraft_engine::effects::PARALLAX));
    assert_eq!(again.quick_guide(744.0, 1133.0).map(|v| v.guide), Some(QuickGuide::Parallax));
    again.quick_guide_skip();
    // Reset All Quick Guides: a title alone for a second, and they come back
    let reset = again.settings_button(SettingsControl::Button { button: SettingsButton::ResetQuickGuides });
    assert_eq!(
        reset,
        SettingsOutcome::Notice { title: "Reset All Quick Guides".into(), message: String::new(), seconds: 1.0 }
    );
    again.editor_shown();
    assert_eq!(again.quick_guide(744.0, 1133.0).map(|v| v.guide), Some(QuickGuide::Editor));
    // the IK loop's shows when asked, again and again
    again.quick_guide_skip();
    again.show_quick_guide(QuickGuide::IkLoop);
    assert_eq!(again.quick_guide(744.0, 1133.0).map(|v| v.guide), Some(QuickGuide::IkLoop));
    let _ = std::fs::remove_dir_all(&dir);
}
