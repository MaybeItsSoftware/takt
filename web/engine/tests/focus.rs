//! Focus, the day's order, where you are and the review, as the page calls them.

mod common;

use common::{Browser, pair};
use serde_json::{Value, json};

fn add(browser: &mut Browser, text: &str, today: bool) -> String {
    browser
        .call("task.add", json!({ "text": text, "today": today }))
        .as_str()
        .unwrap()
        .to_string()
}

fn planned(browser: &mut Browser) -> Vec<String> {
    let day = browser.call("view.today", Value::Null);
    day["sections"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|section| section["kind"] == "planned")
        .flat_map(|section| section["rows"].as_array().unwrap().clone())
        .map(|row| row["title"].as_str().unwrap().to_string())
        .collect()
}

fn timer(browser: &mut Browser) -> Value {
    browser.call("view.focus", Value::Null)["timer"].clone()
}

fn handle(timer: &Value) -> Value {
    json!({ "sessionId": timer["sessionId"], "blockId": timer["blockId"] })
}

#[test]
fn the_day_is_arranged_and_the_order_reaches_another_browser() {
    let (mut server, mut one, mut two) = pair();
    let a = add(&mut one, "First", true);
    let b = add(&mut one, "Second", true);
    let c = add(&mut one, "Third", true);
    let before = planned(&mut one);
    assert_eq!(before.len(), 3);
    one.call("day.move", json!({ "id": c, "beforeId": a }));
    one.call("day.move", json!({ "id": b, "beforeId": null }));
    let wanted = vec!["Third", "First", "Second"];
    assert_eq!(planned(&mut one), wanted);
    one.call("day.shift", json!({ "id": b, "by": -1 }));
    assert_eq!(planned(&mut one), ["Third", "Second", "First"]);
    one.call("undo", Value::Null);
    assert_eq!(planned(&mut one), wanted);
    one.cycle(&mut server);
    two.cycle(&mut server);
    assert_eq!(planned(&mut two), wanted);
}

#[test]
fn a_task_put_off_leaves_the_day_and_starts_later() {
    let (_, mut one, _) = pair();
    let id = add(&mut one, "Not today", true);
    let put = one.call("task.defer", json!({ "id": id, "to": "tomorrow" }));
    assert_eq!(put["steps"], 2);
    assert!(planned(&mut one).is_empty());
    let task = one.call("view.task", json!({ "id": id }));
    assert_eq!(task["startAtMs"], put["atMs"]);
}

#[test]
fn a_repeating_task_put_off_onto_its_next_turn_asks_first() {
    let (_, mut one, _) = pair();
    let id = add(&mut one, "Stretch", false);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    one.call(
        "task.edit",
        json!({ "id": id, "patch": { "startAtMs": now - 60_000, "repeat": "daily" } }),
    );
    let asked = one.call("task.defer", json!({ "id": id, "to": "nextWeek" }));
    assert!(asked["clash"]["nextTurnMs"].is_i64(), "{asked}");
    let inbox = one.inbox();
    assert_eq!(one.titles(&inbox).len(), 1);
    one.call(
        "task.defer",
        json!({ "id": id, "to": "nextWeek", "clash": "keepBoth" }),
    );
    assert_eq!(one.titles(&inbox), ["Stretch", "Stretch"]);
}

#[test]
fn a_block_is_rated_and_rests_and_its_points_are_counted() {
    let (mut server, mut one, mut two) = pair();
    let id = add(&mut one, "Write", false);
    one.call(
        "focus.begin",
        json!({ "id": id, "seconds": 1500, "breakSeconds": 600 }),
    );
    let drawn = timer(&mut one);
    assert_eq!(drawn["workSeconds"], 1500);
    assert_eq!(drawn["breakSeconds"], 600);
    // Time banked by hand: the clock can't be waited for here.
    let held = one.call("focus.hold", json!({ "timer": handle(&drawn) }));
    assert_eq!(held["wasPaused"], false);
    assert_eq!(held["timeIsUp"], false);
    // The clock asking about one already held has nothing to ask.
    assert!(
        one.call(
            "focus.hold",
            json!({ "timer": handle(&drawn), "auto": true })
        )
        .is_null()
    );
    let finished = one.call(
        "focus.finish",
        json!({
            "timer": handle(&drawn), "seconds": held["seconds"], "multiplier": 1.5,
            "note": "Got the opening down", "then": "break",
        }),
    );
    assert_eq!(finished["outcome"], "progressLogged");
    let resting = timer(&mut one);
    assert_eq!(resting["onBreak"], true);
    assert!(resting["breakEndsAtMs"].is_i64());
    let notes = one.call("view.task", json!({ "id": id }))["notes"].clone();
    assert!(notes.as_str().unwrap().ends_with("— Got the opening down"));
    one.cycle(&mut server);
    two.cycle(&mut server);
    assert_eq!(timer(&mut two)["onBreak"], true);
    // Back to work, from the other browser.
    let there = timer(&mut two);
    two.call("focus.resume", handle(&there));
    assert_eq!(timer(&mut two)["onBreak"], false);
    assert_eq!(timer(&mut two)["taskId"], json!(id));
}

#[test]
fn a_block_cant_be_logged_longer_than_its_clock() {
    let (_, mut one, _) = pair();
    let id = add(&mut one, "Write", false);
    one.call("focus.begin", json!({ "id": id }));
    let drawn = timer(&mut one);
    assert_eq!(drawn["openEnded"], true);
    let finished = one.call(
        "focus.finish",
        json!({ "timer": handle(&drawn), "seconds": 90_000, "then": "keep" }),
    );
    assert!(finished["seconds"].as_i64().unwrap() < 60);
}

#[test]
fn a_task_ruled_out_says_why_and_starts_when_asked_again() {
    let (_, mut one, _) = pair();
    let id = add(&mut one, "Later", false);
    one.call("task.defer", json!({ "id": id, "to": "tomorrow" }));
    let refused = one.call("focus.begin", json!({ "id": id, "seconds": 900 }));
    assert_eq!(refused["objections"][0]["kind"], "startsLater");
    assert!(timer(&mut one).is_null());
    one.call(
        "focus.begin",
        json!({ "id": id, "seconds": 900, "anyway": true }),
    );
    assert_eq!(timer(&mut one)["taskId"], json!(id));
}

#[test]
fn the_ladder_is_pinned_and_reset() {
    let (_, mut one, _) = pair();
    for title in ["One", "Two", "Three"] {
        add(&mut one, title, false);
    }
    let ladder = |browser: &mut Browser| -> Vec<(String, String)> {
        browser.call("view.focus", Value::Null)["ladder"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| {
                (
                    row["id"].as_str().unwrap().into(),
                    row["title"].as_str().unwrap().into(),
                )
            })
            .collect()
    };
    let before = ladder(&mut one);
    one.call("focus.pin", json!({ "id": before[2].0, "by": -2 }));
    assert_eq!(ladder(&mut one)[0].1, before[2].1);
    assert_eq!(one.call("view.focus", Value::Null)["pinned"], true);
    one.call("focus.resetOrder", Value::Null);
    assert_eq!(ladder(&mut one), before);
}

#[test]
fn time_worked_without_the_timer_is_in_the_days_review() {
    let (_, mut one, _) = pair();
    let id = add(&mut one, "Gardening", false);
    assert!(
        one.try_call("task.logTime", json!({ "id": id, "seconds": 20 }))
            .is_err()
    );
    one.call("task.logTime", json!({ "id": id, "seconds": 1800 }));
    one.call("task.logTime", json!({ "id": id, "seconds": 600 }));
    one.call("task.toggle", json!({ "id": id }));
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let day = one.call("view.review.day", json!({ "atMs": now }));
    assert_eq!(day["totalSeconds"], 2400);
    assert_eq!(day["tasks"][0]["title"], "Gardening");
    assert_eq!(day["tasks"][0]["blocks"], 2);
    assert_eq!(day["blocks"].as_array().unwrap().len(), 2);
    assert_eq!(day["finished"][0]["title"], "Gardening");
    let week = one.call("view.review.progress", json!({ "days": 7 }));
    assert_eq!(week["days"].as_array().unwrap().len(), 7);
    assert_eq!(week["focusMinutes"], 40);
    assert_eq!(week["finished"], 1);
    let done = one.call("view.review.done", Value::Null);
    assert_eq!(done[0]["kind"], "today");
    assert_eq!(done[0]["rows"][0]["id"], json!(id));
}

#[test]
fn the_time_you_have_rules_out_what_is_longer() {
    let (_, mut one, _) = pair();
    add(&mut one, "Long one 2h", false);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    one.call("context.until", json!({ "atMs": now + 30 * 60_000 }));
    let view = one.call("view.focus", Value::Null);
    assert_eq!(view["ladder"].as_array().unwrap().len(), 1);
    one.call("context.mode", json!({ "mode": "finish" }));
    let view = one.call("view.focus", Value::Null);
    assert_eq!(view["context"]["mode"], "finish");
    assert!(view["ladder"].as_array().unwrap().is_empty());
    assert_eq!(view["blocked"][0]["objections"][0]["kind"], "time");
    assert!(
        one.try_call("context.mode", json!({ "mode": "no" }))
            .is_err()
    );
}

#[test]
fn dailies_are_put_in_order_and_the_week_is_counted() {
    let (mut server, mut one, mut two) = pair();
    let ids: Vec<String> = ["Stretch", "Read", "Walk"]
        .iter()
        .map(|title| {
            let id = add(&mut one, title, false);
            one.call(
                "daily.save",
                json!({ "taskId": id, "weekdays": [1, 2, 3, 4, 5, 6, 7] }),
            );
            id
        })
        .collect();
    // With nothing planned they are in the ranking, not a list of their own.
    add(&mut one, "Planned", true);
    let order = |browser: &mut Browser| -> Vec<String> {
        browser.call("view.today", Value::Null)["dailies"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["title"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(order(&mut one), ["Stretch", "Read", "Walk"]);
    one.call("daily.place", json!({ "id": ids[2], "beforeId": ids[0] }));
    assert_eq!(order(&mut one), ["Walk", "Stretch", "Read"]);
    one.call("daily.place", json!({ "id": ids[2], "beforeId": ids[1] }));
    assert_eq!(order(&mut one), ["Stretch", "Walk", "Read"]);
    one.call("daily.place", json!({ "id": ids[0], "beforeId": null }));
    assert_eq!(order(&mut one), ["Walk", "Read", "Stretch"]);
    one.cycle(&mut server);
    two.cycle(&mut server);
    assert_eq!(order(&mut two), ["Walk", "Read", "Stretch"]);

    let done = add(&mut one, "Post the letter", true);
    one.call("task.toggle", json!({ "id": done }));
    one.call("task.logTime", json!({ "id": ids[1], "seconds": 900 }));
    let day = one.call("view.today", Value::Null);
    assert_eq!(day["totals"]["todayDone"], 1);
    assert_eq!(day["totals"]["weekDone"], 1);
    assert_eq!(day["totals"]["todaySeconds"], 900);

    one.call("task.toggle", json!({ "id": ids[1] }));
    let progress = &one.call("view.task", json!({ "id": ids[1] }))["progress"];
    assert_eq!(progress["today"]["done"], 1);
    assert_eq!(progress["week"]["done"], 1);
    assert_eq!(progress["sessions"], 1);
    assert_eq!(
        one.call("view.task", json!({ "id": done }))["progress"],
        Value::Null
    );
}
