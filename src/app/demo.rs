//! Renders the frames of the README demo GIF with wgpu (no window needed).
//!
//! Run: `cargo test -q -p rustman demo -- --ignored`, then `sh tools/make-demo.sh`.
//! Output: `target/demo/frame-NNN.png` and `target/demo/frames.txt` (ffmpeg concat list).

use super::screenshots::{fill_history, json_response, open_with, request_named, sample_app, SIZE};
use super::*;
use std::fmt::Write as _;

use egui_kittest::Harness;
use rustman_core::{Cookie, ExtractSource, Extraction};
use rustman_editor::RequestTab;

/// Seconds each typed character stays on screen.
const TYPING_STEP: f32 = 0.06;
const BASE_URL: &str = "{{baseUrl}}/get";
const TYPED_QUERY: &str = "?page=2&limit=25&q=api";

/// Renders frames of one running app and collects the ffmpeg concat list.
struct Recorder<'a> {
    harness: Harness<'a, App>,
    dir: PathBuf,
    list: String,
    count: usize,
    last: Option<String>,
}

impl Recorder<'_> {
    /// Renders the current state and keeps it on screen for `seconds`.
    fn snap(&mut self, seconds: f32) {
        // Setup and edits mark the workspace dirty, which would show "Saving…" in the status bar.
        self.harness.state_mut().save_at = None;
        self.harness.run_steps(4);
        let image = self.harness.render().expect("wgpu render");
        let name = format!("frame-{:03}.png", self.count);
        image.save(self.dir.join(&name)).expect("save frame");
        writeln!(self.list, "file '{name}'\nduration {seconds}").expect("write to a string");
        self.last = Some(name);
        self.count += 1;
    }

    fn app(&mut self) -> &mut App {
        self.harness.state_mut()
    }

    /// Writes `frames.txt`; ffmpeg ignores the duration of the last file, so it is listed again.
    fn finish(mut self) {
        let last = self.last.take().expect("at least one frame");
        writeln!(self.list, "file '{last}'").expect("write to a string");
        std::fs::write(self.dir.join("frames.txt"), self.list).expect("write frames.txt");
    }
}

fn demo_response() -> ResponseData {
    let cookie = |name: &str, value: &str| Cookie {
        name: name.to_owned(),
        value: value.to_owned(),
        domain: "httpbin.org".to_owned(),
        path: "/".to_owned(),
        ..Cookie::default()
    };
    let mut session = cookie("session", "9f8b2c4e1d7a4f0b8c3d5e6f7a8b9c0d");
    session.http_only = true;
    session.secure = true;
    session.same_site = "Lax".to_owned();
    let mut theme = cookie("theme", "dark");
    theme.expires = Some(1_924_992_000); // 2031-01-01: never "Expired" in the demo
    theme.host_only = false;
    let mut response = json_response();
    response.final_url = format!("https://httpbin.org/get{TYPED_QUERY}");
    response.body = rustman_core::serde_json::json!({
        "args":{"page":"2","limit":"25","q":"api"},
        "headers":{"Accept":"*/*","Host":"httpbin.org","User-Agent":engine::USER_AGENT},
        "origin":"203.0.113.7",
        "url":response.final_url,
    })
    .to_string()
    .into_bytes();
    response.headers[2].1 = response.body.len().to_string();
    response.set_cookies = vec![session, theme];
    response
}

#[test]
#[ignore = "renders the demo GIF frames with wgpu; run: cargo test -p rustman demo -- --ignored"]
fn demo() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/demo");
    // Drop frames of an earlier, longer run.
    if dir.exists() {
        std::fs::remove_dir_all(&dir).expect("clear the demo dir");
    }
    std::fs::create_dir_all(&dir).expect("create the demo dir");

    let mut app = sample_app("demo");
    let sent = [
        ("List query", 45_000, Some(200), None),
        ("Create JSON", 12 * 60_000, Some(201), None),
        ("Update form", 3 * 3_600_000, Some(200), None),
        ("Delete item", 26 * 3_600_000, Some(404), None),
    ];
    fill_history(&mut app, &sent);
    let id = request_named(&app, "List query");
    let item = tree::find_request_mut(&mut app.ws.collections, id).expect("request exists");
    item.request.url = BASE_URL.to_owned();
    item.request.params.clear();

    let harness = Harness::builder()
        .with_size(egui::Vec2::from(SIZE))
        .wgpu()
        .build_ui_state(
            |ui, app: &mut App| {
                // The harness adds a margin around its ui; the real window has none.
                let rect = ui.ctx().content_rect();
                let mut root = ui.new_child(egui::UiBuilder::new().max_rect(rect));
                root.set_clip_rect(rect);
                app.frame(&mut root);
            },
            app,
        );
    let mut rec = Recorder {
        harness,
        dir: dir.clone(),
        list: String::new(),
        count: 0,
        last: None,
    };

    // Welcome screen with the history.
    rec.snap(1.5);

    // Open "List query".
    open_with(rec.app(), "List query", None, RequestTab::Params);
    rec.snap(1.0);

    // Type the query string character by character.
    let mut typed = String::new();
    for ch in TYPED_QUERY.chars() {
        typed.push(ch);
        let url = format!("{BASE_URL}{typed}");
        let item = tree::find_request_mut(&mut rec.app().ws.collections, id).expect("request");
        item.request.params =
            rustman_editor::urlparams::params_from_url(&url, &item.request.params);
        item.request.url = url;
        rec.snap(TYPING_STEP);
    }
    // The params table is filled.
    rec.snap(1.0);

    // The response arrives.
    open_with(
        rec.app(),
        "List query",
        Some(Ok(demo_response())),
        RequestTab::Params,
    );
    rec.snap(2.0);

    // Response cookies.
    rec.app()
        .tabs
        .get_mut(&id)
        .expect("tab runtime exists")
        .response
        .select_cookies();
    rec.snap(1.5);

    // An extraction rule.
    let item = tree::find_request_mut(&mut rec.app().ws.collections, id).expect("request");
    item.request.extract = vec![Extraction {
        variable: "searchTerm".to_owned(),
        source: ExtractSource::JsonBody,
        path: "args.q".to_owned(),
        ..Extraction::default()
    }];
    rec.app()
        .tabs
        .get_mut(&id)
        .expect("tab runtime exists")
        .editor
        .tab = RequestTab::Extract;
    rec.snap(1.5);

    // The command palette.
    rec.app().palette.open_now();
    rec.app().palette.query = "cr".to_owned();
    rec.snap(1.5);

    rec.app().palette.open = false;

    // A JSON request, response search and checks.
    let json_id = open_with(
        rec.app(),
        "Create JSON",
        Some(Ok(json_response())),
        RequestTab::Body,
    );
    rec.snap(1.6);
    rec.app()
        .tabs
        .get_mut(&json_id)
        .unwrap()
        .response
        .find(Some("rustman".into()));
    rec.snap(1.7);
    let rt = rec.app().tabs.get_mut(&json_id).unwrap();
    rt.editor.tab = RequestTab::Checks;
    rt.response.select_checks();
    rec.snap(2.2);

    // The light theme.
    rec.app().ws.settings.dark_mode = false;
    rec.snap(1.5);

    rec.finish();
}
