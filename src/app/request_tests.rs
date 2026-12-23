//! Request lifecycle regressions. Real loopback traffic for cancellation and rule snapshots,
//! deterministic channel messages for late delivery after tab changes.

use super::tests::{json_response, rule, temp_path, workspace_with_request};
use super::*;
use rustman_core::{Check, CheckKind, CheckSummary, Environment, ExtractSource};
use std::io::{Read, Write};
use std::net::TcpListener;

fn pending_app() -> (App, NodeId) {
    let (mut ws, id) = workspace_with_request(vec![]);
    ws.open_tabs = vec![id];
    ws.active_tab = Some(id);
    let mut app = App::with_workspace(ws, temp_path("in-flight"), vec![]);
    let entry = app.record_history(id, &app.prepare_request(id));
    app.tabs.entry(id).or_default().in_flight = Some(InFlight::new(&app.ws, id, entry));
    (app, id)
}

fn queue_response(app: &App, id: NodeId) {
    app.tx
        .send(SendMessage {
            id,
            generation: 0,
            result: Ok(json_response("{}")),
            extracted: vec![Ok(("secret".into(), "stale".into()))],
        })
        .unwrap();
}

#[test]
fn global_new_and_orphaned_history_do_not_borrow_collection_auth() {
    let (mut ws, id) = workspace_with_request(vec![]);
    let collection = ws.collections[0].id;
    ws.collections[0].auth.kind = AuthKind::Bearer;
    ws.collections[0].auth.bearer_token = "collection-only".into();
    let mut entry = HistoryEntry {
        source: Some(id),
        ..Default::default()
    };
    entry.request.url = "https://example.test/".into();
    let entry_id = entry.id;
    tree::remove(&mut ws.collections, id).unwrap();
    let mut app = App::with_workspace(ws, temp_path("draft-credentials"), vec![entry]);
    app.history_open(entry_id);
    let prepared = app.prepare_request(app.active_request().unwrap()).unwrap();
    assert!(!prepared
        .headers
        .iter()
        .any(|(key, _)| key.eq_ignore_ascii_case("authorization")));
    app.new_request_shortcut();
    let current_kind = |app: &App| {
        tree::find_request(&app.ws.collections, app.active_request().unwrap())
            .unwrap()
            .request
            .auth
            .kind
    };
    assert_eq!(current_kind(&app), AuthKind::None);
    // Explicitly choosing a collection in the tree still opts into its defaults.
    app.new_request_in(collection);
    assert_eq!(current_kind(&app), AuthKind::Inherit);
}

#[test]
fn closing_tab_aborts_connection_and_finishes_history() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let (mut ws, id) = workspace_with_request(vec![]);
    ws.settings.timeout_secs = 0;
    ws.open_tabs = vec![id];
    ws.active_tab = Some(id);
    tree::find_request_mut(&mut ws.collections, id)
        .unwrap()
        .request
        .url = format!("http://{}/waiting", listener.local_addr().unwrap());
    let mut app = App::with_workspace(ws, temp_path("close-active"), vec![]);
    app.send(id, &egui::Context::default());
    let (mut stream, _) = listener.accept().unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let mut byte = [0];
    assert_eq!(stream.read(&mut byte).unwrap(), 1);
    app.close_tab(id);
    assert!(!app.tabs.contains_key(&id));
    assert!(app.ws.open_tabs.is_empty());
    assert_eq!(app.history[0].error.as_deref(), Some("Cancelled"));
    let message = app.rx.recv_timeout(Duration::from_secs(3)).unwrap();
    assert_eq!(message.result, Err("Cancelled".into()));
    assert!(message.extracted.is_empty());
}

#[test]
fn cancelling_one_tab_does_not_interrupt_a_second_request_to_the_same_origin() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let (mut ws, first) = workspace_with_request(vec![]);
    let mut second_item = RequestItem::new("other");
    let second = second_item.id;
    let url = format!("http://{}/waiting", listener.local_addr().unwrap());
    second_item.request.url.clone_from(&url);
    ws.collections[0].items.push(Node::Request(second_item));
    tree::find_request_mut(&mut ws.collections, first)
        .unwrap()
        .request
        .url = url;
    ws.open_tabs = vec![first, second];
    let mut app = App::with_workspace(ws, temp_path("parallel"), vec![]);
    let ctx = egui::Context::default();
    let start = |app: &mut App, id| {
        app.send(id, &ctx);
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut buf = [0; 4096];
        assert_ne!(socket.read(&mut buf).unwrap(), 0);
        socket
    };
    let _waiting = start(&mut app, first);
    let mut other = start(&mut app, second);
    app.close_tab(first);
    other
        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\ndone")
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.tabs[&second].in_flight.is_some() {
        assert!(Instant::now() < deadline);
        app.poll_responses();
        std::thread::sleep(Duration::from_millis(5));
    }
    let reply = app.tabs[&second].result.as_ref().unwrap().as_ref().unwrap();
    assert_eq!(reply.body, b"done");
    assert_eq!(app.history[0].status, Some(200));
    assert_eq!(app.history[1].error.as_deref(), Some("Cancelled"));
}

#[test]
fn reply_after_cancellation_cannot_complete_a_subsequent_send() {
    let (mut app, id) = pending_app();
    queue_response(&app, id);
    app.cancel(id);
    let entry = app.record_history(id, &app.prepare_request(id));
    let rt = app.tabs.get_mut(&id).unwrap();
    rt.generation += 1;
    rt.in_flight = Some(InFlight::new(&app.ws, id, entry));
    app.poll_responses();
    assert!(app.tabs[&id].in_flight.is_some());
    assert!(app.tabs[&id].result.is_none());
    assert!(app.ws.collections[0].variables.is_empty());
    assert!(app.history[0].status.is_none() && app.history[0].error.is_none());
    assert_eq!(app.history[1].error.as_deref(), Some("Cancelled"));
    app.cancel_all();
}

#[test]
fn deleted_folder_cancels_descendant_and_late_message_is_ignored() {
    let (mut app, id) = pending_app();
    queue_response(&app, id);
    let collection = app.ws.collections[0].id;
    app.handle_sidebar(SidebarAction::Delete(collection), &egui::Context::default());
    app.poll_responses();
    assert_eq!(app.history[0].error.as_deref(), Some("Cancelled"));
    assert!(app.tabs.is_empty());
}

#[test]
fn reopening_after_crash_marks_only_unfinished_entries_interrupted() {
    let entries = vec![
        HistoryEntry::default(),
        HistoryEntry {
            status: Some(404),
            ..Default::default()
        },
        HistoryEntry {
            error: Some("Cancelled".into()),
            ..Default::default()
        },
    ];
    let app = App::with_workspace(Workspace::default(), temp_path("restart"), entries);
    assert_eq!(app.history[0].error.as_deref(), Some("Interrupted"));
    assert_eq!(app.history[1].status, Some(404));
    assert!(app.history[1].error.is_none());
    assert_eq!(app.history[2].error.as_deref(), Some("Cancelled"));
    assert!(app.history_dirty && app.save_at.is_some());
}

#[test]
fn response_uses_the_environment_rules_and_checks_from_send_time() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let (mut ws, id) = workspace_with_request(vec![rule("code", ExtractSource::Status, "")]);
    ws.environments = vec![Environment::new("dev"), Environment::new("prod")];
    ws.active_environment = Some(ws.environments[0].id);
    let req = &mut tree::find_request_mut(&mut ws.collections, id)
        .unwrap()
        .request;
    req.url = format!("http://{}/test", listener.local_addr().unwrap());
    req.checks = vec![
        Check::new(CheckKind::Status),
        Check::new(CheckKind::JsonExists),
    ];
    ws.settings.save_history = false;
    let mut app = App::with_workspace(ws, temp_path("snapshot"), vec![]);
    app.send(id, &egui::Context::default());
    let (mut socket, _) = listener.accept().unwrap();
    let mut buffer = [0; 4096];
    socket
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    assert_ne!(socket.read(&mut buffer).unwrap(), 0);
    app.ws.active_environment = Some(app.ws.environments[1].id);
    let req = &mut tree::find_request_mut(&mut app.ws.collections, id)
        .unwrap()
        .request;
    req.extract.clear();
    req.checks.clear();
    socket
        .write_all(b"HTTP/1.1 201 Created\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}")
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.tabs[&id].in_flight.is_some() {
        assert!(Instant::now() < deadline);
        app.poll_responses();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.history.is_empty());
    assert_eq!(app.ws.environments[0].variables[0].value, "201");
    assert!(app.ws.environments[1].variables.is_empty());
    assert!(app.ws.collections[0].variables.is_empty());
    let response = app.tabs[&id].result.as_ref().unwrap().as_ref().unwrap();
    assert_eq!(
        CheckSummary::from_results(&response.checks),
        Some(CheckSummary {
            passed: 1,
            total: 2
        })
    );
}

#[test]
fn removed_target_never_falls_back_to_another_environment_or_collection() {
    let (mut ws, id) = workspace_with_request(vec![]);
    let original = Environment::new("dev");
    let target = Some(VariableTarget::Environment(original.id));
    ws.environments.push(Environment::new("prod"));
    ws.active_environment = Some(ws.environments[0].id);
    let (set, failed) =
        apply_extractions(&mut ws, target, vec![Ok(("token".into(), "value".into()))]);
    assert!(set.is_empty() && failed.len() == 1);
    assert!(ws.collections[0].variables.is_empty());
    assert!(ws.environments[0].variables.is_empty());
    ws.active_environment = None;
    let target = VariableTarget::at_send(&ws, id);
    ws.collections.push(Folder::new_collection("elsewhere"));
    let elsewhere = ws.collections[1].id;
    assert!(tree::move_to(&mut ws.collections, id, Some(elsewhere), 0));
    ws.active_environment = Some(ws.environments[0].id);
    let (set, _) = apply_extractions(&mut ws, target, vec![Ok(("id".into(), "42".into()))]);
    assert_eq!(set, ["id"]);
    assert_eq!(ws.collections[0].variables[0].value, "42");
    assert!(ws.collections[1].variables.is_empty());
    assert!(ws.environments[0].variables.is_empty());
}

#[test]
fn rechecking_uses_the_previous_body_without_rerunning_extraction_or_touching_history() {
    let (mut ws, id) = workspace_with_request(vec![rule("secret", ExtractSource::Status, "")]);
    let req = &mut tree::find_request_mut(&mut ws.collections, id)
        .unwrap()
        .request;
    req.checks = vec![
        Check::new(CheckKind::Status),
        Check {
            path: "json.name".into(),
            expected: "Rustman".into(),
            ..Check::new(CheckKind::JsonValue)
        },
    ];
    let mut app = App::with_workspace(
        ws,
        temp_path("local-recheck"),
        vec![HistoryEntry::default()],
    );
    app.history[0].status = Some(200);
    app.history[0].checks = Some(CheckSummary {
        passed: 0,
        total: 1,
    });
    let original = app.history.clone();
    app.tabs.entry(id).or_default().result = Some(Ok(Arc::new(screenshots::json_response())));
    app.recheck(id, &egui::Context::default());
    // Changing the rules while the worker is in flight must not change its result.
    tree::find_request_mut(&mut app.ws.collections, id)
        .unwrap()
        .request
        .checks
        .clear();
    let deadline = Instant::now() + Duration::from_secs(3);
    while app.tabs[&id].recheck.is_some() {
        assert!(Instant::now() < deadline);
        app.poll_responses();
        std::thread::yield_now();
    }
    let rt = &app.tabs[&id];
    let response = rt.result.as_ref().unwrap().as_ref().unwrap();
    assert_eq!(
        CheckSummary::from_results(&response.checks),
        Some(CheckSummary {
            passed: 2,
            total: 2
        })
    );
    assert!(rt.in_flight.is_none());
    assert_eq!(app.history, original);
    assert!(app.ws.collections[0].variables.is_empty());
    assert!(app.ws.cookies.is_empty());
}

#[test]
fn starting_a_new_request_drops_stale_rechecks_even_if_preparation_fails() {
    let (mut ws, id) = workspace_with_request(vec![]);
    tree::find_request_mut(&mut ws.collections, id)
        .unwrap()
        .request
        .url
        .clear();
    let mut app = App::with_workspace(ws, temp_path("stale-recheck"), vec![]);
    let (tx, rx) = channel();
    app.tabs.entry(id).or_default().recheck = Some(rx);
    app.send(id, &egui::Context::default());
    assert!(tx.send(Vec::new()).is_err());
    app.poll_responses();
    assert!(matches!(app.tabs[&id].result, Some(Err(_))));
    assert!(app.history[0].checks.is_none());
}

#[test]
fn check_summary_in_history_belongs_to_the_original_send() {
    let (mut app, id) = pending_app();
    let mut response = json_response("{}");
    engine::checks::evaluate(
        &mut response,
        &[
            Check::new(CheckKind::Status),
            Check::new(CheckKind::JsonExists),
        ],
        &[],
    );
    app.tx
        .send(SendMessage {
            id,
            generation: 0,
            result: Ok(response),
            extracted: vec![],
        })
        .unwrap();
    app.poll_responses();
    assert_eq!(
        app.history[0].checks,
        Some(CheckSummary {
            passed: 1,
            total: 2
        })
    );
    assert!(app.history_dirty);
}
