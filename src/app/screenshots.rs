//! Headless PNG screenshots of the main screens, rendered with wgpu (no window needed).
//!
//! Run: `cargo test -q -p rustman screenshots -- --ignored`
//! Output: `target/screenshots/*.png`, or the directory in `RUSTMAN_SHOTS`.

use super::*;
use std::cell::Cell;

use egui_kittest::Harness;
use rustman_core::{Cookie, ExtractSource, Extraction, KeyValue};
use rustman_editor::RequestTab;

pub(super) const SIZE: [f32; 2] = [1280.0, 800.0];
/// The smallest window the app allows.
const MIN_SIZE: [f32; 2] = [900.0, 560.0];
/// The widest the sidebar can be dragged.
const MAX_SIDEBAR: f32 = 520.0;

/// Optional comma-separated screenshot prefixes for quick visual checks.
fn selected(name: &str) -> bool {
    std::env::var("RUSTMAN_SHOT_FILTER").map_or(true, |s| {
        s.split(',').any(|prefix| name.starts_with(prefix.trim()))
    })
}

fn shots_dir() -> PathBuf {
    std::env::var_os("RUSTMAN_SHOTS")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/screenshots"))
}

pub(super) fn sample_app(name: &str) -> App {
    let path = std::env::temp_dir()
        .join(format!("rustman-shots-{}-{name}", std::process::id()))
        .join("workspace.json");
    App::with_workspace(rustman_store::sample::sample_workspace(), path, Vec::new())
}

/// Id of the first request whose name contains `name`.
pub(super) fn request_named(app: &App, name: &str) -> NodeId {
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

pub(super) fn json_response() -> ResponseData {
    let body = r#"{"args":{},"data":"{\n  \"name\": \"Rustman\",\n  \"fast\": true\n}","headers":{"Accept":"*/*","Content-Type":"application/json","Host":"httpbin.org","User-Agent":"USER_AGENT"},"json":{"fast":true,"name":"Rustman"},"origin":"203.0.113.7","url":"https://httpbin.org/post"}"#
        .replace("USER_AGENT", engine::USER_AGENT);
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

pub(super) fn open_with(
    app: &mut App,
    name: &str,
    result: Option<SendResult>,
    tab: RequestTab,
) -> NodeId {
    let id = request_named(app, name);
    app.open_tab(id);
    let rt = app.tabs.entry(id).or_default();
    rt.editor.tab = tab;
    rt.generation = 1;
    rt.result = result.map(|response| {
        response.map(|mut response| {
            let request = &tree::find_request(&app.ws.collections, id).unwrap().request;
            engine::checks::evaluate(&mut response, &request.checks, &[]);
            Arc::new(response)
        })
    });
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

fn shoot_sized(name: &str, size: [f32; 2], app: App, setup: impl FnOnce(&mut App)) {
    shoot_driven(name, size, app, setup, |_| {});
}

/// Like [`shoot_sized`], and `drive` can feed input (pointer, drag payload) to the harness
/// before the frames are rendered.
fn shoot_driven(
    name: &str,
    size: [f32; 2],
    mut app: App,
    setup: impl FnOnce(&mut App),
    drive: impl FnOnce(&mut Harness<'_, App>),
) {
    if !selected(name) {
        return;
    }
    setup(&mut app);
    // Setup opens tabs, which would show "Saving…" in the status bar.
    app.save_at = None;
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
    drive(&mut harness);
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
        app.tabs.entry(id).or_default().in_flight = Some(InFlight::new(&app.ws, id, None));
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
    shoot("18-palette", sample_app("palette"), |app| {
        open_with(
            app,
            "Create JSON",
            Some(Ok(json_response())),
            RequestTab::Params,
        );
        app.palette.open_now();
        app.palette.query = "cr".to_owned();
    });
    shoot(
        "18b-palette-empty-light",
        sample_app("palette-empty"),
        |app| {
            app.ws.settings.dark_mode = false;
            open_with(
                app,
                "Create JSON",
                Some(Ok(json_response())),
                RequestTab::Params,
            );
            app.palette.open_now();
        },
    );
    shoot(
        "19-statusbar-side-by-side",
        sample_app("side-by-side"),
        |app| {
            app.ws.settings.layout = PaneLayout::SideBySide;
            app.ws.settings.zoom_percent = 100;
            app.ws.active_environment = app.ws.environments.first().map(|e| e.id);
            open_with(
                app,
                "Create JSON",
                Some(Ok(json_response())),
                RequestTab::Body,
            );
            app.mark_dirty();
        },
    );
    shoot("20-welcome-history", sample_app("welcome-history"), |app| {
        let sent = [
            ("List query", 45_000, Some(200), None),
            ("Create JSON", 12 * 60_000, Some(201), None),
            ("Update form", 3 * 3_600_000, Some(200), None),
            ("Delete item", 26 * 3_600_000, Some(404), None),
        ];
        fill_history(app, &sent);
    });
    shoot("20b-welcome-light", sample_app("welcome-light"), |app| {
        app.ws.settings.dark_mode = false;
    });
    shoot("21-history", sample_app("history"), |app| {
        open_with(
            app,
            "Create JSON",
            Some(Ok(json_response())),
            RequestTab::Params,
        );
        let sent = [
            ("List query", 20_000, Some(200), None),
            ("Create JSON", 4 * 60_000, Some(201), None),
            ("Bearer", 18 * 60_000, None, Some("Could not resolve host")),
            ("Update form", 3 * 3_600_000, Some(200), None),
            ("Delete item", 26 * 3_600_000, Some(404), None),
            ("Basic auth", 30 * 3_600_000, Some(500), None),
            ("List query", 3 * 86_400_000, Some(200), None),
            ("Create JSON", 9 * 86_400_000, Some(201), None),
        ];
        fill_history(app, &sent);
        app.sidebar.show_history(true);
    });
    shoot("21b-history-light", sample_app("history-light"), |app| {
        app.ws.settings.dark_mode = false;
        open_with(
            app,
            "Create JSON",
            Some(Ok(json_response())),
            RequestTab::Params,
        );
        let sent = [
            ("List query", 20_000, Some(200), None),
            ("Create JSON", 4 * 60_000, Some(201), None),
            ("Bearer", 18 * 60_000, None, Some("Could not resolve host")),
            ("Update form", 3 * 3_600_000, Some(200), None),
            ("Delete item", 26 * 3_600_000, Some(404), None),
        ];
        fill_history(app, &sent);
        app.sidebar.show_history(true);
    });
    shoot("22-cookies-window", sample_app("cookies"), |app| {
        open_with(app, "List query", None, RequestTab::Params);
        fill_cookie_jar(app);
        app.cookie_win.open = true;
        app.cookie_win.select_domain("httpbin.org");
    });
    shoot(
        "22b-cookies-empty-light",
        sample_app("cookies-empty"),
        |app| {
            app.ws.settings.dark_mode = false;
            open_with(app, "List query", None, RequestTab::Params);
            app.cookie_win.open = true;
        },
    );
    shoot("23-curl-import", sample_app("curl"), |app| {
        open_with(app, "List query", None, RequestTab::Params);
        app.curl_import.open = true;
        app.curl_import.prefill(CURL_SAMPLE, None);
    });
    shoot(
        "23b-curl-import-error-light",
        sample_app("curl-error"),
        |app| {
            app.ws.settings.dark_mode = false;
            open_with(app, "List query", None, RequestTab::Params);
            let text = "wget https://httpbin.org/post";
            let Err(error) = rustman_curl::parse_curl(text) else {
                panic!("`{text}` is not a curl command");
            };
            app.curl_import.open = true;
            app.curl_import.prefill(text, Some(&error));
        },
    );
    shoot("25-extract-tab", sample_app("extract"), |app| {
        open_extract(app);
    });
    shoot(
        "25b-extract-tab-light",
        sample_app("extract-light"),
        |app| {
            app.ws.settings.dark_mode = false;
            open_extract(app);
        },
    );
    shoot("26-response-cookies", sample_app("resp-cookies"), |app| {
        open_response_cookies(app);
    });
    shoot(
        "26b-response-cookies-light",
        sample_app("resp-cookies-light"),
        |app| {
            app.ws.settings.dark_mode = false;
            open_response_cookies(app);
        },
    );
    shoot("27-form-data-files", sample_app("form-files"), |app| {
        open_form_data_files(app);
    });
    shoot(
        "27b-form-data-files-light",
        sample_app("form-files-light"),
        |app| {
            app.ws.settings.dark_mode = false;
            open_form_data_files(app);
        },
    );
    shoot("28-binary-body", sample_app("binary"), |app| {
        open_binary(app, "binary");
    });
    shoot("28b-binary-body-light", sample_app("binary-light"), |app| {
        app.ws.settings.dark_mode = false;
        open_binary(app, "binary-light");
    });
    shoot_sized(
        "28c-binary-narrow",
        MIN_SIZE,
        sample_app("binary-narrow"),
        |app| {
            app.sidebar_width = MAX_SIDEBAR;
            open_binary(app, "binary-narrow");
        },
    );
    shoot_sized(
        "26c-cookies-narrow-light",
        MIN_SIZE,
        sample_app("cookies-narrow"),
        |app| {
            app.ws.settings.dark_mode = false;
            app.sidebar_width = MAX_SIDEBAR;
            open_response_cookies(app);
        },
    );
    shoot("29-checks", sample_app("checks"), |app| {
        show_checks(app, true)
    });
    shoot("29b-checks-light", sample_app("checks-light"), |app| {
        app.ws.settings.dark_mode = false;
        show_checks(app, false);
    });
    shoot_sized(
        "29c-checks-narrow",
        MIN_SIZE,
        sample_app("checks-narrow"),
        |app| {
            app.sidebar_width = MAX_SIDEBAR;
            show_checks(app, true);
        },
    );
    for (name, size) in [
        ("30-find", SIZE),
        ("30b-find-narrow", MIN_SIZE),
        ("30c-find-light", SIZE),
    ] {
        shoot_sized(name, size, sample_app(name), |app| {
            if size == MIN_SIZE {
                app.sidebar_width = MAX_SIDEBAR;
            }
            app.ws.settings.dark_mode = !name.ends_with("light");
            let id = open_with(
                app,
                "Create JSON",
                Some(Ok(json_response())),
                RequestTab::Body,
            );
            app.tabs
                .get_mut(&id)
                .unwrap()
                .response
                .find(Some("rustman".into()));
        });
    }
    shoot("31-wide", sample_app("wide"), |app| {
        app.ws.settings.sidebar_hidden = true;
        app.ws.settings.layout = PaneLayout::SideBySide;
        open_with(
            app,
            "Create JSON",
            Some(Ok(json_response())),
            RequestTab::Body,
        );
    });
    shoot_sized(
        "32-welcome-compact",
        [520., 490.],
        sample_app("welcome-compact"),
        |_| {},
    );
    shoot_sized("33-compact", [480., 360.], sample_app("compact"), |app| {
        app.ws.settings.layout = PaneLayout::SideBySide;
        open_with(
            app,
            "Create JSON",
            Some(Ok(json_response())),
            RequestTab::Body,
        );
    });
    for (name, response) in [("33b-tiny", false), ("33c-tiny-response", true)] {
        shoot_sized(name, [450., 280.], sample_app(name), |app| {
            let id = open_with(
                app,
                "Create JSON",
                Some(Ok(json_response())),
                RequestTab::Body,
            );
            app.tabs.get_mut(&id).unwrap().compact_response = response;
        });
    }
    shoot_prompt(
        "34-encryption",
        SIZE,
        storage::OpenError::Setup {
            existing: true,
            error: None,
        },
    );
    shoot_prompt(
        "34b-encryption-narrow",
        MIN_SIZE,
        storage::OpenError::Setup {
            existing: false,
            error: Some("Could not access the system keyring.".into()),
        },
    );
    shoot_prompt(
        "35-unlock",
        SIZE,
        storage::OpenError::Password { failed: false },
    );
    const TINY: [f32; 2] = [450., 280.];
    shoot_sized(
        "36-compact-settings",
        TINY,
        sample_app("compact-settings"),
        |app| {
            app.settings_open = true;
        },
    );
    shoot_sized(
        "36b-compact-cookies",
        TINY,
        sample_app("compact-cookies"),
        |app| {
            fill_cookie_jar(app);
            app.cookie_win.select_domain("httpbin.org");
            app.cookie_win.open = true;
        },
    );
    shoot_sized(
        "36c-compact-environments",
        TINY,
        sample_app("compact-environments"),
        |app| {
            app.env_win.open = true;
        },
    );
    shoot_sized(
        "36d-compact-curl",
        TINY,
        sample_app("compact-curl"),
        |app| {
            app.curl_import.open = true;
            app.curl_import.prefill(CURL_SAMPLE, None);
        },
    );
    shoot_sized(
        "36e-compact-palette",
        TINY,
        sample_app("compact-palette"),
        |app| {
            app.palette.open_now();
        },
    );
    shoot("37-empty-checks", sample_app("new-checks"), |app| {
        open_with(app, "Update form", None, RequestTab::Checks);
    });
    // A request is dragged over the lower edge of "Create JSON": an insertion line shows.
    let dragged = Cell::new(None);
    shoot_driven(
        "24-drag-indicator",
        SIZE,
        sample_app("drag"),
        |app| {
            open_with(
                app,
                "Create JSON",
                Some(Ok(json_response())),
                RequestTab::Params,
            );
            dragged.set(Some(request_named(app, "Bearer")));
        },
        |harness| drag_over(harness, &dragged, egui::pos2(150.0, 278.0)),
    );
    // A request is dragged over a folder: the folder is outlined.
    shoot_driven(
        "24b-drag-into-folder-light",
        SIZE,
        sample_app("drag-folder"),
        |app| {
            app.ws.settings.dark_mode = false;
            open_with(
                app,
                "Create JSON",
                Some(Ok(json_response())),
                RequestTab::Params,
            );
            dragged.set(Some(request_named(app, "Update form")));
        },
        |harness| drag_over(harness, &dragged, egui::pos2(150.0, 363.0)),
    );
}

fn show_checks(app: &mut App, failure: bool) {
    if failure {
        let id = request_named(app, "Create JSON");
        let req = &mut tree::find_request_mut(&mut app.ws.collections, id)
            .unwrap()
            .request;
        req.checks.insert(
            1,
            rustman_core::Check {
                expected: "200".into(),
                ..rustman_core::Check::new(rustman_core::CheckKind::Latency)
            },
        );
    }
    let id = open_with(
        app,
        "Create JSON",
        Some(Ok(json_response())),
        RequestTab::Checks,
    );
    app.tabs.get_mut(&id).unwrap().response.select_checks();
}

fn shoot_prompt(name: &str, size: [f32; 2], reason: storage::OpenError) {
    if !selected(name) {
        return;
    }
    let mut prompt = startup::Prompt::default();
    prompt.reason = Some(reason);
    let mut harness = Harness::builder()
        .with_size(egui::Vec2::from(size))
        .wgpu()
        .build_ui_state(
            |ui, prompt: &mut startup::Prompt| {
                kit::apply_theme(ui.ctx(), true);
                let rect = ui.ctx().content_rect();
                let mut root = ui.new_child(egui::UiBuilder::new().max_rect(rect));
                root.set_clip_rect(rect);
                prompt.preview(&mut root);
            },
            prompt,
        );
    harness.run_steps(4);
    let dir = shots_dir();
    std::fs::create_dir_all(&dir).unwrap();
    harness
        .render()
        .unwrap()
        .save(dir.join(format!("{name}.png")))
        .unwrap();
}

/// "Create JSON" on the Extract tab with four rules, one of them disabled.
fn open_extract(app: &mut App) {
    let id = open_with(
        app,
        "Create JSON",
        Some(Ok(json_response())),
        RequestTab::Extract,
    );
    let item = tree::find_request_mut(&mut app.ws.collections, id).expect("request exists");
    let rule = |variable: &str, source: ExtractSource, path: &str| Extraction {
        variable: variable.to_owned(),
        source,
        path: path.to_owned(),
        ..Extraction::default()
    };
    item.request.extract = vec![
        rule("token", ExtractSource::JsonBody, "json.name"),
        rule("origin", ExtractSource::JsonBody, "origin"),
        rule("etag", ExtractSource::Header, "ETag"),
        Extraction {
            enabled: false,
            ..rule("session", ExtractSource::Cookie, "session")
        },
        rule("lastStatus", ExtractSource::Status, ""),
    ];
}

/// A response that followed a redirect and set three cookies, on the Cookies tab.
fn open_response_cookies(app: &mut App) {
    let now = now_ms() / 1000;
    let cookie = |name: &str, value: &str, expires: Option<i64>| Cookie {
        name: name.to_owned(),
        value: value.to_owned(),
        domain: "httpbin.org".to_owned(),
        path: "/".to_owned(),
        expires,
        ..Cookie::default()
    };
    let mut session = cookie("session", "9f8b2c4e1d7a4f0b8c3d5e6f7a8b9c0d", None);
    session.http_only = true;
    session.secure = true;
    session.same_site = "Lax".to_owned();
    let mut theme = cookie("theme", "dark", Some(now + 30 * 86_400));
    theme.host_only = false;
    let stale = cookie("tracking", "off", Some(now - 3_600));
    let resp = ResponseData {
        set_cookies: vec![session, theme, stale],
        redirects: 1,
        final_url: "https://httpbin.org/cookies".to_owned(),
        ..json_response()
    };
    let id = open_with(app, "Create JSON", Some(Ok(resp)), RequestTab::Params);
    app.tabs
        .get_mut(&id)
        .expect("tab runtime exists")
        .response
        .select_cookies();
}

/// "Update form" with a form-data body that mixes text fields and file rows.
fn open_form_data_files(app: &mut App) {
    let id = open_with(
        app,
        "Update form",
        Some(Ok(json_response())),
        RequestTab::Body,
    );
    let item = tree::find_request_mut(&mut app.ws.collections, id).expect("request exists");
    let file = |key: &str, path: &str| KeyValue {
        kind: rustman_core::FieldKind::File,
        ..KeyValue::new(key, path)
    };
    item.request.body.kind = rustman_core::BodyKind::FormData;
    item.request.body.form_data = vec![
        kv("title", "Quarterly report"),
        file("document", "/home/me/reports/q4-2026.pdf"),
        disabled(kv("draft", "true")),
        file("avatar", "{{assetsDir}}/avatar.png"),
    ];
}

/// "Update form" with a binary body: a real file, so its size shows.
fn open_binary(app: &mut App, name: &str) {
    let dir = std::env::temp_dir().join(format!("rustman-shots-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let file = dir.join("avatar-photo.png");
    std::fs::write(&file, vec![0u8; 248_320]).expect("write sample file");
    let id = open_with(
        app,
        "Update form",
        Some(Ok(json_response())),
        RequestTab::Body,
    );
    let item = tree::find_request_mut(&mut app.ws.collections, id).expect("request exists");
    item.request.body.kind = rustman_core::BodyKind::Binary;
    item.request.body.binary_path = file.to_string_lossy().into_owned();
}

const CURL_SAMPLE: &str = "curl -X POST 'https://httpbin.org/post?source=cli' \\\n  -H 'Content-Type: application/json' \\\n  -H 'Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.session' \\\n  --data '{\"name\": \"Rustman\", \"fast\": true}'";

/// Adds history entries for the sample requests named in `rows`: (name, age in ms, status, error).
pub(super) fn fill_history(app: &mut App, rows: &[(&str, i64, Option<u16>, Option<&str>)]) {
    let now = now_ms();
    for &(name, age, status, error) in rows {
        let id = request_named(app, name);
        let Some(item) = tree::find_request(&app.ws.collections, id) else {
            continue;
        };
        let entry = HistoryEntry {
            sent_at_ms: now - age,
            source: Some(id),
            name: item.name.clone(),
            url: item
                .request
                .url
                .replace("{{baseUrl}}", "https://httpbin.org"),
            request: item.request.clone(),
            status,
            error: error.map(str::to_owned),
            elapsed_ms: 120,
            size: 2048,
            checks: status.and_then(|_| {
                let total = item.request.checks.iter().filter(|c| c.enabled).count();
                (total > 0).then_some(rustman_core::CheckSummary {
                    passed: total,
                    total,
                })
            }),
            ..HistoryEntry::default()
        };
        app.history.push(entry);
    }
}

/// Puts a few cookies of two domains into the jar.
fn fill_cookie_jar(app: &mut App) {
    let now = now_ms() / 1000;
    let cookie = |name: &str, value: &str, domain: &str, expires: Option<i64>| Cookie {
        name: name.to_owned(),
        value: value.to_owned(),
        domain: domain.to_owned(),
        host_only: true,
        expires,
        ..Cookie::default()
    };
    let mut session = cookie("session", "9f8b2c4e1d7a4f0b8c3d", "httpbin.org", None);
    session.http_only = true;
    session.secure = true;
    let mut theme = cookie("theme", "dark", "httpbin.org", Some(now + 30 * 86_400));
    theme.host_only = false;
    let mut disabled_cookie = cookie("tracking", "off", "httpbin.org", Some(now + 86_400));
    disabled_cookie.enabled = false;
    app.ws.cookies = vec![
        session,
        theme,
        disabled_cookie,
        cookie("sid", "a1b2c3", "api.example.com", None),
        cookie("lang", "en", "api.example.com", Some(now + 3_600)),
    ];
}

/// Starts a drag of `dragged` and holds the pointer at `pos`.
fn drag_over(harness: &mut Harness<'_, App>, dragged: &Cell<Option<NodeId>>, pos: egui::Pos2) {
    let id = dragged.take().expect("setup chose the dragged request");
    egui::DragAndDrop::set_payload(&harness.ctx, id);
    harness.hover_at(pos);
}
