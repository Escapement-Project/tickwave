//! The rows and their order, the View menu, and the keys and the wheel over the plot.

use super::*;

#[test]
fn stored_view_can_list_derived_traces_before_analog_traces() {
    let recording = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../web/fixtures/energy.tickwave"
    ));
    let dir = tempfile::tempdir().unwrap();
    let sidecar = dir.path().join("view.toml");
    fs::write(
        &sidecar,
        r#"format = "tickwave-annotations/1"
recording_id = "blake3:d9a38a24d16a4cdb984ed2a901f89973b02a8c44d80cf3a5deed33b489148326"

[view]
channels = ["P", "I", "DIO0"]
start = 480000
end = 1920000
"#,
    )
    .unwrap();
    let capture = Capture::open(&egui::Context::default(), recording, Some(sidecar)).unwrap();
    assert_eq!(capture.annotation_failure(), None);
    assert_eq!(capture.state.window, Window::At(480000..1920000));
    assert_eq!(
        capture
            .rows
            .traces
            .iter()
            .map(|t| capture.channels[t.channel].name.as_str())
            .collect::<Vec<_>>(),
        ["P", "I"]
    );
    assert_eq!(
        capture
            .rows
            .lanes
            .iter()
            .map(|&c| capture.channels[c].name.as_str())
            .collect::<Vec<_>>(),
        ["DIO0"]
    );
}

/// The stored view's order holds in the graph: DIO0's row, then I's, then range's, each
/// row's height handle on its lower edge and I's scale between them.
#[test]
fn a_stored_order_interleaves_the_rows() {
    let recording = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../web/fixtures/energy.tickwave"
    ));
    let dir = tempfile::tempdir().unwrap();
    let sidecar = dir.path().join("view.toml");
    fs::write(
        &sidecar,
        r#"format = "tickwave-annotations/1"
recording_id = "blake3:d9a38a24d16a4cdb984ed2a901f89973b02a8c44d80cf3a5deed33b489148326"

[view]
channels = ["DIO0", "I", "range"]
"#,
    )
    .unwrap();
    let mut capture = Scene::open(recording, Some(sidecar), egui::vec2(1000.0, 700.0));
    assert_eq!(capture.annotation_failure(), None);
    capture.whole(vec![]);
    let nodes = capture.whole(vec![]);
    let at = |label: &str| {
        (nodes.iter())
            .find(|(l, _)| l.starts_with(label))
            .map(|(_, r)| *r)
            .unwrap_or_else(|| panic!("{label} in {nodes:?}"))
    };
    let (dio0, scale, i) = (at("Height of DIO0"), at("Scale of I"), at("Height of I"));
    assert!(
        (dio0.center().y - scale.top()).abs() < 0.5,
        "{dio0:?} over {scale:?}"
    );
    assert!(
        (i.center().y - scale.bottom()).abs() < 0.5,
        "{i:?} under {scale:?}"
    );
    assert!(
        at("Height of range").center().y > i.center().y,
        "a last lane's handle"
    );
}

/// Channels this version can't read are lanes, shown with the rest, and the Channels menu
/// lists them apart.
#[test]
fn unavailable_channels_are_lanes_the_channels_menu_lists() {
    let recording = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../web/fixtures/unavailable.tickwave"
    ));
    let mut capture = Scene::open(recording, None, egui::vec2(1000.0, 700.0));
    let names = |capture: &Capture, of: &[usize]| -> Vec<String> {
        of.iter()
            .map(|&c| capture.channels[c].name.clone())
            .collect()
    };
    assert_eq!(
        names(&capture, &capture.rows.lanes),
        ["V", "D", "E", "P", "Q"]
    );
    let nodes = capture.whole(vec![]);
    let (_, menu) = (nodes.iter())
        .find(|(l, _)| l == "Channels")
        .expect("the Channels menu");
    capture.click(menu.center());
    let nodes = capture.whole(vec![]);
    let top = |label: &str| {
        (nodes.iter())
            .find(|(l, _)| l == label)
            .map(|(_, r)| r.top())
            .unwrap_or_else(|| panic!("{label} in {nodes:?}"))
    };
    let from_top = [
        "Digital lanes",
        "D",
        "Unavailable to this version",
        "V",
        "E",
        "P",
        "Q",
    ];
    let tops: Vec<f32> = from_top.iter().map(|l| top(l)).collect();
    assert!(tops.is_sorted(), "{from_top:?} at {tops:?}");
}

/// The Channels menu lists a stored view's traces in its order, then those it hides by index,
/// and its lanes the same way: energy viewed as P, DIO0, I and under_range, hiding V and
/// range.
#[test]
fn the_channels_menu_lists_a_stored_views_order_then_the_channels_it_hides() {
    let dir = tempfile::tempdir().unwrap();
    let sidecar = dir.path().join("view.toml");
    fs::write(
        &sidecar,
        r#"format = "tickwave-annotations/1"
recording_id = "blake3:d9a38a24d16a4cdb984ed2a901f89973b02a8c44d80cf3a5deed33b489148326"

[view]
channels = ["P", "DIO0", "I", "under_range"]
"#,
    )
    .unwrap();
    let mut capture = Scene::open(
        fixture("energy.tickwave"),
        Some(sidecar),
        egui::vec2(1000.0, 700.0),
    );
    assert_eq!(capture.annotation_failure(), None);
    let names = |capture: &Capture, of: Vec<usize>| -> Vec<String> {
        of.iter()
            .map(|&c| capture.channels[c].name.clone())
            .collect()
    };
    let traces = capture.rows.traces.iter().map(|t| t.channel).collect();
    assert_eq!(names(&capture, traces), ["P", "I"]);
    assert_eq!(
        names(&capture, capture.rows.lanes.clone()),
        ["DIO0", "under_range"]
    );
    let nodes = capture.whole(vec![]);
    at(&nodes, "2 channels hidden");
    capture.click(at(&nodes, "Channels").center());
    let nodes = capture.whole(vec![]);
    let from_top = [
        "Analog and derived traces",
        "P",
        "I",
        "V",
        "Digital lanes",
        "DIO0",
        "under_range",
        "range",
    ];
    let tops: Vec<f32> = from_top.iter().map(|l| at(&nodes, l).top()).collect();
    assert!(tops.is_sorted(), "{from_top:?} at {tops:?}");
}

/// The line over the plot says how many channels are hidden, beside what it says of the decode
/// record; once they show again it says nothing and keeps its row, so the plot stays where it is.
#[test]
fn the_line_over_the_plot_counts_the_channels_hidden() {
    let mut capture = Scene::energy(egui::vec2(1000.0, 700.0));
    let said = |nodes: &[(String, egui::Rect)]| {
        let mut said = nodes
            .iter()
            .map(|(l, _)| l)
            .filter(|l| l.ends_with(" hidden"));
        said.next().cloned()
    };
    // The plot's own top: the rows in it slide for a while after others come or go.
    let plot = |nodes: &[(String, egui::Rect)]| {
        let mut plots = nodes.iter().filter(|(l, _)| l.starts_with("Plot."));
        plots.next().expect("the plot").1.top()
    };
    let nodes = capture.whole(vec![]);
    assert_eq!(said(&nodes), None);
    let (traces, lanes) = (capture.rows.traces.clone(), capture.rows.lanes.clone());
    capture.rows.lanes.remove(0);
    let one = capture.whole(vec![]);
    assert_eq!(said(&one).as_deref(), Some("1 channel hidden"));
    let i = (capture.channels.iter())
        .position(|c| c.name == "I")
        .unwrap();
    capture.rows.traces.retain(|t| t.channel == i);
    let more = capture.whole(vec![]);
    let hidden = traces.len();
    assert_eq!(said(&more), Some(format!("{hidden} channels hidden")));
    (capture.rows.traces, capture.rows.lanes) = (traces, lanes);
    let shown = capture.whole(vec![]);
    assert_eq!(said(&shown), None);
    assert!(plot(&more) > plot(&nodes), "the line has a row");
    assert_eq!(plot(&shown), plot(&more), "the line keeps its row");
}

/// Home, with nothing in the graph focused, shows the whole capture and each trace's whole
/// range, as on the focused plot; a text field with the focus keeps it.
#[test]
fn home_fits_the_capture_unless_a_text_field_has_the_focus() {
    let size = egui::vec2(1000.0, 700.0);
    let mut capture = Scene::energy(size);
    let ctx = capture.ctx.clone();
    let shown = capture.state.window.clone();
    let palette = Palette::from_visuals(&ctx.style_of(egui::Theme::Light).visuals);
    let mut text = String::from("ready");
    let mut frame = |capture: &mut Capture, pressed: bool, focus: bool| {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            ..Default::default()
        };
        if pressed {
            input
                .events
                .push(pressed_with(egui::Key::Home, egui::Modifiers::NONE));
        }
        ctx.run_ui(input, |ui| {
            capture.controls(ui, &palette);
            let edit = ui.add(egui::TextEdit::singleline(&mut text).id_salt("search"));
            if focus {
                edit.request_focus();
            } else {
                edit.surrender_focus();
            }
            capture.show(ui, &palette, None);
            capture.home(ui.ctx());
        })
        .drop_without_applying_deltas();
    };
    frame(&mut capture, false, true);
    frame(&mut capture, true, true);
    frame(&mut capture, false, true);
    assert_eq!(capture.state.window, shown, "Home in a text field");
    capture.rows.traces.iter_mut().for_each(|t| t.y = Y::Fit);
    frame(&mut capture, false, false);
    frame(&mut capture, true, false);
    frame(&mut capture, false, false);
    assert_eq!(capture.state.window, ViewState::default().window);
    let ys: Vec<Y> = capture.rows.traces.iter().map(|t| t.y).collect();
    assert!(
        ys.iter().all(|y| *y == Y::Whole),
        "each trace's whole range: {ys:?}"
    );
}

/// The View menu's items do what their keys do on the plot: Zoom in zooms the window by 1.6
/// about its middle, and Fit the whole capture shows it whole, each trace at its whole range.
#[test]
fn the_view_menus_items_do_what_their_keys_do() {
    let mut capture = Scene::energy(egui::vec2(1000.0, 700.0));
    capture.view_item("Zoom in");
    let Window::At(w) = capture.state.window.clone() else {
        panic!("zoomed in: {:?}", capture.state.window);
    };
    let by = (1920000 - 480000) as f64 / (w.end - w.start) as f64;
    assert!((by / 1.6 - 1.0).abs() < 1e-6, "in by {by}");
    assert!(
        (w.start + w.end - 480000 - 1920000).abs() <= 2,
        "about the middle: {w:?}"
    );
    capture.rows.traces.iter_mut().for_each(|t| t.y = Y::Fit);
    capture.view_item("Fit the whole capture");
    assert_eq!(capture.state.window, ViewState::default().window);
    assert!(capture.rows.traces.iter().all(|t| t.y == Y::Whole));
}

/// In the desktop face the app wears, the View menu's shortcuts draw their arrows in the font
/// a button lays them out in; egui's own fonts don't.
#[test]
fn the_view_menus_shortcuts_draw_in_the_desktop_face() {
    let drawn = |ctx: &egui::Context| {
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .drop_without_applying_deltas();
        let font = egui::TextStyle::Button.resolve(&ctx.global_style());
        VIEW.iter().all(|&(_, key)| {
            ctx.fonts_mut(|f| {
                f.has_glyphs(
                    &font,
                    &escapement_tickwave_egui::keys::Press::Key(key).text(ctx),
                )
            })
        })
    };
    let ctx = egui::Context::default();
    assert!(!drawn(&ctx), "egui's own fonts draw ↑ and ↓");
    escapement_tickwave_desktop::install(&ctx);
    assert!(drawn(&ctx));
}

/// The value scales among the nodes a frame gave.
fn scales(nodes: Vec<(String, egui::Rect)>) -> Vec<(String, egui::Rect)> {
    let scale = |(label, _): &(String, egui::Rect)| label.starts_with("Scale of");
    nodes.into_iter().filter(scale).collect()
}

/// In the desktop face the app wears, the focus ring round each row's height handle, which
/// Tab brings, covers no name or value in the names column: on identify-swd's two lanes, and
/// on Verge's layout, one trace over three lanes.
#[test]
fn a_handles_focus_ring_covers_no_label() {
    let dir = tempfile::tempdir().unwrap();
    let verge = dir.path().join("verge.toml");
    fs::write(
        &verge,
        r#"format = "tickwave-annotations/1"
recording_id = "blake3:d9a38a24d16a4cdb984ed2a901f89973b02a8c44d80cf3a5deed33b489148326"

[view]
channels = ["I", "range", "under_range", "DIO0"]
"#,
    )
    .unwrap();
    let opened = [
        (fixture("identify-swd.tickwave"), None, 2),
        (fixture("energy.tickwave"), Some(verge), 4),
    ];
    for (recording, sidecar, handles) in opened {
        let ctx = context();
        let palette = Palette::from(&escapement_tickwave_desktop::DAY);
        let size = egui::vec2(1440.0, 800.0);
        let mut capture = Capture::open(&ctx, recording.clone(), sidecar).unwrap();
        let frame = |capture: &mut Capture, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                events,
                ..Default::default()
            };
            ctx.run_ui(input, |ui| {
                ui.horizontal_wrapped(|ui| {
                    capture.controls(ui, &palette);
                });
                capture.show(ui, &palette, None);
                capture.home(ui.ctx());
                escapement_tickwave_desktop::focus_ring(ui.ctx());
            })
        };
        let deadline = Instant::now() + Duration::from_secs(60);
        while capture.viewer.answer().is_none() || capture.viewer.busy() {
            assert!(Instant::now() < deadline, "no answer");
            frame(&mut capture, vec![]).drop_without_applying_deltas();
            std::thread::sleep(Duration::from_millis(10));
        }
        let mut ringed = vec![];
        for _ in 0..30 {
            frame(&mut capture, vec![pressed(egui::Key::Tab)]).drop_without_applying_deltas();
            // What the frame drew, taken before its output drops: dropped as a failing
            // assertion unwinds, an output that carries texture changes aborts the run.
            let out = frame(&mut capture, vec![]);
            let update = out.platform_output.accesskit_update.as_ref().unwrap();
            let focused = (update.nodes.iter())
                .find(|(id, _)| *id == update.focus)
                .and_then(|(_, n)| n.label().map(str::to_owned));
            let shapes = || out.shapes.iter().map(|s| &s.shape);
            let rings: Vec<egui::Rect> = (shapes())
                .filter_map(|s| match s {
                    egui::Shape::Rect(r)
                        if r.stroke.width == escapement_tickwave_desktop::FOCUS_WIDTH =>
                    {
                        Some(r.rect.expand(r.stroke.width))
                    }
                    _ => None,
                })
                .collect();
            let texts: Vec<(String, egui::Rect)> = (shapes())
                .filter_map(|s| match s {
                    egui::Shape::Text(t) => {
                        Some((t.galley.text().to_owned(), t.visual_bounding_rect()))
                    }
                    _ => None,
                })
                .collect();
            out.drop_without_applying_deltas();
            if let Some(label) = focused.filter(|l| l.starts_with("Height of")) {
                assert_eq!(rings.len(), 1, "{label}");
                for (words, text) in &texts {
                    // Bounds that only touch share no ink.
                    assert!(
                        !rings[0].intersect(*text).is_positive(),
                        "{recording:?}: {label}'s ring {:?} over {words:?} at {text:?}",
                        rings[0],
                    );
                }
                ringed.push(label);
            }
        }
        ringed.sort();
        ringed.dedup();
        assert_eq!(ringed.len(), handles, "{recording:?}: {ringed:?}");
    }
}

/// File → Recording details shows the Open page's rows for the recording under the plot
/// (testdata/view/facts.json holds them to site/facts.ts), and pressed again, hides them.
#[test]
fn the_recording_tab_shows_the_open_pages_rows_and_hides_them_again() {
    let mut capture = Scene::open(
        fixture("identify-swd.tickwave"),
        None,
        egui::vec2(1000.0, 600.0),
    );
    let rows = |nodes: &[(String, egui::Rect)]| {
        [
            "identify-swd.tickwave",
            "Length",
            "523.583100\u{a0}ms",
            "Size",
            "4.6\u{a0}KiB",
        ]
        .iter()
        .filter(|said| nodes.iter().any(|(l, _)| l == *said))
        .count()
    };
    assert_eq!(rows(&capture.whole(vec![])), 0, "closed at first");
    capture.choose("View", "Recording");
    let nodes = capture.whole(vec![]);
    assert_eq!(rows(&nodes), 5, "{nodes:?}");
    // Beside the plot, which keeps the rest of the window.
    let plot = (nodes.iter())
        .find(|(l, _)| l.starts_with("Plot."))
        .unwrap()
        .1;
    assert!(at(&nodes, "Length").left() > plot.right(), "{nodes:?}");
    capture.choose("View", "Recording");
    assert_eq!(rows(&capture.whole(vec![])), 0, "closed again");
}

/// The details' figures are set in the figures font, their words in the body's.
#[test]
fn the_details_figures_are_in_figures() {
    let ctx = egui::Context::default();
    let palette = Palette::from_visuals(&ctx.style_of(egui::Theme::Light).visuals);
    let figures = |label| {
        let mut font = None;
        ctx.run_ui(egui::RawInput::default(), |ui| {
            let job =
                egui::WidgetText::from(super::super::panel::detail(label, "1\u{a0}ns", &palette))
                    .into_layout_job(ui.style(), egui::FontSelection::Default, egui::Align::LEFT);
            font = Some(job.sections[0].format.font_id.clone());
        })
        .drop_without_applying_deltas();
        font == Some(palette.figures.clone())
    };
    for label in ["Length", "One tick", "Size", "Content id"] {
        assert!(figures(label), "{label}");
    }
    for label in ["Recording", "Channels", "From", "Converted by"] {
        assert!(!figures(label), "{label}");
    }
}

/// View → Keep analog scales fitted to the window fits every trace to the values in view and keeps it so: Fit the
/// whole capture and Home show the whole capture and leave the traces fitted, and the wheel
/// over a scale scrolls the rows, as over a lane's name. Turned off, each trace stays fitted
/// until the reader moves it, and the wheel over a scale zooms its values again.
#[test]
fn keep_values_fitted_fits_every_trace_and_keeps_it_so() {
    let mut capture = Scene::energy(egui::vec2(1000.0, 400.0));
    // One trace, so the rows run past the window and the wheel has them to scroll.
    capture.rows.traces.truncate(1);
    capture.rows.traces[0].y = Y::Fixed {
        low: 3.29,
        high: 3.30,
    };
    let fitted = |capture: &Capture| capture.rows.traces.iter().all(|t| t.y == Y::Fit);
    capture.view_item("Keep analog scales fitted to the window");
    assert!(capture.fitted());
    assert!(fitted(&capture), "{:?}", capture.rows.traces);
    capture.view_item("Fit the whole capture");
    assert_eq!(capture.state.window, ViewState::default().window);
    assert!(fitted(&capture), "Fit the whole capture");
    capture.state.window = Window::At(480000..1920000);
    capture.whole(vec![pressed(egui::Key::Home)]);
    capture.whole(vec![]);
    assert_eq!(capture.state.window, ViewState::default().window);
    assert!(fitted(&capture), "Home");
    let settle = |capture: &mut Scene, events| scales(capture.eased(events))[0].1;
    let scale = settle(&mut capture, vec![]);
    let on_scale = egui::pos2(scale.center().x, scale.top() + 20.0);
    let scrolled = settle(&mut capture, wheel(on_scale, egui::vec2(0.0, -20.0)));
    assert!(
        (scale.top() - scrolled.top() - 20.0).abs() < 0.5,
        "{scale:?} to {scrolled:?}"
    );
    assert!(fitted(&capture), "the wheel over a scale");
    capture.view_item("Keep analog scales fitted to the window");
    assert!(!capture.fitted());
    assert!(fitted(&capture), "turned off");
    let on_scale = egui::pos2(scrolled.center().x, scrolled.top() + 20.0);
    let still = settle(&mut capture, wheel(on_scale, egui::vec2(0.0, -20.0)));
    assert_eq!(still.top(), scrolled.top());
    assert!(matches!(capture.rows.traces[0].y, Y::Fixed { .. }));
}

/// A right click on a value scale fits its trace, which had a range of its own, and there's nothing
/// to fit once it is, nor while the values are kept fitted.
#[test]
fn a_right_click_on_a_scale_fits_its_trace() {
    let mut capture = Scene::energy(egui::vec2(1000.0, 700.0));
    let range = Y::Fixed {
        low: 3.29,
        high: 3.30,
    };
    capture.rows.traces[0].y = range;
    let offered = |capture: &mut Scene| {
        let scales = scales(capture.whole(vec![]));
        let (_, first) = (scales.iter())
            .min_by(|a, b| a.1.top().total_cmp(&b.1.top()))
            .expect("a scale's node");
        capture.right_click(first.center())
    };
    let (fit, off) = offered(&mut capture)["Fit its values"];
    assert!(!off);
    capture.click(fit.center());
    assert_eq!(capture.rows.traces[0].y, Y::Fit);
    assert!(offered(&mut capture)["Fit its values"].1);
    capture.whole(vec![pressed(egui::Key::Escape)]);
    capture.rows.traces[0].y = range;
    capture.fitted = true;
    assert!(offered(&mut capture)["Fit its values"].1);
}

/// An overlaid row's menu has one for each of its channels, and hiding one leaves the others.
#[test]
fn an_overlaid_rows_menu_is_by_channel() {
    let sidecar = fixture("overlaid.annotations.toml");
    let mut capture = Scene::open(
        fixture("overlaid.tickwave"),
        Some(sidecar),
        egui::vec2(1400.0, 900.0),
    );
    capture.settled();
    let scales = scales(capture.whole(vec![]));
    let (_, rails) = (scales.iter())
        .find(|(l, _)| l.starts_with("Scale of Rails"))
        .expect("the rails' scale");
    let menu = capture.right_click(rails.center());
    let names = ["V5", "V3", "V1"].map(|n| menu.contains_key(n));
    assert_eq!((names, menu.contains_key("Hide")), ([true; 3], false));
    let menu = capture.open_item(menu["V3"].0.center());
    capture.click(menu["Hide"].0.center());
    let shown = |capture: &Scene| -> Vec<String> {
        let name =
            |t: &escapement_tickwave_egui::TraceState| capture.channels[t.channel].name.clone();
        capture.rows.traces.iter().map(name).collect()
    };
    assert_eq!(shown(&capture), ["V5", "V1", "I", "P"]);
    capture.whole(vec![]);
    assert!(!capture.whole(vec![]).iter().any(|(l, _)| l == "Hide"));
}

/// A value scale the reader clicked has the focus, and Home shows its channel's whole range
/// there: the toolbar's Home, drawn before the capture, leaves it the key.
#[test]
fn home_on_a_focused_value_scale_is_the_scales() {
    let mut capture = Scene::energy(egui::vec2(1000.0, 700.0));
    capture.rows.traces[1..]
        .iter_mut()
        .for_each(|t| t.y = Y::Fit);
    let shown = capture.state.window.clone();
    let scales = scales(capture.whole(vec![]));
    let (_, first) = (scales.iter())
        .min_by(|a, b| a.1.top().total_cmp(&b.1.top()))
        .expect("a scale's node");
    capture.click(first.center());
    assert_eq!(capture.rows.traces[0].y, Y::Fit);
    capture.whole(vec![pressed(egui::Key::Home)]);
    assert_eq!(capture.state.window, shown);
    assert_eq!(capture.rows.traces[0].y, Y::Whole);
    assert!(capture.rows.traces[1..].iter().all(|t| t.y == Y::Fit));
}

/// Rows taller than the window scroll by the wheel over a lane's name. Over a value scale the
/// wheel zooms its values and moves no row, even turned more sideways than up, which the graph
/// leaves; over the plot it zooms time and moves no row.
#[test]
fn the_wheel_over_a_lanes_name_scrolls_the_rows_and_over_a_scale_or_the_plot_zooms() {
    let size = egui::vec2(1000.0, 400.0);
    let mut capture = Scene::energy(size);
    // One trace, so the first lane's name is in sight under its scale, the rows still running
    // past the window.
    capture.rows.traces.truncate(1);
    let shown = capture.state.window.clone();
    capture.whole(vec![]);
    let scales = scales(capture.whole(vec![]));
    let [(label, scale)] = &scales[..] else {
        panic!("one scale: {scales:?}");
    };
    let (label, scale) = (label.clone(), *scale);
    // Its label goes on to the range it shows, which a zoom changes.
    let name = |label: &str| label.split(',').next().unwrap_or_default().to_owned();
    let at = |scales: &[(String, egui::Rect)]| {
        (scales.iter())
            .find(|(l, _)| name(l) == name(&label))
            .map(|(_, r)| *r)
            .expect("the scale's node")
    };
    let on_scale = egui::pos2(scale.center().x, scale.top() + 20.0);
    let after = at(&capture.eased(wheel(on_scale, egui::vec2(0.0, -30.0))));
    assert_eq!(after, scale, "the wheel over the scale");
    let zoomed = capture.rows.traces[0].y;
    assert!(matches!(zoomed, Y::Fixed { .. }), "{zoomed:?}");
    // egui hands a swipe over a frame at a time, each axis eased apart, so one twice as far
    // sideways as up has a frame turned more up as its upward part runs out.
    let after = at(&capture.eased(wheel(on_scale, egui::vec2(200.0, -30.0))));
    assert_eq!(after, scale, "a swipe more sideways than up over the scale");
    assert_eq!(capture.rows.traces[0].y, zoomed);
    let lane = egui::pos2(scale.center().x, scale.bottom() + 8.0);
    let scrolled = at(&capture.eased(wheel(lane, egui::vec2(0.0, -20.0))));
    assert!(
        (scale.top() - scrolled.top() - 20.0).abs() < 0.5,
        "{scale:?} to {scrolled:?}"
    );
    assert_eq!(capture.state.window, shown);
    let plot = egui::pos2(size.x / 2.0, scrolled.top() + 20.0);
    let still = at(&capture.eased(wheel(plot, egui::vec2(0.0, -20.0))));
    assert_eq!(still, scrolled);
    assert_ne!(capture.state.window, shown);
}
