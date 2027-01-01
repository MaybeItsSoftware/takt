//! The app around the work: search, the palette, typed commands, keys,
//! history, reminders, themes, export and the add form.

mod common;
use common::*;
use serde_json::{Value, json};

fn task(browser: &mut Browser, id: &Value) -> Value {
    browser.call("view.task", json!({ "id": id }))
}

fn titles(rows: &Value) -> Vec<&str> {
    rows.as_array()
        .unwrap()
        .iter()
        .map(|row| row["title"].as_str().unwrap())
        .collect()
}

#[test]
fn search_leaves_out_finished_tasks_unless_asked() {
    let (_, mut one, _) = pair();
    one.call("task.add", json!({ "text": "Order paint" }));
    let done = one.call("task.add", json!({ "text": "Choose paint" }));
    one.call("task.toggle", json!({ "id": done }));
    let open = one.call("view.find", json!({ "query": "paint" }));
    assert_eq!(titles(&open), ["Order paint"]);
    let all = one.call("view.find", json!({ "query": "paint", "finished": true }));
    assert_eq!(all.as_array().unwrap().len(), 2);
}

#[test]
fn the_palette_finds_commands_places_and_typed_commands() {
    let (_, mut one, _) = pair();
    let folder = one.call("folder.add", json!({ "name": "House" }));
    one.call("list.add", json!({ "name": "Garden", "folderId": folder }));
    let commands = json!([
        "taskNew",
        "goToday",
        "goInbox",
        "windowUndo",
        "phoneSettings"
    ]);
    let ask = |one: &mut Browser, query: &str| {
        one.call(
            "view.palette",
            json!({ "query": query, "commands": commands, "recents": ["windowUndo"] }),
        )
    };
    let bare = ask(&mut one, "");
    assert_eq!(bare["commands"][0]["id"], "windowUndo");
    assert_eq!(bare["commands"].as_array().unwrap().len(), 5);
    assert_eq!(
        ask(&mut one, "settings")["commands"][0]["id"],
        "phoneSettings"
    );
    // By its name, and by the folder it is in.
    assert_eq!(ask(&mut one, "gard")["places"][0]["name"], "Garden");
    assert_eq!(ask(&mut one, "house")["places"][0]["name"], "Garden");
    assert_eq!(ask(&mut one, "due friday 9am")["typed"]["needsTask"], true);
    assert!(ask(&mut one, "due whenever")["typed"]["problem"].is_string());
    assert!(ask(&mut one, "plans")["typed"].is_null());
}

#[test]
fn typed_commands_change_the_open_task() {
    let (_, mut one, _) = pair();
    let id = one.call("task.add", json!({ "text": "Call Sam #phone" }));
    let run = |one: &mut Browser, text: &str| {
        one.try_call("typed.run", json!({ "text": text, "task": id }))
    };
    run(&mut one, "due 2027-03-05 9am").unwrap();
    assert_eq!(task(&mut one, &id)["dueAtMs"], 1_804_237_200_000_i64);
    run(&mut one, "due 2027-06-05").unwrap();
    let now = task(&mut one, &id);
    assert_eq!(
        (&now["dueDay"], &now["dueAtMs"]),
        (&json!("2027-06-05"), &Value::Null)
    );
    run(&mut one, "start 2027-06-01").unwrap();
    // Midnight in London in summer.
    assert_eq!(task(&mut one, &id)["startAtMs"], 1_811_804_400_000_i64);
    run(&mut one, "clear start").unwrap();
    run(&mut one, "tag urgent").unwrap();
    run(&mut one, "untag phone").unwrap();
    run(&mut one, "priority 2").unwrap();
    run(&mut one, "repeat every monday").unwrap();
    run(&mut one, "times 3").unwrap();
    let now = task(&mut one, &id);
    assert_eq!(now["startAtMs"], Value::Null);
    assert_eq!(now["tags"], json!(["urgent"]));
    assert_eq!(now["priority"], 2);
    assert_eq!(now["repeat"], "every monday");
    assert_eq!(now["timesTarget"], 3);
    run(&mut one, "invalidate").unwrap();
    assert_eq!(task(&mut one, &id)["status"], "cancelled");

    assert!(run(&mut one, "due whenever").is_err());
    assert!(run(&mut one, "make tea").is_err());
    assert!(
        one.try_call("typed.run", json!({ "text": "done" }))
            .is_err()
    );
    let list = one.call("list.add", json!({ "name": "Groceries" }));
    let went = one.call("typed.run", json!({ "text": "list groc" }));
    assert_eq!(went["list"], list);
}

#[test]
fn a_keymap_is_laid_over_the_macs_keys() {
    let (_, mut one, _) = pair();
    let keys = |one: &mut Browser, text: &str, id: &str| {
        let answer = one.call("view.keymap", json!({ "text": text }));
        let command = answer["commands"]
            .as_array()
            .unwrap()
            .iter()
            .find(|command| command["id"] == id)
            .unwrap()
            .clone();
        (command, answer)
    };
    let (shipped, _) = keys(&mut one, "", "taskComplete");
    assert_eq!(shipped["keys"], json!(["space", "x"]));
    assert_eq!(shipped["changed"], false);
    let mine = r#"[{ "bindings": { "x": null, "z": "taskComplete" } }]"#;
    let (changed, answer) = keys(&mut one, mine, "taskComplete");
    assert_eq!(changed["keys"], json!(["space", "z"]));
    assert_eq!(changed["changed"], true);
    assert_eq!(answer["issues"], json!([]));
    let (_, answer) = keys(
        &mut one,
        r#"[{ "bindings": { "q": "nothing" } }]"#,
        "goToday",
    );
    assert_eq!(answer["issues"].as_array().unwrap().len(), 1);
    assert_eq!(
        one.call("view.key", json!({ "key": "Shift+Cmd+K" })),
        "cmd+shift+k"
    );
    assert!(one.try_call("view.key", json!({ "key": "cmd+" })).is_err());
}

#[test]
fn history_goes_back_to_a_step_and_forward_again() {
    let (_, mut one, _) = pair();
    let inbox = one.inbox();
    for text in ["One", "Two", "Three", "Four"] {
        one.call("task.add", json!({ "text": text, "listId": inbox }));
    }
    let steps = one.call("view.history", Value::Null);
    assert_eq!(steps[0]["label"], "New Task");
    one.call("history.goTo", json!({ "id": steps[2]["id"] }));
    assert_eq!(one.titles(&inbox), ["One", "Two"]);
    let after = one.call("view.history", Value::Null);
    assert_eq!(after[0]["undone"], true);
    // Forward to the last but one, not all the way.
    one.call("history.goTo", json!({ "id": steps[1]["id"] }));
    assert_eq!(one.titles(&inbox), ["One", "Two", "Three"]);
    one.call("history.goTo", json!({ "id": steps[0]["id"] }));
    assert_eq!(one.titles(&inbox), ["One", "Two", "Three", "Four"]);
    assert!(
        one.try_call("history.goTo", json!({ "id": "gone" }))
            .is_err()
    );
}

#[test]
fn reminders_are_the_cores() {
    let (_, mut one, _) = pair();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let id = one.call("task.add", json!({ "text": "Take the bread out" }));
    one.call(
        "task.edit",
        json!({ "id": id, "patch": { "dueAtMs": now + 60_000 } }),
    );
    let mut asked = json!({
        "dueTime": true, "dueToday": false, "dueTodayMinute": 540,
        "dailiesLeft": false, "dailiesLeftMinute": 1200, "fromMs": now,
    });
    let set = one.call("view.reminders", asked.clone());
    assert_eq!(set[0]["body"], "Take the bread out");
    assert_eq!(set[0]["taskId"], id);
    assert_eq!(set[0]["fireAtMs"], now + 60_000);
    asked["dueTime"] = json!(false);
    assert_eq!(one.call("view.reminders", asked), json!([]));
}

fn channel(hex: &str, at: usize) -> f64 {
    let value = f64::from(u8::from_str_radix(&hex[at..at + 2], 16).unwrap()) / 255.;
    if value <= 0.03928 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

fn contrast(a: &Value, b: &Value) -> f64 {
    let light = |hex: &Value| {
        let hex = hex.as_str().unwrap();
        0.2126 * channel(hex, 1) + 0.7152 * channel(hex, 3) + 0.0722 * channel(hex, 5)
    };
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[test]
fn every_theme_keeps_its_words_legible() {
    let (_, mut one, _) = pair();
    one.call(
        "theme.import",
        json!({ "name": "meadow.json",
            "text": include_str!("../../../shared/themes/zed/meadow.json") }),
    );
    // Words close to the page in both appearances.
    one.call(
        "theme.import",
        json!({ "name": "fog", "text": r##"{ "name": "Fog", "seeds": {
            "light": { "background": "#e0e0e0", "foreground": "#a0a0a0", "accent": "#c8d8c8" },
            "dark": { "background": "#505050", "foreground": "#808080", "accent": "#606070" } } }"## }),
    );
    let all = one.call("view.themes", Value::Null);
    let all = all["themes"].as_array().unwrap();
    assert!(all.len() >= 7, "{}", all.len());
    for theme in all {
        let drawn = one.call("view.theme", json!({ "selected": theme["id"] }));
        for appearance in ["light", "dark"] {
            let colours = &drawn[appearance];
            for under in ["paper", "raised", "panel", "hover", "selected"] {
                for word in ["ink", "muted", "primary", "danger"] {
                    let ratio = contrast(&colours[word], &colours[under]);
                    // On a selected row the accent's words are in ink; what is
                    // left of it there is marks, which need 3:1 at least.
                    let needed = if word == "primary" && under == "selected" {
                        2.95
                    } else {
                        4.45
                    };
                    assert!(
                        ratio >= needed,
                        "{} {appearance}: {word} on {under} is {ratio:.2}",
                        theme["name"]
                    );
                }
            }
            let button = contrast(&colours["on-primary"], &colours["primary"]);
            assert!(button >= 4.45, "{} button {button:.2}", theme["name"]);
        }
    }
}

#[test]
fn a_theme_and_its_choice_follow_the_account() {
    let (mut server, mut one, mut two) = pair();
    assert_eq!(one.call("view.theme", json!({}))["id"], "native.theme.one");
    let sea = r##"{ "name": "Sea", "seeds": {
        "light": { "background": "#f4f8f9", "foreground": "#14303a", "accent": "#0b7a8c" } } }"##;
    let made = one.call("theme.import", json!({ "name": "sea.json", "text": sea }));
    assert_eq!(made["name"], "Sea");
    one.call(
        "theme.choose",
        json!({ "selected": made["id"], "appearance": "dark" }),
    );
    one.cycle(&mut server);
    two.cycle(&mut server);
    let there = two.call("view.theme", json!({}));
    assert_eq!(
        (&there["id"], &there["appearance"]),
        (&made["id"], &json!("dark"))
    );
    // Opted out, this browser draws its own.
    let own = two.call(
        "view.theme",
        json!({ "selected": "native.theme.chalk.dark" }),
    );
    assert_eq!(own["locked"], "dark");

    let file = two.call("view.themeFile", json!({ "id": made["id"] }));
    let copy = two.call("theme.import", file);
    assert_eq!(copy["name"], "Sea copy");
    two.call("theme.remove", json!({ "id": made["id"] }));
    // The choice stands; the default is drawn until the theme is back.
    assert_eq!(two.call("view.theme", json!({}))["id"], "native.theme.one");
    assert!(
        two.try_call("theme.import", json!({ "name": "x", "text": "{" }))
            .is_err()
    );
    assert_eq!(two.call("view.themes", Value::Null)["broken"], json!([]));
}

#[test]
fn the_add_form_is_one_step_and_its_choices_win() {
    let (_, mut one, _) = pair();
    let list = one.call("list.add", json!({ "name": "Work" }));
    let id = one.call(
        "task.create",
        json!({
            "text": "Write the report 45m #work !3", "listId": list, "notes": "Two pages",
            "dueDay": "2027-07-02", "priority": 1, "today": true,
        }),
    );
    let made = task(&mut one, &id);
    assert_eq!(made["title"], "Write the report");
    assert_eq!(made["listId"], list);
    assert_eq!(made["estimateSeconds"], 45 * 60);
    assert_eq!(made["priority"], 1);
    assert_eq!(made["tags"], json!(["work"]));
    assert_eq!(made["notes"], "Two pages");
    assert_eq!(made["dueAtMs"], 1_814_482_800_000_i64);
    assert_eq!(made["plannedToday"], true);
    one.call("undo", Value::Null);
    assert!(one.try_call("view.task", json!({ "id": id })).is_err());
    // The first word is always the title's, as on every add line.
    let length = one.call("task.create", json!({ "text": "45m" }));
    assert_eq!(task(&mut one, &length)["title"], "45m");
    one.call("undo", Value::Null);
    assert!(
        one.try_call("task.create", json!({ "text": "  " }))
            .is_err()
    );
}

#[test]
fn everything_can_be_written_out() {
    let (_, mut one, _) = pair();
    one.call("task.add", json!({ "text": "Pack the tent" }));
    let markdown = one.call("view.export", json!({ "format": "markdown" }));
    assert!(markdown.as_str().unwrap().contains("Pack the tent"));
    let text = one.call("view.export", json!({ "format": "json" }));
    assert!(serde_json::from_str::<Value>(text.as_str().unwrap()).is_ok());
    // Diagnostics are shared with strangers, so hold nothing written here.
    let diagnostics = one.call("view.diagnostics", Value::Null);
    assert_eq!(diagnostics["lists"], 1);
    assert!(!diagnostics.to_string().contains("tent"));
}
