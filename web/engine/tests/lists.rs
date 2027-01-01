//! Lists, folders, filters, and the outline's, board's and matrix's writes,
//! each read back on a second browser.

mod common;

use common::*;
use serde_json::{Value, json};

fn add(browser: &mut Browser, list: &str, text: &str, parent: Option<&str>) -> String {
    browser
        .call(
            "task.add",
            json!({ "text": text, "listId": list, "parentId": parent }),
        )
        .as_str()
        .unwrap()
        .to_string()
}

fn new_list(browser: &mut Browser, name: &str, folder: Option<&str>) -> String {
    browser
        .call("list.add", json!({ "name": name, "folderId": folder }))
        .as_str()
        .unwrap()
        .to_string()
}

fn scope(list: &str) -> Value {
    json!({ "kind": "list", "listId": list })
}

/// The outline as indented titles.
fn outline(browser: &mut Browser, list: &str) -> Vec<String> {
    browser
        .rows(list)
        .iter()
        .map(|row| {
            let depth = row["depth"].as_u64().unwrap() as usize;
            format!("{}{}", "-".repeat(depth), row["title"].as_str().unwrap())
        })
        .collect()
}

fn drop_row(browser: &mut Browser, list: &str, id: &str, before: Option<&str>, pull: i64) -> Value {
    let drawn: Vec<Value> = browser
        .rows(list)
        .iter()
        .map(|row| row["id"].clone())
        .collect();
    let args =
        json!({ "scope": scope(list), "drawn": drawn, "id": id, "beforeId": before, "pull": pull });
    let to = browser.call("view.drop", args.clone());
    browser.call("outline.drop", args);
    to
}

fn names(list: &Value) -> Vec<&str> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|one| one["name"].as_str().unwrap())
        .collect()
}

fn lists(browser: &mut Browser) -> Value {
    browser.call("view.sidebar", Value::Null)
}

#[test]
fn a_dragged_row_lands_between_beneath_and_out_of_others() {
    let (mut server, mut one, mut two) = pair();
    let list = new_list(&mut one, "Move", None);
    let a = add(&mut one, &list, "a", None);
    let b = add(&mut one, &list, "b", None);
    let c = add(&mut one, &list, "c", None);
    let d = add(&mut one, &list, "d", None);

    // Straight up: a sibling among siblings.
    assert_eq!(drop_row(&mut one, &list, &d, Some(&b), 0)["depth"], 0);
    assert_eq!(outline(&mut one, &list), ["a", "d", "b", "c"]);
    // Pulled in, it goes beneath the row above, as its last.
    assert_eq!(drop_row(&mut one, &list, &d, Some(&b), 1)["depth"], 1);
    assert_eq!(outline(&mut one, &list), ["a", "-d", "b", "c"]);
    drop_row(&mut one, &list, &b, Some(&c), 1);
    assert_eq!(outline(&mut one, &list), ["a", "-d", "-b", "c"]);
    // Among another's children, it joins them without being pulled.
    assert_eq!(drop_row(&mut one, &list, &c, Some(&b), 0)["parentId"], a);
    assert_eq!(outline(&mut one, &list), ["a", "-d", "-c", "-b"]);
    // Pulled as far as it goes, and no further.
    assert_eq!(drop_row(&mut one, &list, &b, None, 9)["depth"], 2);
    assert_eq!(outline(&mut one, &list), ["a", "-d", "-c", "--b"]);
    // Pulled out again, taking what is beneath it.
    drop_row(&mut one, &list, &c, None, -1);
    assert_eq!(outline(&mut one, &list), ["a", "-d", "c", "-b"]);
    // Each was one step to undo.
    one.call("undo", Value::Null);
    assert_eq!(outline(&mut one, &list), ["a", "-d", "-c", "--b"]);
    // Into itself, or where it was, is nothing.
    assert!(drop_row(&mut one, &list, &a, Some(&c), 0).is_null());
    assert!(drop_row(&mut one, &list, &b, None, 0).is_null());

    one.cycle(&mut server);
    two.cycle(&mut server);
    assert_eq!(outline(&mut two, &list), ["a", "-d", "-c", "--b"]);
}

#[test]
fn lists_and_folders_are_ordered_filed_and_put_away() {
    let (mut server, mut one, mut two) = pair();
    let work = one.call("folder.add", json!({ "name": "Work", "folderId": null }));
    let old = one.call("folder.add", json!({ "name": "Old", "folderId": work }));
    let a = new_list(&mut one, "A", None);
    let b = new_list(&mut one, "B", None);
    let c = new_list(&mut one, "C", work.as_str());
    add(&mut one, &b, "Inside B", None);

    one.call("list.place", json!({ "id": b, "beforeId": a }));
    let top = |browser: &mut Browser| -> Vec<Value> {
        let lists = lists(browser)["lists"].clone();
        let lists = lists.as_array().unwrap().iter();
        lists
            .filter(|list| list["folderId"].is_null() && list["inbox"] == false)
            .map(|list| list["name"].clone())
            .collect()
    };
    assert_eq!(top(&mut one), ["B", "A"]);
    one.call(
        "list.place",
        json!({ "id": a, "beforeId": c, "folderId": work }),
    );
    let side = lists(&mut one);
    let filed: Vec<&Value> = side["lists"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|list| list["folderId"] == work)
        .collect();
    assert_eq!(filed[0]["name"], "A");
    assert_eq!(filed[1]["name"], "C");

    // A folder can't go inside itself, and the ones it can are offered.
    assert!(
        one.try_call("folder.place", json!({ "id": work, "folderId": old }))
            .is_err()
    );
    assert!(names(&one.call("view.folder", json!({ "id": work }))["parents"]).is_empty());
    one.call("folder.place", json!({ "id": old, "folderId": null }));
    one.call("folder.rename", json!({ "id": old, "name": "Older" }));
    // Deleting a folder keeps its lists.
    one.call("folder.delete", json!({ "id": work }));
    let side = lists(&mut one);
    assert_eq!(names(&side["folders"]), ["Older"]);
    assert_eq!(side["lists"].as_array().unwrap().len(), 4);

    one.call("list.prioritise", json!({ "id": a, "position": 1 }));
    one.call("list.prioritise", json!({ "id": c, "position": 1 }));
    assert_eq!(lists(&mut one)["priorities"], json!([c, a]));
    one.call("list.prioritise", json!({ "id": c, "position": null }));
    assert_eq!(lists(&mut one)["priorities"], json!([a]));

    one.call("list.complete", json!({ "id": c, "on": true }));
    one.call("list.archive", json!({ "id": a }));
    assert_eq!(lists(&mut one)["shelved"], 2);
    let shelf = one.call("view.shelf", Value::Null);
    assert_eq!(shelf["lists"].as_array().unwrap().len(), 2);
    one.call("list.complete", json!({ "id": c, "on": false }));
    one.call("list.restore", json!({ "id": a }));
    assert_eq!(lists(&mut one)["shelved"], 0);

    assert_eq!(one.call("list.delete", json!({ "id": b }))["tasks"], 1);
    let inbox = one.inbox();
    assert!(one.try_call("list.delete", json!({ "id": inbox })).is_err());

    one.cycle(&mut server);
    two.cycle(&mut server);
    assert_eq!(lists(&mut two)["lists"], lists(&mut one)["lists"]);
}

#[test]
fn a_task_becomes_a_list_and_back() {
    let (_, mut one, _) = pair();
    let inbox = one.inbox();
    let list = new_list(&mut one, "Plans", None);
    let trip = add(&mut one, &list, "Trip", None);
    add(&mut one, &list, "Pack", Some(&trip));

    one.call("task.kind", json!({ "id": trip, "kind": "list" }));
    assert_eq!(lists(&mut one)["nested"][0]["name"], "Trip");
    one.call("nested.pin", json!({ "id": trip, "on": true }));
    assert_eq!(lists(&mut one)["nested"][0]["pinned"], true);
    one.call("nested.archive", json!({ "id": trip, "on": true }));
    assert!(lists(&mut one)["nested"].as_array().unwrap().is_empty());
    assert_eq!(
        one.call("view.shelf", Value::Null)["nested"][0]["listName"],
        "Plans"
    );
    one.call("nested.archive", json!({ "id": trip, "on": false }));
    one.call("task.kind", json!({ "id": trip, "kind": "task" }));
    assert!(lists(&mut one)["nested"].as_array().unwrap().is_empty());

    // Out into the sidebar with what is beneath it, then into the Inbox.
    let own = one.call("task.extract", json!({ "id": trip }));
    let own = own.as_str().unwrap();
    assert_eq!(one.titles(own), ["Pack"]);
    one.call("list.toTask", json!({ "id": own }));
    assert_eq!(outline(&mut one, &inbox), ["Trip", "-Pack"]);
}

fn columns(board: &Value) -> Vec<String> {
    board["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|column| column["title"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn a_boards_columns_are_edited_and_its_cards_kept() {
    let (mut server, mut one, mut two) = pair();
    let list = new_list(&mut one, "Board", None);
    let other = new_list(&mut one, "Other", None);
    let at = scope(&list);
    one.call(
        "column.add",
        json!({ "scope": at, "name": "Ideas", "after": "backlog" }),
    );
    let board = one.call("view.board", at.clone());
    assert_eq!(columns(&board)[..2], ["Backlog", "Ideas"]);
    assert_eq!(board["ownColumns"], true);
    let ideas = board["columns"][1]["id"].clone();
    one.call(
        "column.rename",
        json!({ "scope": at, "id": ideas, "name": "Thoughts" }),
    );
    one.call(
        "column.shift",
        json!({ "scope": at, "id": ideas, "by": -1 }),
    );
    assert!(
        one.try_call(
            "column.rename",
            json!({ "scope": at, "id": ideas, "name": " " })
        )
        .is_err()
    );

    let card = one.call(
        "task.add",
        json!({ "text": "Card", "listId": list, "boardKey": board["key"], "columnId": ideas }),
    );
    add(&mut one, &list, "Under it", card.as_str());
    let board = one.call("view.board", at.clone());
    assert_eq!(columns(&board)[..2], ["Thoughts", "Backlog"]);
    assert_eq!(
        board["columns"][0]["cards"][0]["beneath"][0]["title"],
        "Under it"
    );
    let all = one.call("view.board", json!({ "kind": "everything" }));
    assert!(
        all["columns"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|column| column["cards"].as_array().unwrap())
            .any(|card| card["beneath"][0]["title"] == "Under it")
    );

    // Filled by a rule.
    let definition = json!({
        "match": "all", "show": "open",
        "rules": [{ "field": "tag", "op": "has", "value": "#Work" }],
    });
    one.call(
        "column.rules",
        json!({ "scope": at, "id": "in-progress", "definition": definition }),
    );
    add(&mut one, &list, "Tagged #work", None);
    let board = one.call("view.board", at.clone());
    let filled = board["columns"]
        .as_array()
        .unwrap()
        .iter()
        .find(|column| column["id"] == "in-progress")
        .unwrap();
    assert_eq!(filled["rule"], true);
    assert_eq!(filled["cards"][0]["title"], "Tagged");
    let editor = one.call(
        "view.rules",
        json!({ "scope": at, "columnId": "in-progress" }),
    );
    assert_eq!(editor["definition"]["rules"][0]["value"], "work");
    assert_eq!(editor["tags"], json!(["work"]));

    one.call("column.delete", json!({ "scope": at, "id": ideas }));
    let board = one.call("view.board", at.clone());
    assert_eq!(board["columns"][0]["title"], "Backlog");
    assert_eq!(board["columns"][0]["cards"][0]["title"], "Card");

    one.call("columns.default", json!({ "scope": at }));
    let changed = columns(&one.call("view.board", scope(&other)));
    assert_eq!(changed, columns(&board));
    one.cycle(&mut server);
    two.cycle(&mut server);
    assert_eq!(columns(&two.call("view.board", at.clone())), changed);
    one.call(
        "column.rename",
        json!({ "scope": at, "id": "today", "name": "Now" }),
    );
    one.call("columns.reset", json!({ "scope": at }));
    assert_eq!(columns(&one.call("view.board", at)), changed);
}

#[test]
fn the_matrix_places_orders_and_takes_off() {
    let (mut server, mut one, mut two) = pair();
    let list = new_list(&mut one, "Matrix", None);
    let a = add(&mut one, &list, "a", None);
    let b = add(&mut one, &list, "b", None);
    add(&mut one, &list, "c", None);
    let at = scope(&list);
    one.call(
        "matrix.place",
        json!({ "id": a, "quarter": 0, "order": [a] }),
    );
    one.call(
        "matrix.place",
        json!({ "id": b, "quarter": 0, "order": [b, a] }),
    );
    let titles = |rows: &Value| -> Vec<String> {
        rows.as_array()
            .unwrap()
            .iter()
            .map(|row| row["title"].as_str().unwrap().to_string())
            .collect()
    };
    one.cycle(&mut server);
    two.cycle(&mut server);
    let matrix = two.call("view.matrix", at.clone());
    assert_eq!(titles(&matrix["quarters"][0]), ["b", "a"]);
    assert_eq!(titles(&matrix["unplaced"]), ["c"]);
    one.call(
        "matrix.place",
        json!({ "id": a, "quarter": 2, "order": [a] }),
    );
    one.call("matrix.place", json!({ "id": b, "quarter": null }));
    let matrix = one.call("view.matrix", at);
    assert_eq!(titles(&matrix["quarters"][2]), ["a"]);
    assert_eq!(titles(&matrix["unplaced"]), ["b", "c"]);
}

#[test]
fn a_filter_is_written_read_back_and_refused_when_it_makes_no_sense() {
    let (_, mut one, _) = pair();
    let list = new_list(&mut one, "Errands", None);
    add(&mut one, &list, "Post it #out", None);
    add(&mut one, &list, "Stay in", None);
    let definition = json!({
        "match": "all", "show": "open",
        "rules": [
            { "field": "list", "op": "in", "value": list },
            { "field": "tag", "op": "has", "value": "out" },
        ],
    });
    let said = one.call("view.describeRules", json!({ "definition": definition }));
    assert_eq!(said["count"], 1);
    assert_eq!(
        said["text"],
        "Open tasks where list is one of Errands and tag has out"
    );
    let id = one.call(
        "filter.save",
        json!({ "name": "Out and about", "definition": definition }),
    );
    let rows = one.call("view.scope", json!({ "kind": "filter", "id": id }));
    assert_eq!(rows["rows"][0]["title"], "Post it");
    let broken = json!({
        "match": "all", "show": "open",
        "rules": [{ "field": "due", "op": "on", "value": "soon" }],
    });
    assert!(one.call("view.describeRules", json!({ "definition": broken }))["problem"].is_string());
    assert!(
        one.try_call(
            "filter.save",
            json!({ "id": id, "name": "x", "definition": broken })
        )
        .is_err()
    );
    one.call("filter.rename", json!({ "id": id, "name": "Out" }));
    assert_eq!(names(&lists(&mut one)["filters"]), ["Out"]);
    one.call("filter.delete", json!({ "id": id }));
    assert!(names(&lists(&mut one)["filters"]).is_empty());
}

#[test]
fn a_lists_settings_are_saved_together() {
    let (_, mut one, _) = pair();
    let list = new_list(&mut one, "Plain", None);
    let folder = one.call("folder.add", json!({ "name": "Home", "folderId": null }));
    one.call(
        "list.save",
        json!({ "id": list, "name": "Fancy", "color": "#d62246", "folderId": folder, "rootId": null }),
    );
    let settings = one.call("view.list", json!({ "id": list }));
    assert_eq!(settings["name"], "Fancy");
    assert_eq!(settings["color"], "#d62246");
    assert_eq!(settings["folderId"], folder);
    assert_eq!(settings["needs"], json!([]));
}

#[test]
fn tasks_typed_in_no_list_go_to_the_usual_one_while_it_is_there() {
    let (_, mut one, _) = pair();
    let inbox = one.inbox();
    let list = new_list(&mut one, "Usual", None);
    one.call("task.add", json!({ "text": "Here", "usualListId": list }));
    assert_eq!(one.titles(&list), ["Here"]);
    one.call("list.archive", json!({ "id": list }));
    one.call("task.add", json!({ "text": "There", "usualListId": list }));
    assert_eq!(one.titles(&inbox), ["There"]);
}

#[test]
fn later_tasks_come_under_a_heading() {
    let (_, mut one, _) = pair();
    let list = new_list(&mut one, "Later", None);
    let a = add(&mut one, &list, "a", None);
    add(&mut one, &list, "b", None);
    one.call(
        "task.edit",
        json!({ "id": a, "patch": { "startAtMs": 4_000_000_000_000i64 } }),
    );
    let rows = one.rows(&list);
    assert_eq!(rows[0]["title"], "b");
    assert!(rows[0]["heading"].is_null());
    assert_eq!(rows[1]["heading"], "later");
}
