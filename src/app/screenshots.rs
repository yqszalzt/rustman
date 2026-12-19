//! Headless PNG screenshots of the main screens, rendered with wgpu (no window needed).
//!
//! Run: `cargo test -q -p rustman screenshots -- --ignored`
//! Output: `target/screenshots/*.png`, or the directory in `RUSTMAN_SHOTS`.

use super::*;
use egui_kittest::Harness;
use rustman_core::KeyValue;
use rustman_editor::RequestTab;

const SIZE: [f32; 2] = [1280.0, 800.0];
/// The smallest window the app allows.
const MIN_SIZE: [f32; 2] = [900.0, 560.0];
/// The widest the sidebar can be dragged.
const MAX_SIDEBAR: f32 = 520.0;

fn shots_dir() -> PathBuf {
    std::env::var_os("RUSTMAN_SHOTS")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/screenshots"))
}

fn sample_app(name: &str) -> App {
    let path = std::env::temp_dir()
        .join(format!("rustman-shots-{}-{name}", std::process::id()))
        .join("workspace.json");
    App::with_workspace(rustman_store::sample::sample_workspace(), path, Vec::new())
}

/// Id of the first request whose name contains `name`.
fn request_named(app: &App, name: &str) -> NodeId {
    let mut ids = Vec::new();
    for col in &app.ws.collections {
        ids.extend(tree::descendant_ids(&Node::Folder(col.clone())));
    }
    ids.into_iter()
        .find(|id| {
            tree::find_request(&app.ws.collections, *id).is_some_and(|r| r.name.contains(name))
        })
        .expect("sample workspace has this request")
}

fn json_response() -> ResponseData {
    let body = r#"{"args":{},"data":"{\"name\": \"Rustman\", \"fast\": true}","headers":{"Accept":"*/*","Content-Type":"application/json","Host":"httpbin.org","User-Agent":"Rustman/0.1"},"json":{"fast":true,"name":"Rustman"},"origin":"203.0.113.7","url":"https://httpbin.org/post"}"#;
    ResponseData {
        status: 200,
        status_text: "OK".into(),
        headers: vec![
            ("date".into(), "Thu, 17 Dec 2026 10:00:00 GMT".into()),
            ("content-type".into(), "application/json".into()),
            ("content-length".into(), body.len().to_string()),
            ("server".into(), "gunicorn/19.9.0".into()),
            ("access-control-allow-origin".into(), "*".into()),
        ],
        body: body.as_bytes().to_vec(),
        elapsed_ms: 238,
        final_url: "https://httpbin.org/post".into(),
        ..ResponseData::default()
    }
}

fn open_with(app: &mut App, name: &str, result: Option<SendResult>, tab: RequestTab) -> NodeId {
    let id = request_named(app, name);
    app.open_tab(id);
    let rt = app.tabs.entry(id).or_default();
    rt.editor.tab = tab;
    rt.generation = 1;
    rt.result = result;
    id
}

fn kv(key: &str, value: &str) -> KeyValue {
    KeyValue::new(key, value)
}

fn disabled(mut row: KeyValue) -> KeyValue {
    row.enabled = false;
    row
}

fn described(mut row: KeyValue, description: &str) -> KeyValue {
    row.description = description.to_owned();
    row
}

/// Opens "List query" filled with 5 query params and 6 headers on `tab`.
fn open_filled(app: &mut App, tab: RequestTab) -> NodeId {
    let id = open_with(app, "List query", Some(Ok(json_response())), tab);
    let item = tree::find_request_mut(&mut app.ws.collections, id).expect("request exists");
    item.request.params = vec![
        kv("v", "2.14.0-rc1"),
        described(kv("pt", "2026-12-17T10:00:00Z"), "Point in time (ISO 8601)"),
        kv("c", "eu-central-1/primary"),
        kv("a", "9f8b2c4e1d7a4f0b8c3d5e6f7a8b9c0d"),
        disabled(kv("t", "eyJhbGciOiJIUzI1NiJ9.session")),
    ];
    item.request.url =
        rustman_editor::urlparams::url_with_params("{{baseUrl}}/get", &item.request.params);
    item.request.headers = vec![
        kv(
            "Authorization",
            "Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0",
        ),
        kv("Content-Type", "application/json"),
        kv("X-Request-Id", "7c1e9a52-3b0f-4d6e-9a41-5f2d8c7b6e10"),
        disabled(kv("Accept-Language", "en-US,en;q=0.9")),
        described(kv("Cache-Control", "no-cache"), "Bypass the CDN cache"),
        kv("X-Api-Version", "2026-12-01"),
    ];
    id
}

/// A collection nested 8 levels deep with long names, every request opened in a tab.
fn add_stress_collection(app: &mut App) {
    let long = "with a very long name that has to be cut off somewhere";
    let mut folder = Folder::new_folder(format!("Level 8 {long}"));
    let mut opened = Vec::new();
    for level in (1..8).rev() {
        let mut request = RequestItem::new(format!("Request at level {level} {long}"));
        request.request.url = format!("https://example.com/level/{level}");
        opened.push(request.id);
        let mut parent = Folder::new_folder(format!("Level {level} {long}"));
        parent.items.push(Node::Folder(folder));
        parent.items.push(Node::Request(request));
        folder = parent;
    }
    let mut collection = Folder::new_collection(format!("Stress collection {long}"));
    collection.items.push(Node::Folder(folder));
    app.ws.collections.insert(0, collection);
    for id in opened {
        app.open_tab(id);
    }
}

fn shoot(name: &str, app: App, setup: impl FnOnce(&mut App)) {
    shoot_sized(name, SIZE, app, setup);
}

fn shoot_sized(name: &str, size: [f32; 2], mut app: App, setup: impl FnOnce(&mut App)) {
    setup(&mut app);
    let mut harness = Harness::builder()
        .with_size(egui::Vec2::from(size))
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
    harness.run_steps(4);
    let image = harness.render().expect("wgpu render");
    let dir = shots_dir();
    std::fs::create_dir_all(&dir).expect("create screenshots dir");
    image
        .save(dir.join(format!("{name}.png")))
        .expect("save screenshot");
}

#[test]
#[ignore = "renders PNG screenshots with wgpu; run: cargo test -p rustman screenshots -- --ignored"]
fn screenshots() {
    shoot("01-welcome", sample_app("welcome"), |_| {});
    shoot("02-request-json", sample_app("json"), |app| {
        open_with(
            app,
            "Create JSON",
            Some(Ok(json_response())),
            RequestTab::Params,
        );
    });
    shoot("03-request-body", sample_app("body"), |app| {
        open_with(app, "List query", None, RequestTab::Params);
        open_with(
            app,
            "Create JSON",
            Some(Ok(json_response())),
            RequestTab::Body,
        );
    });
    shoot("04-request-auth-error", sample_app("auth"), |app| {
        let err = "Could not resolve host".to_owned();
        open_with(app, "Bearer", Some(Err(err)), RequestTab::Auth);
    });
    shoot("05-loading", sample_app("loading"), |app| {
        let id = open_with(app, "Update form", None, RequestTab::Body);
        app.tabs.entry(id).or_default().in_flight = Some(1);
    });
    shoot("06-collection-settings", sample_app("collection"), |app| {
        let id = app.ws.collections[0].id;
        app.open_tab(id);
    });
    shoot("07-environments", sample_app("envs"), |app| {
        open_with(
            app,
            "Create JSON",
            Some(Ok(json_response())),
            RequestTab::Params,
        );
        app.env_win.open = true;
    });
    shoot("08-settings", sample_app("settings"), |app| {
        open_with(app, "List query", None, RequestTab::Params);
        app.settings_open = true;
    });
    shoot("09-light", sample_app("light"), |app| {
        app.ws.settings.dark_mode = false;
        open_with(
            app,
            "Create JSON",
            Some(Ok(json_response())),
            RequestTab::Body,
        );
    });
    shoot("10-params-filled", sample_app("params"), |app| {
        open_filled(app, RequestTab::Params);
    });
    shoot("11-headers-filled", sample_app("headers"), |app| {
        open_filled(app, RequestTab::Headers);
    });
    shoot_sized("12-narrow", MIN_SIZE, sample_app("narrow"), |app| {
        app.sidebar_width = MAX_SIDEBAR;
        open_filled(app, RequestTab::Params);
    });
    shoot("13-env-vars", sample_app("env-vars"), |app| {
        open_filled(app, RequestTab::Params);
        let env = &mut app.ws.environments[0];
        env.variables = vec![
            kv("baseUrl", "https://httpbin.org"),
            kv("token", "eyJhbGciOiJIUzI1NiJ9.dev-session-token"),
            disabled(kv("tenant", "acme-staging")),
            kv("timeoutMs", "15000"),
        ];
        app.ws.active_environment = Some(env.id);
        app.env_win.open = true;
    });
    shoot("14-light-params", sample_app("light-params"), |app| {
        app.ws.settings.dark_mode = false;
        open_filled(app, RequestTab::Params);
    });
    shoot_sized(
        "15-narrow-headers-light",
        MIN_SIZE,
        sample_app("narrow-light"),
        |app| {
            app.ws.settings.dark_mode = false;
            app.sidebar_width = MAX_SIDEBAR;
            open_filled(app, RequestTab::Headers);
        },
    );
    shoot_sized("16-long-names", MIN_SIZE, sample_app("stress"), |app| {
        add_stress_collection(app);
    });
    shoot("17-light-windows", sample_app("light-windows"), |app| {
        app.ws.settings.dark_mode = false;
        let id = app.ws.collections[0].id;
        app.open_tab(id);
        app.settings_open = true;
    });
}
