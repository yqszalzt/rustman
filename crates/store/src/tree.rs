use rustman_core::{new_id, Folder, Node, NodeId, RequestItem};

pub enum NodeRef<'a> {
    Folder(&'a Folder),
    Request(&'a RequestItem),
}

pub fn find(cols: &[Folder], id: NodeId) -> Option<NodeRef<'_>> {
    if let Some(col) = cols.iter().find(|c| c.id == id) {
        return Some(NodeRef::Folder(col));
    }
    cols.iter().find_map(|col| find_in(&col.items, id))
}

fn find_in(items: &[Node], id: NodeId) -> Option<NodeRef<'_>> {
    items.iter().find_map(|node| match node {
        Node::Folder(folder) if folder.id == id => Some(NodeRef::Folder(folder)),
        Node::Request(request) if request.id == id => Some(NodeRef::Request(request)),
        Node::Folder(folder) => find_in(&folder.items, id),
        Node::Request(_) => None,
    })
}

pub fn find_folder(cols: &[Folder], id: NodeId) -> Option<&Folder> {
    match find(cols, id)? {
        NodeRef::Folder(folder) => Some(folder),
        NodeRef::Request(_) => None,
    }
}

pub fn find_folder_mut(cols: &mut [Folder], id: NodeId) -> Option<&mut Folder> {
    if let Some(pos) = cols.iter().position(|c| c.id == id) {
        return cols.get_mut(pos);
    }
    cols.iter_mut()
        .find_map(|col| find_folder_mut_in(&mut col.items, id))
}

fn find_folder_mut_in(items: &mut [Node], id: NodeId) -> Option<&mut Folder> {
    for node in items {
        if let Node::Folder(folder) = node {
            if folder.id == id {
                return Some(folder);
            }
            if let Some(found) = find_folder_mut_in(&mut folder.items, id) {
                return Some(found);
            }
        }
    }
    None
}

pub fn find_request(cols: &[Folder], id: NodeId) -> Option<&RequestItem> {
    match find(cols, id)? {
        NodeRef::Request(request) => Some(request),
        NodeRef::Folder(_) => None,
    }
}

pub fn find_request_mut(cols: &mut [Folder], id: NodeId) -> Option<&mut RequestItem> {
    cols.iter_mut()
        .find_map(|col| find_request_mut_in(&mut col.items, id))
}

fn find_request_mut_in(items: &mut [Node], id: NodeId) -> Option<&mut RequestItem> {
    for node in items {
        match node {
            Node::Folder(folder) => {
                if let Some(found) = find_request_mut_in(&mut folder.items, id) {
                    return Some(found);
                }
            }
            Node::Request(request) => {
                if request.id == id {
                    return Some(request);
                }
            }
        }
    }
    None
}

pub fn ancestors(cols: &[Folder], id: NodeId) -> Option<Vec<&Folder>> {
    for col in cols {
        if col.id == id {
            return Some(Vec::new());
        }
        let mut path = vec![col];
        if collect_ancestors(&col.items, id, &mut path) {
            return Some(path);
        }
    }
    None
}

fn collect_ancestors<'a>(items: &'a [Node], id: NodeId, path: &mut Vec<&'a Folder>) -> bool {
    for node in items {
        match node {
            Node::Folder(folder) => {
                if folder.id == id {
                    return true;
                }
                path.push(folder);
                if collect_ancestors(&folder.items, id, path) {
                    return true;
                }
                path.pop();
            }
            Node::Request(request) => {
                if request.id == id {
                    return true;
                }
            }
        }
    }
    false
}

pub fn collection_of(cols: &[Folder], id: NodeId) -> Option<&Folder> {
    cols.iter()
        .find(|c| c.id == id || find_in(&c.items, id).is_some())
}

pub fn add_child(cols: &mut [Folder], parent: NodeId, node: Node) -> bool {
    match find_folder_mut(cols, parent) {
        Some(folder) => {
            folder.items.push(node);
            folder.expanded = true;
            true
        }
        None => false,
    }
}

pub fn remove(cols: &mut Vec<Folder>, id: NodeId) -> Option<Node> {
    if let Some(pos) = cols.iter().position(|c| c.id == id) {
        return Some(Node::Folder(cols.remove(pos)));
    }
    cols.iter_mut()
        .find_map(|col| remove_from(&mut col.items, id))
}

fn remove_from(items: &mut Vec<Node>, id: NodeId) -> Option<Node> {
    if let Some(pos) = items.iter().position(|n| n.id() == id) {
        return Some(items.remove(pos));
    }
    items.iter_mut().find_map(|node| match node {
        Node::Folder(folder) => remove_from(&mut folder.items, id),
        Node::Request(_) => None,
    })
}

pub fn duplicate(cols: &mut Vec<Folder>, id: NodeId) -> Option<NodeId> {
    if let Some(pos) = cols.iter().position(|c| c.id == id) {
        let mut copy = cols[pos].clone();
        reassign_folder_ids(&mut copy);
        copy.name = format!("{} Copy", copy.name);
        let new_id = copy.id;
        cols.insert(pos + 1, copy);
        return Some(new_id);
    }
    cols.iter_mut()
        .find_map(|col| duplicate_in(&mut col.items, id))
}

fn duplicate_in(items: &mut Vec<Node>, id: NodeId) -> Option<NodeId> {
    if let Some(pos) = items.iter().position(|n| n.id() == id) {
        let mut copy = items[pos].clone();
        reassign_ids(&mut copy);
        match &mut copy {
            Node::Folder(folder) => folder.name = format!("{} Copy", folder.name),
            Node::Request(request) => request.name = format!("{} Copy", request.name),
        }
        let new_id = copy.id();
        items.insert(pos + 1, copy);
        return Some(new_id);
    }
    items.iter_mut().find_map(|node| match node {
        Node::Folder(folder) => duplicate_in(&mut folder.items, id),
        Node::Request(_) => None,
    })
}

pub fn rename(cols: &mut [Folder], id: NodeId, name: &str) -> bool {
    let name = name.trim();
    if name.is_empty() {
        return false;
    }
    if let Some(folder) = find_folder_mut(cols, id) {
        folder.name = name.to_string();
        return true;
    }
    match find_request_mut(cols, id) {
        Some(request) => {
            request.name = name.to_string();
            true
        }
        None => false,
    }
}

pub fn move_by(cols: &mut Vec<Folder>, id: NodeId, delta: i32) -> bool {
    if let Some(pos) = cols.iter().position(|c| c.id == id) {
        return shift(cols, pos, delta);
    }
    cols.iter_mut()
        .find_map(|col| move_in_items(&mut col.items, id, delta))
        .unwrap_or(false)
}

fn move_in_items(items: &mut Vec<Node>, id: NodeId, delta: i32) -> Option<bool> {
    if let Some(pos) = items.iter().position(|n| n.id() == id) {
        return Some(shift(items, pos, delta));
    }
    items.iter_mut().find_map(|node| match node {
        Node::Folder(folder) => move_in_items(&mut folder.items, id, delta),
        Node::Request(_) => None,
    })
}

fn shift<T>(list: &mut Vec<T>, pos: usize, delta: i32) -> bool {
    let last = list.len() - 1;
    let target = (pos as i64 + i64::from(delta)).clamp(0, last as i64) as usize;
    if target == pos {
        return false;
    }
    let item = list.remove(pos);
    list.insert(target, item);
    true
}

/// Moves `id` into `parent` (None = top level) at drop slot `index` (0..=len, counted before removal).
pub fn move_to(cols: &mut Vec<Folder>, id: NodeId, parent: Option<NodeId>, index: usize) -> bool {
    match parent {
        None => move_collection(cols, id, index),
        Some(target) => move_node(cols, id, target, index),
    }
}

fn move_collection(cols: &mut Vec<Folder>, id: NodeId, index: usize) -> bool {
    let Some(from) = cols.iter().position(|c| c.id == id) else {
        return false;
    };
    let Some(to) = slot_after_move(cols.len(), from, index) else {
        return false;
    };
    let folder = cols.remove(from);
    cols.insert(to, folder);
    true
}

fn move_node(cols: &mut Vec<Folder>, id: NodeId, target: NodeId, index: usize) -> bool {
    if cols.iter().any(|c| c.id == id) {
        return false;
    }
    let Some(old_parent) = ancestors(cols, id).and_then(|path| path.last().map(|f| f.id)) else {
        return false;
    };
    let Some(target_folder) = find_folder(cols, target) else {
        return false;
    };
    let target_len = target_folder.items.len();
    let inside_id =
        target == id || ancestors(cols, target).is_some_and(|path| path.iter().any(|f| f.id == id));
    if inside_id {
        return false;
    }
    let Some(from) = find_folder(cols, old_parent)
        .and_then(|folder| folder.items.iter().position(|n| n.id() == id))
    else {
        return false;
    };

    if old_parent == target {
        let Some(to) = slot_after_move(target_len, from, index) else {
            return false;
        };
        let Some(folder) = find_folder_mut(cols, target) else {
            return false;
        };
        let node = folder.items.remove(from);
        folder.items.insert(to, node);
        folder.expanded = true;
        return true;
    }

    let Some(node) = remove(cols, id) else {
        return false;
    };
    let Some(folder) = find_folder_mut(cols, target) else {
        return false;
    };
    let to = index.min(folder.items.len());
    folder.items.insert(to, node);
    folder.expanded = true;
    true
}

/// Position of an item moved from `from` to drop slot `index` in a list of `len` items
/// (the item still in the list). None when the item stays where it is.
fn slot_after_move(len: usize, from: usize, index: usize) -> Option<usize> {
    let index = index.min(len);
    let to = if from < index { index - 1 } else { index };
    (to != from).then_some(to)
}

pub fn descendant_ids(node: &Node) -> Vec<NodeId> {
    let mut ids = Vec::new();
    collect_ids(node, &mut ids);
    ids
}

fn collect_ids(node: &Node, ids: &mut Vec<NodeId>) {
    ids.push(node.id());
    if let Node::Folder(folder) = node {
        for child in &folder.items {
            collect_ids(child, ids);
        }
    }
}

pub fn reassign_ids(node: &mut Node) {
    match node {
        Node::Folder(folder) => reassign_folder_ids(folder),
        Node::Request(request) => request.id = new_id(),
    }
}

fn reassign_folder_ids(folder: &mut Folder) {
    folder.id = new_id();
    for child in &mut folder.items {
        reassign_ids(child);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Vec<Folder> {
        let mut c1 = Folder::new_collection("C1");
        let mut f1 = Folder::new_folder("F1");
        let mut f2 = Folder::new_folder("F2");
        f2.items.push(Node::Request(RequestItem::new("R2")));
        f1.items.push(Node::Request(RequestItem::new("R1")));
        f1.items.push(Node::Folder(f2));
        c1.items.push(Node::Folder(f1));
        c1.items.push(Node::Request(RequestItem::new("R3")));
        vec![c1, Folder::new_collection("C2")]
    }

    fn id_of(cols: &[Folder], name: &str) -> NodeId {
        fn walk(nodes: &[Node], name: &str) -> Option<NodeId> {
            nodes.iter().find_map(|node| {
                if node.name() == name {
                    return Some(node.id());
                }
                match node {
                    Node::Folder(folder) => walk(&folder.items, name),
                    Node::Request(_) => None,
                }
            })
        }
        cols.iter()
            .find(|c| c.name == name)
            .map(|c| c.id)
            .or_else(|| cols.iter().find_map(|c| walk(&c.items, name)))
            .expect("name exists in fixture")
    }

    fn all_names(node: &Node) -> Vec<String> {
        let mut out = vec![node.name().to_string()];
        if let Node::Folder(folder) = node {
            for child in &folder.items {
                out.extend(all_names(child));
            }
        }
        out
    }

    #[test]
    fn find_locates_nodes() {
        let cols = fixture();
        assert!(matches!(
            find(&cols, id_of(&cols, "R2")),
            Some(NodeRef::Request(r)) if r.name == "R2"
        ));
        assert!(matches!(
            find(&cols, id_of(&cols, "F2")),
            Some(NodeRef::Folder(f)) if f.name == "F2"
        ));
        assert!(find(&cols, new_id()).is_none());
        assert!(find_request(&cols, id_of(&cols, "F1")).is_none());
    }

    #[test]
    fn ancestors_and_collection_of() {
        let cols = fixture();
        let path = ancestors(&cols, id_of(&cols, "R2")).expect("R2 is in the fixture");
        let names: Vec<&str> = path.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["C1", "F1", "F2"]);
        assert!(ancestors(&cols, id_of(&cols, "C1"))
            .expect("C1 is in the fixture")
            .is_empty());
        assert!(ancestors(&cols, new_id()).is_none());
        assert_eq!(
            collection_of(&cols, id_of(&cols, "R2")).map(|c| c.name.as_str()),
            Some("C1")
        );
    }

    #[test]
    fn add_child_rules() {
        let mut cols = fixture();
        let f2 = id_of(&cols, "F2");
        let r1 = id_of(&cols, "R1");
        find_folder_mut(&mut cols, f2)
            .expect("F2 is in the fixture")
            .expanded = false;

        assert!(add_child(
            &mut cols,
            f2,
            Node::Request(RequestItem::new("New"))
        ));
        let f2_ref = find_folder(&cols, f2).expect("F2 is in the fixture");
        assert_eq!(f2_ref.items.last().map(|n| n.name()), Some("New"));
        assert!(f2_ref.expanded);

        assert!(!add_child(
            &mut cols,
            r1,
            Node::Request(RequestItem::new("X"))
        ));
        assert!(!add_child(
            &mut cols,
            new_id(),
            Node::Request(RequestItem::new("X"))
        ));
    }

    #[test]
    fn remove_rules() {
        let mut cols = fixture();
        let r2 = id_of(&cols, "R2");
        assert!(matches!(
            remove(&mut cols, r2),
            Some(Node::Request(r)) if r.name == "R2"
        ));
        assert!(find(&cols, r2).is_none());

        let c2 = id_of(&cols, "C2");
        assert!(matches!(remove(&mut cols, c2), Some(Node::Folder(_))));
        assert_eq!(cols.len(), 1);

        assert!(remove(&mut cols, new_id()).is_none());
    }

    #[test]
    fn duplicate_folder_and_collection() {
        let mut cols = fixture();
        let f1 = id_of(&cols, "F1");
        let before = find_folder(&cols, f1)
            .expect("F1 is in the fixture")
            .clone();
        let original_ids = descendant_ids(&Node::Folder(before.clone()));

        let new_id_value = duplicate(&mut cols, f1).expect("F1 is in the fixture");
        let c1 = &cols[0];
        let Node::Folder(copy) = &c1.items[1] else {
            panic!("duplicate of a folder is a folder");
        };
        assert_eq!(copy.id, new_id_value);
        assert_eq!(copy.name, "F1 Copy");

        let copy_node = &c1.items[1];
        let copy_ids = descendant_ids(copy_node);
        assert!(copy_ids.iter().all(|id| !original_ids.contains(id)));
        assert_eq!(all_names(copy_node), ["F1 Copy", "R1", "F2", "R2"]);
        assert_eq!(all_names(&Node::Folder(before)), ["F1", "R1", "F2", "R2"]);

        let c1_id = id_of(&cols, "C1");
        let collection_copy = duplicate(&mut cols, c1_id).expect("C1 is in the fixture");
        assert_eq!(cols.len(), 3);
        assert_eq!(cols[1].name, "C1 Copy");
        assert_eq!(cols[1].id, collection_copy);

        assert!(duplicate(&mut cols, new_id()).is_none());
    }

    #[test]
    fn rename_rules() {
        let mut cols = fixture();
        let r1 = id_of(&cols, "R1");
        assert!(rename(&mut cols, r1, "  New  "));
        assert_eq!(
            find_request(&cols, r1).map(|r| r.name.as_str()),
            Some("New")
        );

        assert!(!rename(&mut cols, r1, "   "));
        assert_eq!(
            find_request(&cols, r1).map(|r| r.name.as_str()),
            Some("New")
        );
    }

    #[test]
    fn move_by_rules() {
        let mut cols = fixture();
        let r3 = id_of(&cols, "R3");
        assert!(move_by(&mut cols, r3, -1));
        assert_eq!(cols[0].items[0].name(), "R3");
        assert_eq!(cols[0].items[1].name(), "F1");

        let mut cols = fixture();
        let f1 = id_of(&cols, "F1");
        assert!(!move_by(&mut cols, f1, -1));

        let mut cols = fixture();
        let c2 = id_of(&cols, "C2");
        assert!(move_by(&mut cols, c2, -1));
        assert_eq!(cols[0].name, "C2");

        let mut cols = fixture();
        let f1 = id_of(&cols, "F1");
        assert!(move_by(&mut cols, f1, 10));
        assert_eq!(cols[0].items.last().map(|n| n.name()), Some("F1"));
    }

    #[test]
    fn descendant_ids_are_pre_order() {
        let cols = fixture();
        let f1 = id_of(&cols, "F1");
        let f1_node = Node::Folder(
            find_folder(&cols, f1)
                .expect("F1 is in the fixture")
                .clone(),
        );
        assert_eq!(
            descendant_ids(&f1_node),
            [
                f1,
                id_of(&cols, "R1"),
                id_of(&cols, "F2"),
                id_of(&cols, "R2"),
            ]
        );
    }

    fn names(items: &[Node]) -> Vec<&str> {
        items.iter().map(|node| node.name()).collect()
    }

    fn collection_names(cols: &[Folder]) -> Vec<&str> {
        cols.iter().map(|c| c.name.as_str()).collect()
    }

    fn abc_fixture() -> Vec<Folder> {
        let mut c = Folder::new_collection("C");
        for name in ["a", "b", "c"] {
            c.items.push(Node::Request(RequestItem::new(name)));
        }
        vec![c]
    }

    #[test]
    fn move_to_reorders_within_a_folder() {
        let mut cols = abc_fixture();
        let col = cols[0].id;
        let a = id_of(&cols, "a");
        assert!(move_to(&mut cols, a, Some(col), 3));
        assert_eq!(names(&cols[0].items), ["b", "c", "a"]);

        let mut cols = abc_fixture();
        let col = cols[0].id;
        let c = id_of(&cols, "c");
        assert!(move_to(&mut cols, c, Some(col), 0));
        assert_eq!(names(&cols[0].items), ["c", "a", "b"]);

        let mut cols = abc_fixture();
        let col = cols[0].id;
        let b = id_of(&cols, "b");
        assert!(!move_to(&mut cols, b, Some(col), 1));
        assert!(!move_to(&mut cols, b, Some(col), 2));
        assert_eq!(names(&cols[0].items), ["a", "b", "c"]);
    }

    #[test]
    fn move_to_moves_request_into_another_folder() {
        let mut cols = fixture();
        let r3 = id_of(&cols, "R3");
        let f2 = id_of(&cols, "F2");
        assert!(move_to(&mut cols, r3, Some(f2), 0));
        assert_eq!(
            names(&find_folder(&cols, f2).expect("F2 is in the fixture").items),
            ["R3", "R2"]
        );
        assert_eq!(names(&cols[0].items), ["F1"]);
        assert!(find_request(&cols, r3).is_some());
    }

    #[test]
    fn move_to_moves_folder_into_another_collection() {
        let mut cols = fixture();
        let f1 = id_of(&cols, "F1");
        let c2 = id_of(&cols, "C2");
        assert!(move_to(&mut cols, f1, Some(c2), 0));
        assert_eq!(names(&cols[0].items), ["R3"]);
        assert_eq!(names(&cols[1].items), ["F1"]);
    }

    #[test]
    fn move_to_expands_target_folder() {
        let mut cols = fixture();
        let f2 = id_of(&cols, "F2");
        let r3 = id_of(&cols, "R3");
        find_folder_mut(&mut cols, f2)
            .expect("F2 is in the fixture")
            .expanded = false;
        assert!(move_to(&mut cols, r3, Some(f2), 1));
        assert!(
            find_folder(&cols, f2)
                .expect("F2 is in the fixture")
                .expanded
        );
    }

    #[test]
    fn move_to_rejects_invalid_targets() {
        let mut cols = fixture();
        let f1 = id_of(&cols, "F1");
        let f2 = id_of(&cols, "F2");
        let c2 = id_of(&cols, "C2");
        let r3 = id_of(&cols, "R3");
        assert!(!move_to(&mut cols, f1, Some(f2), 0));
        assert!(!move_to(&mut cols, f1, Some(f1), 0));
        assert!(!move_to(&mut cols, c2, Some(f2), 0));
        assert!(!move_to(&mut cols, f1, None, 0));
        assert!(!move_to(&mut cols, r3, Some(new_id()), 0));
        assert!(!move_to(&mut cols, new_id(), Some(f2), 0));
        assert_eq!(names(&cols[0].items), ["F1", "R3"]);
        assert_eq!(
            names(&find_folder(&cols, f2).expect("F2 is in the fixture").items),
            ["R2"]
        );
    }

    #[test]
    fn move_to_reorders_collections() {
        let mut cols = vec![Folder::new_collection("C1"), Folder::new_collection("C2")];
        let c1 = cols[0].id;
        assert!(move_to(&mut cols, c1, None, 2));
        assert_eq!(collection_names(&cols), ["C2", "C1"]);

        let mut cols = vec![
            Folder::new_collection("C1"),
            Folder::new_collection("C2"),
            Folder::new_collection("C3"),
        ];
        let c1 = cols[0].id;
        let c2 = cols[1].id;
        assert!(move_to(&mut cols, c1, None, 99));
        assert_eq!(collection_names(&cols), ["C2", "C3", "C1"]);
        assert!(!move_to(&mut cols, c2, None, 1));
        assert_eq!(collection_names(&cols), ["C2", "C3", "C1"]);
    }
}
