//! Calendars, files and imports: what the core makes of other services'
//! answers. The core builds each request and reads each answer; the worker
//! only sends them (`src/worker/google.ts`, `src/worker/checkvist.ts`).

use crate::engine::{Answer, Fail, Open, args, now_ms};
use serde::Deserialize;
use serde_json::{Value, json};
use takt_core::checkvist::{self, CheckvistCall};
use takt_core::google_calendar::{
    self as calendar, GoogleCalendarAgendaKind, GoogleCalendarCall, GoogleCalendarEvent,
    GoogleCalendarHeader, GoogleCalendarHttpRequest, GoogleCalendarPush, GoogleCalendarPushKind,
    GoogleCalendarPushOutcome, GoogleCalendarSettings,
};

/// `None` when the call isn't one of these.
pub(crate) fn call(open: &Open, method: &str, value: Value) -> Option<Answer> {
    Some(match method {
        "view.calendarSettings" => settings(open),
        "calendar.save" => parsed(value, |save| save_settings(open, save)),
        "calendar.request" => parsed(value, calendar_request),
        "calendar.calendars" => parsed(value, calendars),
        "calendar.next" => parsed(value, |page: Page| {
            let page = calendar::google_calendar_events_page(page.calendar_id, page.body)?;
            Ok(json!({ "page": page.next_page_token, "sync": page.next_sync_token }))
        }),
        "calendar.begin" => begin(open),
        "calendar.feed" => parsed(value, |feed: Feed| {
            open.core.set_google_calendar_sync_token(
                feed.calendar_id,
                feed.sync_token,
                now_ms(),
            )?;
            Ok(Value::Null)
        }),
        "calendar.reconcile" => parsed(value, |pass| reconcile(open, pass)),
        "calendar.pushed" => parsed(value, |sent| pushed(open, sent)),
        "calendar.agenda" => parsed(value, |day| agenda(open, day)),
        "checkvist.request" => parsed(value, checkvist_request),
        "checkvist.token" => parsed(value, |reply: Body| {
            checkvist::checkvist_login_token(reply.body)
                .map(|token| json!(token))
                .ok_or_else(|| Fail::new("refused", "Checkvist refused the email or API key."))
        }),
        "checkvist.lists" => parsed(value, |reply: Body| {
            Ok(checkvist::checkvist_lists(reply.body)?
                .iter()
                .filter(|list| list.archived != Some(true))
                .map(|list| json!({ "id": list.id.to_string(), "name": list.name }))
                .collect())
        }),
        "checkvist.import" => parsed(value, |list| import(open, list)),
        _ => return None,
    })
}

fn parsed<T: serde::de::DeserializeOwned>(
    value: Value,
    answer: impl FnOnce(T) -> Answer,
) -> Answer {
    answer(args(value)?)
}

#[derive(Deserialize)]
struct Body {
    body: String,
}

// MARK: - Google Calendar

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    calendar_id: String,
    body: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Feed {
    calendar_id: String,
    sync_token: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Save {
    calendar_id: Option<String>,
    import_events: bool,
    agenda_calendar_ids: Vec<String>,
    task_events: bool,
}

fn settings(open: &Open) -> Answer {
    let now = open.core.google_calendar_settings()?;
    Ok(json!({
        "calendarId": now.calendar_id,
        "importEvents": now.import_events,
        "agendaCalendarIds": now.agenda_calendar_ids,
        "taskEvents": open.core.google_calendar_task_events()?,
    }))
}

fn save_settings(open: &Open, save: Save) -> Answer {
    let core = &open.core;
    // Each is a row of its own, so only what changed is written over what
    // another device may have said.
    if core.google_calendar_task_events()? != save.task_events {
        core.set_google_calendar_task_events(save.task_events, now_ms())?;
    }
    let next = GoogleCalendarSettings {
        calendar_id: save.calendar_id,
        import_events: save.import_events,
        agenda_calendar_ids: save.agenda_calendar_ids,
    };
    if core.google_calendar_settings()? != next {
        core.set_google_calendar_settings(next, now_ms())?;
    }
    Ok(Value::Null)
}

#[derive(Deserialize)]
#[serde(
    tag = "read",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum Read {
    Calendars {
        page_token: Option<String>,
        token: String,
    },
    Changes {
        calendar_id: String,
        sync_token: Option<String>,
        page_token: Option<String>,
        token: String,
    },
    Window {
        calendar_id: String,
        from_ms: i64,
        to_ms: i64,
        page_token: Option<String>,
        token: String,
    },
}

fn request_json(request: &GoogleCalendarHttpRequest) -> Value {
    json!({
        "method": request.method,
        "url": request.url,
        "headers": request.headers.iter()
            .map(|header| (header.name.clone(), json!(header.value)))
            .collect::<serde_json::Map<_, _>>(),
        "body": request.body,
    })
}

fn calendar_request(read: Read) -> Answer {
    let (call, token) = match read {
        Read::Calendars { page_token, token } => {
            (GoogleCalendarCall::Calendars { page_token }, token)
        }
        Read::Changes {
            calendar_id,
            sync_token,
            page_token,
            token,
        } => (
            GoogleCalendarCall::Changes {
                calendar_id,
                sync_token,
                page_token,
            },
            token,
        ),
        Read::Window {
            calendar_id,
            from_ms,
            to_ms,
            page_token,
            token,
        } => (
            GoogleCalendarCall::Window {
                calendar_id,
                from_ms,
                to_ms,
                page_token,
            },
            token,
        ),
    };
    Ok(request_json(&calendar::google_calendar_request(
        call, token,
    )))
}

fn calendars(reply: Body) -> Answer {
    let page = calendar::google_calendar_calendars(reply.body)?;
    Ok(json!({
        "calendars": page.calendars.iter().map(|one| json!({
            "id": one.id,
            "name": one.summary,
            "primary": one.is_primary,
            "canWrite": one.can_write,
            "color": one.color,
        })).collect::<Vec<_>>(),
        "page": page.next_page_token,
    }))
}

fn begin(open: &Open) -> Answer {
    Ok(open.core.google_calendar_begin_pass(now_ms())?.map_or(
        Value::Null,
        |pass| json!({ "calendarId": pass.calendar_id, "syncToken": pass.sync_token }),
    ))
}

fn events(pages: Vec<Page>) -> Result<Vec<GoogleCalendarEvent>, Fail> {
    let mut all = Vec::new();
    for page in pages {
        all.extend(calendar::google_calendar_events_page(page.calendar_id, page.body)?.events);
    }
    Ok(all)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pass {
    calendar_id: String,
    pages: Vec<String>,
    /// The feed was read whole rather than from where it was left.
    full: bool,
    token: String,
}

const KINDS: [(&str, GoogleCalendarPushKind); 4] = [
    ("create", GoogleCalendarPushKind::Create),
    ("update", GoogleCalendarPushKind::Update),
    ("delete", GoogleCalendarPushKind::Delete),
    ("tag", GoogleCalendarPushKind::Tag),
];

fn reconcile(open: &Open, pass: Pass) -> Answer {
    let id = pass.calendar_id.clone();
    let pages = pass
        .pages
        .into_iter()
        .map(|body| Page {
            calendar_id: id.clone(),
            body,
        })
        .collect();
    let merged = open.core.google_calendar_reconcile(
        pass.calendar_id,
        events(pages)?,
        pass.full,
        pass.token,
        now_ms(),
        open.zone.clone(),
    )?;
    Ok(json!({
        "updated": merged.tasks_updated,
        "imported": merged.tasks_imported,
        "pushes": merged.pushes.iter().map(|push| json!({
            "taskId": push.task_id,
            "calendarId": push.calendar_id,
            "eventId": push.event_id,
            "kind": KINDS.iter().find(|(_, kind)| *kind == push.kind).map(|(name, _)| name),
            "request": request_json(&push.request),
            "onConflict": push.on_conflict.as_ref().map(request_json),
            "agreed": push.agreed_json,
        })).collect::<Vec<_>>(),
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Sent {
    task_id: String,
    calendar_id: String,
    event_id: String,
    kind: String,
    agreed: Option<String>,
    status: u16,
    body: String,
}

/// Files Google's answer to a write. The request itself has been sent, and
/// the core reads only whose it was, so an empty one stands in for it.
fn pushed(open: &Open, sent: Sent) -> Answer {
    let (_, kind) = KINDS
        .into_iter()
        .find(|(name, _)| *name == sent.kind)
        .ok_or_else(|| Fail::new("badCall", "no such write"))?;
    let push = GoogleCalendarPush {
        task_id: sent.task_id,
        calendar_id: sent.calendar_id,
        event_id: sent.event_id,
        kind,
        request: GoogleCalendarHttpRequest {
            method: String::new(),
            url: String::new(),
            headers: Vec::<GoogleCalendarHeader>::new(),
            body: None,
        },
        on_conflict: None,
        agreed_json: sent.agreed,
    };
    Ok(
        match open
            .core
            .google_calendar_record_push(push, sent.status, sent.body, now_ms())?
        {
            GoogleCalendarPushOutcome::Done => json!({ "outcome": "done" }),
            GoogleCalendarPushOutcome::Unauthorized => json!({ "outcome": "unauthorized" }),
            GoogleCalendarPushOutcome::Failed { detail } => {
                json!({ "outcome": "failed", "detail": detail })
            }
        },
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Day {
    from_ms: i64,
    to_ms: i64,
    pages: Vec<Page>,
}

/// The day's events, less those that stand for tasks: Today lists the tasks
/// itself.
fn agenda(open: &Open, day: Day) -> Answer {
    Ok(open
        .core
        .google_calendar_agenda(events(day.pages)?, day.from_ms, day.to_ms)?
        .iter()
        .filter(|entry| entry.kind == GoogleCalendarAgendaKind::Event)
        .map(|entry| {
            json!({
                "id": entry.id,
                "title": entry.title,
                "startMs": entry.start_ms,
                "endMs": entry.end_ms,
                "allDay": entry.all_day,
                "calendarId": entry.calendar_id,
                "link": entry.html_link,
            })
        })
        .collect())
}

// MARK: - Checkvist

#[derive(Deserialize)]
#[serde(
    tag = "read",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum Ask {
    Login { username: String, key: String },
    Lists { token: String },
    Tasks { token: String, list_id: String },
}

/// The core's request, with the token moved from its header into the address:
/// Checkvist takes either, and tells browsers they may not send the header.
fn checkvist_request(ask: Ask) -> Answer {
    let (call, token) = match ask {
        Ask::Login { username, key } => (
            CheckvistCall::Login {
                username,
                remote_key: key,
            },
            None,
        ),
        Ask::Lists { token } => (CheckvistCall::Lists, Some(token)),
        Ask::Tasks { token, list_id } => (
            CheckvistCall::Tasks {
                list_id,
                with_notes: true,
            },
            Some(token),
        ),
    };
    let request = checkvist::checkvist_request(
        checkvist::DEFAULT_BASE_URL.into(),
        call,
        token,
        String::new(),
    )?;
    let mut url = request.url;
    let mut headers = serde_json::Map::new();
    for header in request.headers {
        if header.name.eq_ignore_ascii_case("x-client-token") {
            let join = if url.contains('?') { '&' } else { '?' };
            let token: String = header
                .value
                .bytes()
                .map(|byte| match byte {
                    b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                        (byte as char).to_string()
                    }
                    _ => format!("%{byte:02X}"),
                })
                .collect();
            url = format!("{url}{join}token={token}");
        } else if !header.name.eq_ignore_ascii_case("user-agent") {
            headers.insert(header.name, json!(header.value));
        }
    }
    Ok(json!({ "method": request.method, "url": url, "headers": headers, "body": request.body }))
}

#[derive(Deserialize)]
struct Imported {
    id: String,
    name: String,
    body: String,
}

/// One checklist as a list here. One that came in before is brought up to
/// date rather than made twice: the core knows each task by its Checkvist id,
/// whichever device brought it.
fn import(open: &Open, list: Imported) -> Answer {
    let tasks = checkvist::checkvist_tasks(list.body, true)?;
    let seeds = checkvist::checkvist_import_seeds(format!("checkvist:{}:", list.id), tasks);
    let workspace = open.workspace()?;
    if seeds.is_empty() {
        let made = open
            .core
            .create_list(workspace, list.name, None, now_ms())?;
        return Ok(json!({ "listId": made.id, "added": 0, "updated": 0 }));
    }
    let outcome = open
        .core
        .import_tasks(workspace, list.name, "checkvist".into(), seeds, now_ms())?
        .ok_or_else(|| Fail::new("gone", "The list couldn’t be made."))?;
    Ok(json!({
        "listId": outcome.list_id,
        "added": outcome.inserted_task_ids.len(),
        "updated": outcome.updated_task_ids.len(),
    }))
}
