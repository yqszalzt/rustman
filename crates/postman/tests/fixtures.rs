use rustman_core::{
    ApiKeyLocation, Auth, AuthKind, BodyKind, ExtractSource, Extraction, FieldKind, Folder,
    KeyValue, Method, Node, NodeId, RawLang, RequestItem,
};
use rustman_postman::{export_collection, import_collection};
use serde_json::{json, Value};

const FULL: &str = r#"{
  "info": {
    "_postman_id": "11111111-2222-3333-4444-555555555555",
    "name": "Shop",
    "schema": "https://schema.getpostman.com/json/collection/v2.1.0/collection.json"
  },
  "auth": {
    "type": "bearer",
    "bearer": [{"key": "token", "value": "abc", "type": "string"}]
  },
  "variable": [
    {"key": "baseUrl", "value": "https://api.example.com"},
    {"key": "retries", "value": 3, "disabled": true}
  ],
  "item": [
    {
      "name": "Orders",
      "item": [
        {
          "name": "Create order",
          "request": {
            "method": "POST",
            "header": [
              {"key": "Content-Type", "value": "application/json"},
              {"key": "X-Debug", "value": "1", "disabled": true, "description": "debug flag"}
            ],
            "url": {
              "raw": "https://api.example.com/orders?a=1",
              "query": [
                {"key": "a", "value": "1"},
                {"key": "b", "value": "2", "disabled": true}
              ]
            },
            "body": {"mode": "raw", "raw": "{\"item\": 1}", "options": {"raw": {"language": "json"}}}
          }
        },
        {"name": "Plain", "request": "https://example.com/plain?x=1"},
        {
          "name": "Update",
          "request": {
            "method": "PUT",
            "url": "https://api.example.com/users/1",
            "body": {"mode": "urlencoded", "urlencoded": [
              {"key": "name", "value": "Bob"},
              {"key": "note", "value": "hi", "disabled": true}
            ]}
          }
        },
        {
          "name": "Upload",
          "request": {
            "method": "POST",
            "url": "https://api.example.com/upload",
            "body": {"mode": "formdata", "formdata": [
              {"key": "title", "value": "x", "type": "text"},
              {"key": "file", "src": "a.png", "type": "file"}
            ]}
          }
        }
      ]
    },
    {
      "name": "Basic",
      "request": {
        "method": "GET",
        "url": "https://api.example.com/basic",
        "auth": {"type": "basic", "basic": [
          {"key": "username", "value": "user"},
          {"key": "password", "value": "pass"}
        ]}
      }
    },
    {
      "name": "Key in query",
      "request": {
        "method": "GET",
        "url": "https://api.example.com/key",
        "auth": {"type": "apikey", "apikey": [
          {"key": "key", "value": "api_key"},
          {"key": "value", "value": "secret"},
          {"key": "in", "value": "query"}
        ]}
      }
    },
    {
      "name": "No auth",
      "request": {"method": "GET", "url": "https://api.example.com/none", "auth": {"type": "noauth"}}
    },
    {
      "name": "OAuth",
      "request": {"method": "GET", "url": "https://api.example.com/oauth", "auth": {"type": "oauth2", "oauth2": []}}
    }
  ]
}"#;

fn kv(key: &str, value: &str, enabled: bool, description: &str) -> KeyValue {
    KeyValue {
        enabled,
        key: key.into(),
        value: value.into(),
        description: description.into(),
        ..KeyValue::default()
    }
}

fn as_folder(node: &Node) -> &Folder {
    match node {
        Node::Folder(folder) => folder,
        Node::Request(_) => panic!("expected a folder"),
    }
}

fn as_request(node: &Node) -> &RequestItem {
    match node {
        Node::Request(item) => item,
        Node::Folder(_) => panic!("expected a request"),
    }
}

fn zero_ids(folder: &mut Folder) {
    folder.id = NodeId::nil();
    for node in &mut folder.items {
        match node {
            Node::Folder(child) => zero_ids(child),
            Node::Request(item) => item.id = NodeId::nil(),
        }
    }
}

#[test]
fn full_fixture_maps_every_field() {
    let col = import_collection(FULL).expect("fixture imports");

    assert_eq!(col.name, "Shop");
    assert!(col.expanded);
    assert_eq!(
        col.auth,
        Auth {
            kind: AuthKind::Bearer,
            bearer_token: "abc".into(),
            ..Auth::default()
        }
    );
    assert_eq!(
        col.variables,
        vec![
            kv("baseUrl", "https://api.example.com", true, ""),
            kv("retries", "3", false, ""),
        ]
    );
    assert_eq!(col.items.len(), 5);

    let orders = as_folder(&col.items[0]);
    assert_eq!(orders.name, "Orders");
    assert_eq!(orders.auth, Auth::default());
    assert!(!orders.expanded);
    assert!(orders.variables.is_empty());
    assert_eq!(orders.items.len(), 4);

    let create = as_request(&orders.items[0]);
    assert_eq!(create.name, "Create order");
    assert_eq!(create.request.method, Method::Post);
    assert_eq!(create.request.url, "https://api.example.com/orders?a=1");
    assert_eq!(
        create.request.params,
        vec![kv("a", "1", true, ""), kv("b", "2", false, "")]
    );
    assert_eq!(
        create.request.headers,
        vec![
            kv("Content-Type", "application/json", true, ""),
            kv("X-Debug", "1", false, "debug flag"),
        ]
    );
    assert_eq!(create.request.auth, Auth::default());
    assert_eq!(create.request.body.kind, BodyKind::Raw);
    assert_eq!(create.request.body.raw, "{\"item\": 1}");
    assert_eq!(create.request.body.raw_lang, RawLang::Json);
    assert!(create.request.body.urlencoded.is_empty());
    assert!(create.request.body.form_data.is_empty());

    let plain = as_request(&orders.items[1]);
    assert_eq!(plain.name, "Plain");
    assert_eq!(plain.request.method, Method::Get);
    assert_eq!(plain.request.url, "https://example.com/plain?x=1");
    assert_eq!(plain.request.params, vec![kv("x", "1", true, "")]);
    assert!(plain.request.headers.is_empty());
    assert_eq!(plain.request.auth, Auth::default());
    assert_eq!(plain.request.body.kind, BodyKind::None);

    let update = as_request(&orders.items[2]);
    assert_eq!(update.name, "Update");
    assert_eq!(update.request.method, Method::Put);
    assert_eq!(update.request.url, "https://api.example.com/users/1");
    assert!(update.request.params.is_empty());
    assert_eq!(update.request.body.kind, BodyKind::UrlEncoded);
    assert_eq!(
        update.request.body.urlencoded,
        vec![kv("name", "Bob", true, ""), kv("note", "hi", false, "")]
    );

    let upload = as_request(&orders.items[3]);
    assert_eq!(upload.name, "Upload");
    assert_eq!(upload.request.method, Method::Post);
    assert_eq!(upload.request.body.kind, BodyKind::FormData);
    assert_eq!(
        upload.request.body.form_data,
        vec![
            kv("title", "x", true, ""),
            KeyValue {
                kind: FieldKind::File,
                ..kv("file", "a.png", true, "")
            },
        ]
    );

    let basic = as_request(&col.items[1]);
    assert_eq!(basic.name, "Basic");
    assert_eq!(
        basic.request.auth,
        Auth {
            kind: AuthKind::Basic,
            basic_username: "user".into(),
            basic_password: "pass".into(),
            ..Auth::default()
        }
    );

    let key = as_request(&col.items[2]);
    assert_eq!(key.name, "Key in query");
    assert_eq!(
        key.request.auth,
        Auth {
            kind: AuthKind::ApiKey,
            api_key_name: "api_key".into(),
            api_key_value: "secret".into(),
            api_key_location: ApiKeyLocation::Query,
            ..Auth::default()
        }
    );

    let no_auth = as_request(&col.items[3]);
    assert_eq!(no_auth.name, "No auth");
    assert_eq!(no_auth.request.auth, Auth::none());

    let oauth = as_request(&col.items[4]);
    assert_eq!(oauth.name, "OAuth");
    assert_eq!(oauth.request.auth, Auth::none());
}

#[test]
fn v20_bearer_object_map_is_read() {
    let json = r#"{"info":{"name":"v2"},"item":[{"name":"r","request":{"method":"GET","url":"http://h/","auth":{"type":"bearer","bearer":{"token":"t"}}}}]}"#;
    let col = import_collection(json).expect("fixture imports");
    assert_eq!(
        as_request(&col.items[0]).request.auth,
        Auth {
            kind: AuthKind::Bearer,
            bearer_token: "t".into(),
            ..Auth::default()
        }
    );
}

#[test]
fn url_object_without_raw_is_built_from_parts() {
    let json = r#"{"info":{"name":"u"},"item":[{"name":"r","request":{"method":"GET","url":{"protocol":"https","host":["api","x","com"],"path":["v1","u"]}}}]}"#;
    let col = import_collection(json).expect("fixture imports");
    assert_eq!(
        as_request(&col.items[0]).request.url,
        "https://api.x.com/v1/u"
    );
}

#[test]
fn url_object_with_port_and_object_path_parts() {
    let json = r#"{"info":{"name":"p"},"item":[{"name":"r","request":{"method":"GET","url":{"protocol":"http","host":["localhost"],"port":"8080","path":["a",{"type":"string","value":"b"}]}}}]}"#;
    let col = import_collection(json).expect("fixture imports");
    assert_eq!(
        as_request(&col.items[0]).request.url,
        "http://localhost:8080/a/b"
    );
}

#[test]
fn url_object_with_numeric_port() {
    let json = r#"{"info":{"name":"p"},"item":[{"name":"r","request":{"method":"GET","url":{"protocol":"http","host":["localhost"],"port":8080,"path":["a",{"type":"string","value":"b"}]}}}]}"#;
    let col = import_collection(json).expect("fixture imports");
    assert_eq!(
        as_request(&col.items[0]).request.url,
        "http://localhost:8080/a/b"
    );
}

#[test]
fn graphql_body_becomes_raw_json() {
    let json = r#"{"info":{"name":"g"},"item":[{"name":"q","request":{"method":"POST","url":"http://h/graphql","body":{"mode":"graphql","graphql":{"query":"{ me { id } }","variables":"{\"id\": 1}"}}}}]}"#;
    let col = import_collection(json).expect("fixture imports");
    let body = &as_request(&col.items[0]).request.body;
    assert_eq!(body.kind, BodyKind::Raw);
    assert_eq!(body.raw_lang, RawLang::Json);
    assert!(body.raw.contains("\"query\""));
}

#[test]
fn invalid_roots_are_rejected() {
    assert_eq!(
        import_collection("[]").expect_err("array root is rejected"),
        "Not a Postman collection (v2.0/v2.1)"
    );
    assert_eq!(
        import_collection("{}").expect_err("empty object is rejected"),
        "Not a Postman collection (v2.0/v2.1)"
    );
    let err = import_collection("nope").expect_err("invalid JSON is rejected");
    assert!(err.starts_with("Not valid JSON: "), "got: {err}");
}

#[test]
fn export_then_import_roundtrips() {
    let mut original = import_collection(FULL).expect("fixture imports");
    let exported = export_collection(&original);
    let mut back = import_collection(&exported).expect("exported collection imports");
    zero_ids(&mut original);
    zero_ids(&mut back);
    assert_eq!(back, original);
}

fn rule(variable: &str, source: ExtractSource, path: &str) -> Extraction {
    Extraction {
        variable: variable.into(),
        source,
        path: path.into(),
        ..Extraction::default()
    }
}

#[test]
fn file_rows_keep_their_source_as_value() {
    let json = r#"{"info":{"name":"f"},"item":[{"name":"up","request":{"method":"POST","url":"http://h/up","body":{"mode":"formdata","formdata":[
        {"key":"doc","type":"file","src":"/tmp/a.png","description":"scan"},
        {"key":"many","type":"file","src":["/x/one.txt","/x/two.txt"]},
        {"key":"none","type":"file"}
    ]}}}]}"#;
    let col = import_collection(json).expect("fixture imports");
    let body = &as_request(&col.items[0]).request.body;
    assert_eq!(body.kind, BodyKind::FormData);
    assert_eq!(
        body.form_data,
        vec![
            KeyValue {
                kind: FieldKind::File,
                ..kv("doc", "/tmp/a.png", true, "scan")
            },
            KeyValue {
                kind: FieldKind::File,
                ..kv("many", "/x/one.txt", true, "")
            },
            KeyValue {
                kind: FieldKind::File,
                ..kv("none", "", true, "")
            },
        ]
    );
}

#[test]
fn file_row_exports_as_file_type_with_src() {
    let mut col = Folder::new_collection("F");
    let mut item = RequestItem::new("Upload");
    item.request.method = Method::Post;
    item.request.body.kind = BodyKind::FormData;
    item.request.body.form_data = vec![
        KeyValue {
            kind: FieldKind::File,
            ..kv("doc", "/tmp/a.png", true, "scan")
        },
        kv("title", "x", true, ""),
    ];
    col.items.push(Node::Request(item));
    let exported: Value = serde_json::from_str(&export_collection(&col)).expect("export is JSON");
    assert_eq!(
        exported["item"][0]["request"]["body"]["formdata"],
        json!([
            {"key": "doc", "src": "/tmp/a.png", "type": "file", "description": "scan"},
            {"key": "title", "value": "x", "type": "text"},
        ])
    );
}

#[test]
fn file_body_imports_as_binary() {
    let json = r#"{"info":{"name":"b"},"item":[
      {"name":"Put","request":{"method":"PUT","url":"http://h/u","body":{"mode":"file","file":{"src":"/data/body.json"}}}},
      {"name":"Empty","request":{"method":"PUT","url":"http://h/e","body":{"mode":"file","file":{}}}}
    ]}"#;
    let col = import_collection(json).expect("fixture imports");
    let body = &as_request(&col.items[0]).request.body;
    assert_eq!(body.kind, BodyKind::Binary);
    assert_eq!(body.binary_path, "/data/body.json");
    let empty = &as_request(&col.items[1]).request.body;
    assert_eq!(empty.kind, BodyKind::Binary);
    assert_eq!(empty.binary_path, "");
}

#[test]
fn binary_body_exports_and_roundtrips() {
    let mut col = Folder::new_collection("B");
    let mut item = RequestItem::new("Put");
    item.request.method = Method::Put;
    item.request.url = "http://h/u".into();
    item.request.body.kind = BodyKind::Binary;
    item.request.body.binary_path = "/data/body.json".into();
    col.items.push(Node::Request(item));
    let text = export_collection(&col);
    let exported: Value = serde_json::from_str(&text).expect("export is JSON");
    assert_eq!(
        exported["item"][0]["request"]["body"],
        json!({"mode": "file", "file": {"src": "/data/body.json"}})
    );
    let back = import_collection(&text).expect("exported collection imports");
    assert_eq!(
        as_request(&back.items[0]).request.body,
        as_request(&col.items[0]).request.body
    );
}

#[test]
fn test_script_rules_are_imported() {
    let json = r#"{"info":{"name":"s"},"item":[{"name":"Login","request":{"method":"POST","url":"http://h/login"},"event":[
      {"listen":"prerequest","script":{"type":"text/javascript","exec":["pm.environment.set('pre', pm.response.code);"]}},
      {"listen":"test","script":{"type":"text/javascript","exec":[
        "var data = pm.response.json();",
        "pm.environment.set('token', pm.response.json().data.token);",
        "pm.collectionVariables.set('first', pm.response.json().items[0].id);",
        "pm.globals.set('ct', pm.response.headers.get('Content-Type'));",
        "postman.setEnvironmentVariable('sid', pm.cookies.get('sid'));",
        "pm.environment.set('code', pm.response.code);",
        "pm.environment.set('status', responseCode.code);",
        "pm.environment.set('whole', pm.response.json());",
        "pm.environment.set('name', data.user.name);",
        "var body = JSON.parse(responseBody);",
        "pm.environment.set(\"alias\", body[\"list\"][0]);",
        "console.log('done');"
      ]}}
    ]}]}"#;
    let col = import_collection(json).expect("fixture imports");
    assert_eq!(
        as_request(&col.items[0]).request.extract,
        vec![
            rule("token", ExtractSource::JsonBody, "data.token"),
            rule("first", ExtractSource::JsonBody, "items[0].id"),
            rule("ct", ExtractSource::Header, "Content-Type"),
            rule("sid", ExtractSource::Cookie, "sid"),
            rule("code", ExtractSource::Status, ""),
            rule("status", ExtractSource::Status, ""),
            rule("whole", ExtractSource::JsonBody, ""),
            rule("name", ExtractSource::JsonBody, "user.name"),
            rule("alias", ExtractSource::JsonBody, "[\"list\"][0]"),
        ]
    );
}

#[test]
fn extraction_rules_export_as_test_event() {
    let mut col = Folder::new_collection("E");
    let mut item = RequestItem::new("Login");
    item.request.extract = vec![
        rule("token", ExtractSource::JsonBody, "data.token"),
        rule("whole", ExtractSource::JsonBody, ""),
        rule("first", ExtractSource::JsonBody, "[0].id"),
        rule("ct", ExtractSource::Header, "Content-Type"),
        rule("sid", ExtractSource::Cookie, "sid"),
        rule("code", ExtractSource::Status, ""),
        Extraction {
            enabled: false,
            ..rule("off", ExtractSource::Status, "")
        },
        Extraction::default(),
    ];
    col.items.push(Node::Request(item));
    col.items.push(Node::Request(RequestItem::new("Plain")));
    let exported: Value = serde_json::from_str(&export_collection(&col)).expect("export is JSON");
    assert_eq!(
        exported["item"][0]["event"],
        json!([{
            "listen": "test",
            "script": {"type": "text/javascript", "exec": [
                "pm.environment.set(\"token\", pm.response.json().data.token);",
                "pm.environment.set(\"whole\", pm.response.json());",
                "pm.environment.set(\"first\", pm.response.json()[0].id);",
                "pm.environment.set(\"ct\", pm.response.headers.get(\"Content-Type\"));",
                "pm.environment.set(\"sid\", pm.cookies.get(\"sid\"));",
                "pm.environment.set(\"code\", pm.response.code);",
            ]}
        }])
    );
    assert!(exported["item"][1].get("event").is_none());
}

#[test]
fn extraction_rules_roundtrip_through_export() {
    let mut col = Folder::new_collection("R");
    let mut item = RequestItem::new("Login");
    item.request.extract = vec![
        rule("token", ExtractSource::JsonBody, "data.token"),
        rule("first", ExtractSource::JsonBody, "[0].id"),
        rule("whole", ExtractSource::JsonBody, ""),
        rule("ct", ExtractSource::Header, "Content-Type"),
        rule("sid", ExtractSource::Cookie, "sid"),
        rule("code", ExtractSource::Status, ""),
    ];
    col.items.push(Node::Request(item));
    let back = import_collection(&export_collection(&col)).expect("exported collection imports");
    assert_eq!(
        as_request(&back.items[0]).request.extract,
        as_request(&col.items[0]).request.extract
    );
}

#[test]
fn json_paths_must_follow_the_grammar() {
    let json = r#"{"info":{"name":"g"},"item":[{"name":"Login","request":{"method":"POST","url":"http://h/login"},"event":[
      {"listen":"test","script":{"type":"text/javascript","exec":[
        "pm.environment.set('bad1', pm.response.json().token + \"x\");",
        "var d = pm.response.json();",
        "pm.environment.set('bad2', d.id.toString());",
        "pm.environment.set('good1', pm.response.json().data.items[0][\"id\"]);",
        "pm.environment.set('good2', pm.response.json()[0].a);",
        "pm.environment.set('good3', d.a.b);"
      ]}}
    ]}]}"#;
    let col = import_collection(json).expect("fixture imports");
    assert_eq!(
        as_request(&col.items[0]).request.extract,
        vec![
            rule("good1", ExtractSource::JsonBody, "data.items[0][\"id\"]"),
            rule("good2", ExtractSource::JsonBody, "[0].a"),
            rule("good3", ExtractSource::JsonBody, "a.b"),
        ]
    );
}

#[test]
fn quoted_names_roundtrip_with_escapes() {
    let mut col = Folder::new_collection("Q");
    let mut item = RequestItem::new("Login");
    item.request.extract = vec![rule("a\"b", ExtractSource::Header, "X\\Y")];
    col.items.push(Node::Request(item));
    let text = export_collection(&col);
    let exported: Value = serde_json::from_str(&text).expect("export is JSON");
    assert_eq!(
        exported["item"][0]["event"][0]["script"]["exec"][0],
        json!("pm.environment.set(\"a\\\"b\", pm.response.headers.get(\"X\\\\Y\"));")
    );
    let back = import_collection(&text).expect("exported collection imports");
    assert_eq!(
        as_request(&back.items[0]).request.extract,
        vec![rule("a\"b", ExtractSource::Header, "X\\Y")]
    );
}

#[test]
fn rules_without_variable_are_not_exported() {
    let mut col = Folder::new_collection("N");
    let mut item = RequestItem::new("Login");
    item.request.extract = vec![
        rule("", ExtractSource::Header, "X"),
        rule("  ", ExtractSource::Status, ""),
    ];
    col.items.push(Node::Request(item));
    let exported: Value = serde_json::from_str(&export_collection(&col)).expect("export is JSON");
    assert!(exported["item"][0].get("event").is_none());
}

#[test]
fn rustman_checks_survive_export_and_reimport_as_an_extension() {
    use rustman_core::{Check, CheckKind};
    let mut col = Folder::new_collection("Checks");
    let mut item = RequestItem::new("Read");
    item.request.url = "https://example.test/items".into();
    let checks = vec![
        Check::new(CheckKind::Status),
        Check {
            enabled: false,
            kind: CheckKind::JsonValue,
            path: "data[0].name".into(),
            expected: "Иван".into(),
        },
    ];
    item.request.checks = checks.clone();
    col.items.push(Node::Request(item));
    let json = export_collection(&col);
    let back = import_collection(&json).unwrap();
    let Node::Request(item) = &back.items[0] else {
        panic!("missing request")
    };
    assert_eq!(item.request.checks, checks);
}
