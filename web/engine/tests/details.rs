//! What the details pane writes, and conditions.

mod common;

use common::*;
use serde_json::{Value, json};

const DAY: i64 = 86_400_000;

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

fn add(browser: &mut Browser, list: &str, text: &str) -> String {
    let id = browser.call("task.add", json!({ "text": text, "listId": list }));
    id.as_str().unwrap().to_string()
}

fn task(browser: &mut Browser, id: &str) -> Value {
    browser.call("view.task", json!({ "id": id }))
}

#[test]
fn a_repeat_reads_the_same_however_it_was_written() {
    let (_, mut one, _) = pair();
    let inbox = one.inbox();
    let id = add(&mut one, &inbox, "Water the plants");
    assert_eq!(task(&mut one, &id)["repeatRule"], Value::Null);
    for (typed, plain) in [
        ("every day", "daily"),
        ("every 2 weeks", "every 2 weeks"),
        ("Weekdays", "weekdays"),
        ("every friday", "every friday"),
    ] {
        one.call(
            "task.edit",
            json!({ "id": id, "patch": { "repeat": typed } }),
        );
        assert_eq!(task(&mut one, &id)["repeatRule"], plain, "{typed}");
    }
}

#[test]
fn moving_a_repeat_onto_its_next_turn_is_asked_about_and_can_keep_both() {
    let (_, mut one, _) = pair();
    let inbox = one.inbox();
    let id = add(&mut one, &inbox, "Water the plants");
    one.call(
        "task.edit",
        json!({ "id": id, "patch": { "repeat": "weekly", "dueAtMs": now() + DAY } }),
    );
    let near = json!({ "id": id, "patch": { "dueAtMs": now() + 2 * DAY } });
    assert_eq!(one.call("view.clash", near), Value::Null);
    let onto = json!({ "dueAtMs": now() + 8 * DAY });
    let clash = one.call("view.clash", json!({ "id": id, "patch": onto }));
    assert!(clash["nextTurnMs"].as_i64().unwrap() > now() + 6 * DAY);

    one.call(
        "turn.edit",
        json!({ "id": id, "patch": onto, "keepBoth": true }),
    );
    let rows = one.rows(&inbox);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows.iter().filter(|row| row["repeats"] == true).count(), 1);
    one.call("undo", Value::Null);
    assert_eq!(one.rows(&inbox).len(), 1, "one undo takes back both");
}

#[test]
fn a_new_title_is_for_this_turn_or_for_every_one() {
    let (_, mut one, _) = pair();
    let inbox = one.inbox();
    for (only, next) in [(true, "Call the bank"), (false, "Call the bank about fees")] {
        let id = add(&mut one, &inbox, "Call the bank");
        one.call(
            "task.edit",
            json!({ "id": id, "patch": { "repeat": "daily", "dueAtMs": now() } }),
        );
        one.call(
            "turn.edit",
            json!({ "id": id, "patch": { "title": "Call the bank about fees" }, "thisTurn": only }),
        );
        one.call("task.toggle", json!({ "id": id }));
        let open: Vec<String> = one
            .rows(&inbox)
            .iter()
            .filter(|row| row["status"] == "open")
            .map(|row| row["title"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(open, [next]);
        let left = one
            .rows(&inbox)
            .iter()
            .map(|row| row["id"].as_str().unwrap().to_string())
            .collect::<Vec<_>>();
        for id in left {
            one.call("task.delete", json!({ "id": id }));
        }
    }
}

#[test]
fn a_turn_is_skipped_and_a_daily_stopped_without_deleting_either() {
    let (_, mut one, _) = pair();
    let inbox = one.inbox();
    let id = add(&mut one, &inbox, "Bins out");
    one.call(
        "task.edit",
        json!({ "id": id, "patch": { "repeat": "weekly", "dueAtMs": now() } }),
    );
    one.call("turn.skip", json!({ "id": id }));
    let rows = one.rows(&inbox);
    let next = rows.iter().find(|row| row["status"] == "open").unwrap();
    assert!(next["dueAtMs"].as_i64().unwrap() > now() + 6 * DAY);

    let daily = add(&mut one, &inbox, "Stretch");
    one.call(
        "daily.save",
        json!({ "taskId": daily, "weekdays": [1, 2, 3, 4, 5, 6, 7], "targetSeconds": null }),
    );
    one.call("turn.stop", json!({ "id": daily }));
    let stopped = task(&mut one, &daily);
    assert_eq!(stopped["habit"], Value::Null);
    assert_eq!(stopped["status"], "open");
}

#[test]
fn blockers_are_added_made_and_removed_and_a_ring_is_refused() {
    let (mut server, mut one, mut two) = pair();
    let inbox = one.inbox();
    let launch = add(&mut one, &inbox, "Launch");
    let review = add(&mut one, &inbox, "Review");
    one.call("blocker.add", json!({ "id": launch, "blockerId": review }));
    let made = one.call("blocker.make", json!({ "id": launch, "title": "Sign off" }));
    assert!(
        one.try_call("blocker.add", json!({ "id": review, "blockerId": launch }))
            .is_err()
    );
    one.cycle(&mut server);
    two.cycle(&mut server);
    let there = task(&mut two, &launch);
    assert_eq!(there["waitsFor"].as_array().unwrap().len(), 2);
    assert_eq!(there["blocked"], true);
    assert_eq!(task(&mut two, &review)["blocks"][0]["title"], "Launch");
    two.call("blocker.remove", json!({ "id": launch, "blockerId": made }));
    two.call("task.toggle", json!({ "id": review }));
    let there = task(&mut two, &launch);
    assert_eq!(there["waitsFor"][0]["done"], true);
    assert_eq!(there["blocked"], false);
}

#[test]
fn waiting_on_someone_makes_its_follow_up() {
    let (_, mut one, _) = pair();
    let inbox = one.inbox();
    let id = add(&mut one, &inbox, "Contract signed");
    one.call(
        "waiting.set",
        json!({ "id": id, "on": "Sam", "followUpAtMs": now() + DAY, "everyDays": 3 }),
    );
    let waiting = task(&mut one, &id);
    assert_eq!(waiting["waitingOn"], "Sam");
    assert_eq!(waiting["followUpEveryDays"], 3);
    one.call(
        "waiting.set",
        json!({ "id": id, "on": "Sam", "followUpAtMs": now() - 1000, "everyDays": 3 }),
    );
    one.call("sync.passes", json!({}));
    let titles = one.titles(&inbox);
    assert!(
        titles
            .iter()
            .any(|title| title.contains("Sam") && title.contains("Contract")),
        "{titles:?}"
    );
    one.call(
        "waiting.set",
        json!({ "id": id, "on": null, "followUpAtMs": null, "everyDays": null }),
    );
    assert_eq!(task(&mut one, &id)["waitingOn"], Value::Null);
}

#[test]
fn what_a_task_needs_keeps_any_of_and_not() {
    let (mut server, mut one, mut two) = pair();
    let inbox = one.inbox();
    let id = add(&mut one, &inbox, "Paint the door");
    let mut made = Vec::new();
    for name in ["Home", "Shed", "Raining"] {
        made.push(one.call("condition.add", json!({ "name": name, "category": null })));
    }
    let not = format!("!{}", made[2].as_str().unwrap());
    one.call(
        "needs.set",
        json!({ "id": id, "groups": [[made[0], made[1]], [not], []] }),
    );
    one.cycle(&mut server);
    two.cycle(&mut server);
    let there = task(&mut two, &id);
    let groups = there["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 2, "an empty group is no need");
    assert_eq!(groups[1][0]["not"], true);
    assert_eq!(groups[1][0]["name"], "Raining");
    let needing = two.call("view.conditionTasks", json!({ "id": made[0] }));
    assert_eq!(needing[0]["title"], "Paint the door");
}

#[test]
fn links_take_a_whole_address_and_nothing_that_runs() {
    let (_, mut one, _) = pair();
    let inbox = one.inbox();
    let id = add(&mut one, &inbox, "Read it");
    for bad in [
        "example",
        "javascript:alert(1)",
        "file:///etc/passwd",
        "data:text/html,x",
    ] {
        assert!(
            one.try_call("link.add", json!({ "id": id, "url": bad }))
                .is_err(),
            "{bad}"
        );
    }
    let url = "https://example.com/a";
    one.call(
        "link.add",
        json!({ "id": id, "url": url, "title": "Notes" }),
    );
    assert_eq!(task(&mut one, &id)["links"][0]["title"], "Notes");
    one.call("link.remove", json!({ "id": id, "url": url }));
    assert_eq!(task(&mut one, &id)["links"], json!([]));
}

#[test]
fn a_daily_becomes_a_habit_with_a_rhythm_a_goal_and_an_end() {
    let (_, mut one, _) = pair();
    let inbox = one.inbox();
    let id = add(&mut one, &inbox, "Write");
    one.call(
        "daily.save",
        json!({ "taskId": id, "weekdays": [2, 4], "targetSeconds": 1800 }),
    );
    one.call(
        "habit.often",
        json!({ "id": id, "weekdays": [1, 2, 3, 4, 5, 6, 7], "intervalDays": 3 }),
    );
    one.call(
        "habit.goal",
        json!({ "id": id, "unit": "words", "daily": 500.0, "total": 80000.0 }),
    );
    let end = now() + 30 * DAY;
    one.call(
        "habit.set",
        json!({ "id": id, "placement": "this-week", "dropsAtDayEnd": false }),
    );
    one.call(
        "habit.set",
        json!({ "id": id, "expiry": "date", "expiresAtMs": end }),
    );
    let there = task(&mut one, &id);
    assert_eq!(there["dailyPlan"]["intervalDays"], 3);
    assert_eq!(there["dailyPlan"]["targetSeconds"], 1800);
    let habit = &there["habit"];
    assert_eq!(habit["placement"], "this-week");
    assert_eq!(habit["dropsAtDayEnd"], false);
    assert_eq!(habit["expiry"], "date");
    assert!(habit["expiresAtMs"].as_i64().unwrap() > now() + 28 * DAY);
    assert_eq!(habit["daily"], 500.0);
    assert_eq!(habit["total"], 80000.0);
    one.call("habit.goal", json!({ "id": id, "daily": null }));
    let habit = task(&mut one, &id)["habit"].clone();
    assert_eq!(habit["daily"], Value::Null);
    assert_eq!(habit["unit"], "words", "what wasn’t sent is left alone");
}

#[test]
fn a_commitment_is_made_changed_and_stopped() {
    let (_, mut one, _) = pair();
    let inbox = one.inbox();
    let id = add(&mut one, &inbox, "Dissertation");
    let made = one.call(
        "commitment.save",
        json!({ "id": id, "title": "Write a page", "weekdays": [2, 4, 6], "intervalDays": null,
                "expiresAtMs": null, "stacks": true }),
    );
    let there = task(&mut one, &id)["commitments"].clone();
    assert_eq!(there[0]["weekdays"], json!([2, 4, 6]));
    assert_eq!(there[0]["stacks"], true);
    one.call(
        "commitment.save",
        json!({ "id": id, "commitmentId": made, "title": "Write two pages", "weekdays": [],
                "intervalDays": 2, "expiresAtMs": null, "stacks": false }),
    );
    let there = task(&mut one, &id)["commitments"].clone();
    assert_eq!(there.as_array().unwrap().len(), 1);
    assert_eq!(there[0]["title"], "Write two pages");
    assert_eq!(there[0]["intervalDays"], 2);
    one.call("commitment.stop", json!({ "id": made }));
    assert_eq!(task(&mut one, &id)["commitments"], json!([]));
}

#[test]
fn the_rarer_fields_are_kept_and_copied_to_subtasks() {
    let (_, mut one, _) = pair();
    let inbox = one.inbox();
    let id = add(&mut one, &inbox, "Move house 3h");
    one.call(
        "task.add",
        json!({ "text": "Pack 1h", "listId": inbox, "parentId": id }),
    );
    one.call(
        "task.edit",
        json!({ "id": id, "patch": { "minimumBlockSeconds": 1800, "singleSitting": true } }),
    );
    one.call("times.set", json!({ "id": id, "times": 3 }));
    one.call("matrix.set", json!({ "id": id, "quadrant": 1 }));
    one.call(
        "context.task",
        json!({ "id": id, "text": "The van is booked" }),
    );
    one.call(
        "context.list",
        json!({ "id": inbox, "text": "Everything loose" }),
    );
    one.call("needs.copyDown", json!({ "id": id }));
    let there = task(&mut one, &id);
    assert_eq!(there["minimumBlockSeconds"], 1800);
    assert_eq!(there["singleSitting"], true);
    assert_eq!(there["timesTarget"], 3);
    assert_eq!(there["quadrant"], 1);
    assert_eq!(there["agentContext"], "The van is booked");
    assert_eq!(there["listContext"], "Everything loose");
    let child = there["subtasks"][0]["id"].as_str().unwrap().to_string();
    assert_eq!(task(&mut one, &child)["singleSitting"], true);
    one.call("matrix.set", json!({ "id": id, "quadrant": null }));
    assert_eq!(task(&mut one, &id)["quadrant"], Value::Null);
}

#[test]
fn a_task_in_a_shared_list_can_be_given_to_someone() {
    let (_, mut one, _) = pair();
    let list = one.call("list.add", json!({ "name": "Groceries" }));
    let list = list.as_str().unwrap().to_string();
    let alone = add(&mut one, &list, "Milk");
    assert_eq!(task(&mut one, &alone)["sharing"], Value::Null);
    let cursor = one.call("sync.state", Value::Null)["cursor"].clone();
    let page = json!({ "rows": [], "cursor": cursor, "hasMore": false, "spaces": [{
        "id": "s", "listId": list, "name": "Groceries", "role": "owner", "members": [
            { "accountId": "me", "email": "me@example.com", "role": "owner", "you": true },
            { "accountId": "sam", "email": "sam@example.com", "role": "member", "you": false },
        ] }] });
    one.call("sync.beginPull", Value::Null);
    one.call("sync.addPage", json!({ "text": page.to_string() }));
    one.call("sync.applyPull", Value::Null);
    let bread = add(&mut one, &list, "Bread");
    one.call("assign.set", json!({ "id": bread, "accountId": "sam" }));
    let sharing = task(&mut one, &bread)["sharing"].clone();
    assert_eq!(sharing["assignee"]["name"], "sam@example.com");
    assert_eq!(sharing["createdBy"]["name"], "you");
    assert!(
        one.try_call("assign.set", json!({ "id": bread, "accountId": "nobody" }))
            .is_err()
    );
}

#[test]
fn conditions_are_filed_ordered_merged_and_start_the_day() {
    let (mut server, mut one, mut two) = pair();
    let inbox = one.inbox();
    let add_condition = |browser: &mut Browser, name: &str, category: Value| -> String {
        let id = browser.call(
            "condition.add",
            json!({ "name": name, "category": category }),
        );
        id.as_str().unwrap().to_string()
    };
    let home = add_condition(&mut one, "Home base", json!("Location"));
    let desk = add_condition(&mut one, "Desk", json!("Tools"));
    let table = add_condition(&mut one, "Table", json!("Tools"));
    let id = add(&mut one, &inbox, "Solder it");
    one.call("needs.set", json!({ "id": id, "groups": [[table]] }));
    one.call(
        "condition.provides",
        json!({ "id": home, "provides": [desk] }),
    );
    one.call("condition.shift", json!({ "id": table, "by": -1 }));
    one.call("condition.merge", json!({ "from": table, "into": desk }));
    one.call("condition.edit", json!({ "id": desk, "name": "A desk" }));
    one.call(
        "dayStart.set",
        json!({ "resets": true, "hour": 5, "conditionIds": [home] }),
    );
    one.cycle(&mut server);
    two.cycle(&mut server);

    let there = two.call("view.conditions", Value::Null);
    let find = |id: &str| -> Value {
        there["sections"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|section| section["conditions"].as_array().unwrap().clone())
            .find(|condition| condition["id"] == id)
            .unwrap_or_default()
    };
    assert_eq!(find(&desk)["name"], "A desk");
    assert_eq!(
        find(&desk)["openTasks"],
        1,
        "the merged one’s task came along"
    );
    assert_eq!(find(&home)["provides"], json!([desk]));
    assert_eq!(find(&table), Value::Null);
    assert_eq!(there["archived"][0]["id"], table.as_str());
    assert_eq!(there["dayStart"]["hour"], 5);
    assert_eq!(there["dayStart"]["conditionIds"], json!([home]));
}

#[test]
fn places_hold_a_spot_and_the_tasks_tied_to_them() {
    let (_, mut one, _) = pair();
    let inbox = one.inbox();
    let id = add(&mut one, &inbox, "Collect the parcel");
    one.call(
        "place.add",
        json!({ "text": "Depot 53.8008, -1.5491", "taskId": id }),
    );
    one.call("place.add", json!({ "text": "Boots" }));
    let places = one.call("view.places", Value::Null);
    let depot = places
        .as_array()
        .unwrap()
        .iter()
        .find(|place| place["name"] == "Depot")
        .unwrap()
        .clone();
    assert_eq!(depot["latitude"], 53.8008);
    assert_eq!(depot["tasks"][0]["title"], "Collect the parcel");
    assert_eq!(task(&mut one, &id)["places"][0]["name"], "Depot");
    one.call(
        "place.tie",
        json!({ "id": id, "placeId": depot["id"], "on": false }),
    );
    assert_eq!(task(&mut one, &id)["places"], json!([]));
    one.call("place.delete", json!({ "id": depot["id"] }));
    assert_eq!(
        one.call("view.places", Value::Null)
            .as_array()
            .unwrap()
            .len(),
        1
    );
}
