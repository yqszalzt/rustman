use rustman_core::{
    new_id, Auth, AuthKind, Body, BodyKind, Check, CheckKind, Environment, Folder, KeyValue,
    Method, Node, RequestData, RequestItem, Settings, Workspace,
};

fn request(name: &str, request: RequestData) -> Node {
    Node::Request(RequestItem {
        id: new_id(),
        name: name.to_string(),
        request,
    })
}

pub fn sample_workspace() -> Workspace {
    let mut basics = Folder::new_folder("Basics");
    basics.items.push(request(
        "List query",
        RequestData {
            method: Method::Get,
            url: "{{baseUrl}}/get?hello=world".to_string(),
            params: vec![KeyValue::new("hello", "world")],
            checks: vec![Check::new(CheckKind::Status)],
            ..RequestData::default()
        },
    ));
    basics.items.push(request(
        "Create JSON",
        RequestData {
            method: Method::Post,
            url: "{{baseUrl}}/post".to_string(),
            checks: vec![
                Check::new(CheckKind::Status),
                Check::new(CheckKind::HeaderContains),
                Check {
                    path: "json.name".into(),
                    expected: "Rustman".into(),
                    ..Check::new(CheckKind::JsonValue)
                },
            ],
            body: Body {
                kind: BodyKind::Raw,
                raw: r#"{
  "name": "Rustman",
  "fast": true
}"#
                .to_string(),
                ..Body::default()
            },
            ..RequestData::default()
        },
    ));
    basics.items.push(request(
        "Update form",
        RequestData {
            method: Method::Put,
            url: "{{baseUrl}}/put".to_string(),
            body: Body {
                kind: BodyKind::UrlEncoded,
                urlencoded: vec![KeyValue::new("id", "1"), KeyValue::new("status", "active")],
                ..Body::default()
            },
            ..RequestData::default()
        },
    ));
    basics.items.push(request(
        "Delete item",
        RequestData {
            method: Method::Delete,
            url: "{{baseUrl}}/delete".to_string(),
            ..RequestData::default()
        },
    ));

    let mut auth = Folder::new_folder("Auth");
    auth.auth = Auth {
        kind: AuthKind::Bearer,
        bearer_token: "my-secret-token".to_string(),
        ..Auth::default()
    };
    auth.items.push(request(
        "Bearer (inherited)",
        RequestData {
            method: Method::Get,
            url: "{{baseUrl}}/bearer".to_string(),
            ..RequestData::default()
        },
    ));
    auth.items.push(request(
        "Basic auth",
        RequestData {
            method: Method::Get,
            url: "{{baseUrl}}/basic-auth/user/passwd".to_string(),
            auth: Auth {
                kind: AuthKind::Basic,
                basic_username: "user".to_string(),
                basic_password: "passwd".to_string(),
                ..Auth::default()
            },
            ..RequestData::default()
        },
    ));

    let mut collection = Folder::new_collection("Sample API");
    collection
        .variables
        .push(KeyValue::new("baseUrl", "https://httpbin.org"));
    collection.items.push(Node::Folder(basics));
    collection.items.push(Node::Folder(auth));

    let mut environment = Environment::new("httpbin");
    environment
        .variables
        .push(KeyValue::new("baseUrl", "https://httpbin.org"));

    Workspace {
        collections: vec![collection],
        environments: vec![environment],
        active_environment: None,
        settings: Settings::default(),
        open_tabs: Vec::new(),
        active_tab: None,
        cookies: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustman_core::NodeId;
    use std::collections::HashSet;

    fn collect_requests<'a>(nodes: &'a [Node], out: &mut Vec<(NodeId, &'a RequestItem)>) {
        for node in nodes {
            match node {
                Node::Folder(folder) => collect_requests(&folder.items, out),
                Node::Request(item) => out.push((item.id, item)),
            }
        }
    }

    #[test]
    fn sample_has_collection_requests_and_unique_ids() {
        let ws = sample_workspace();
        assert!(!ws.collections.is_empty());
        assert!(ws.active_environment.is_none());

        let mut requests = Vec::new();
        let mut ids = HashSet::new();
        for collection in &ws.collections {
            ids.insert(collection.id);
            collect_requests(&collection.items, &mut requests);
        }
        for env in &ws.environments {
            ids.insert(env.id);
        }
        assert!(requests.len() >= 6);
        for (id, item) in &requests {
            assert!(ids.insert(*id), "duplicate id for {}", item.name);
            assert!(
                item.request.url.contains("{{baseUrl}}"),
                "{} has no baseUrl",
                item.name
            );
        }
    }
}
