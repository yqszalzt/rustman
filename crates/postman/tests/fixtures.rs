use rustman_core::{
    ApiKeyLocation, Auth, AuthKind, BodyKind, Folder, KeyValue, Method, Node, NodeId, RawLang,
    RequestItem,
};
use rustman_postman::{export_collection, import_collection};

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
        vec![kv("title", "x", true, "")]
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
