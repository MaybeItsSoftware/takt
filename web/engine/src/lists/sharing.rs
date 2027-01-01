//! Shared lists: who is in one, and what the worker needs of the core to
//! share, join, leave and stop (`web/src/worker/sharing.ts`, which makes the
//! requests `desktop/src/sync/sharing.rs` makes).

use crate::engine::{Answer, Fail, Id, Open, args};
use serde::Deserialize;
use serde_json::{Value, json};
use takt_core::sync::spaces::{self, SharedList};

#[derive(Deserialize)]
struct Body {
    body: String,
}

#[derive(Deserialize)]
struct Invite {
    body: String,
    server: String,
}

#[derive(Deserialize)]
struct Typed {
    text: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Member {
    id: String,
    account_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Forget {
    space_id: String,
    stopped: bool,
}

pub(super) fn call(open: &Open, method: &str, value: Value) -> Option<Answer> {
    let core = &open.core;
    Some(match method {
        "view.sharing" => args(value).and_then(|list: Id| {
            Ok(match core.shared_list(list.id)? {
                Some(shared) => drawn(&shared),
                None => Value::Null,
            })
        }),
        "space.share" => args(value).and_then(|list: Id| {
            let name = core.shareable_list_name(list.id.clone())?;
            let shared = core.shared_list(list.id.clone())?;
            Ok(json!({
                "path": spaces::sync_spaces_path(),
                "body": spaces::sync_share_list_body(list.id, name),
                "invitesPath": shared
                    .map(|shared| spaces::sync_space_invites_path(shared.space_id)),
            }))
        }),
        "space.record" => args(value).and_then(|answer: Body| {
            let shared = core.record_shared_space(answer.body)?;
            Ok(json!({
                "name": shared.name,
                "listId": shared.list_id,
                "invitesPath": spaces::sync_space_invites_path(shared.space_id),
            }))
        }),
        "space.invite" => args(value).and_then(|invite: Invite| {
            let made = spaces::sync_decode_invite(invite.body)?;
            Ok(json!({
                "link": spaces::sync_invite_link(invite.server, made.code.clone()),
                "code": spaces::sync_invite_code_grouped(made.code),
            }))
        }),
        "space.code" => args(value).and_then(|typed: Typed| {
            let code = spaces::sync_invite_code(typed.text)
                .ok_or_else(|| Fail::new("refused", "That isn’t an invite link or code."))?;
            Ok(json!({
                "path": spaces::sync_invite_path(code.clone()),
                "acceptPath": spaces::sync_accept_invite_path(code),
            }))
        }),
        "space.preview" => args(value).and_then(|answer: Body| {
            let preview = spaces::sync_decode_invite_preview(answer.body)?;
            Ok(json!({ "owner": preview.owner_email, "joined": preview.joined }))
        }),
        "space.leave" => args(value).and_then(|list: Id| {
            let shared = known(open, &list.id)?;
            if shared.is_owner() {
                return Err(Fail::new(
                    "refused",
                    "It’s your list: stop sharing it instead.",
                ));
            }
            let you = shared.your_account_id().ok_or_else(|| {
                Fail::new(
                    "refused",
                    "Sync hasn’t said who you are in this list yet.",
                )
            })?;
            Ok(json!({
                "spaceId": shared.space_id,
                "path": spaces::sync_space_member_path(shared.space_id.clone(), you.into()),
            }))
        }),
        "space.stop" => args(value).and_then(|list: Id| {
            let shared = known(open, &list.id)?;
            if !shared.is_owner() {
                return Err(Fail::new(
                    "refused",
                    "Only its owner can stop sharing it. You can leave it.",
                ));
            }
            Ok(json!({
                "spaceId": shared.space_id,
                "path": spaces::sync_space_path(shared.space_id.clone()),
            }))
        }),
        "space.forget" => args(value).and_then(|gone: Forget| {
            core.forget_shared_space(gone.space_id, gone.stopped)?;
            Ok(Value::Null)
        }),
        "space.member" => args(value).and_then(|member: Member| {
            let shared = known(open, &member.id)?;
            Ok(json!({
                "path": spaces::sync_space_member_path(shared.space_id, member.account_id),
            }))
        }),
        _ => return None,
    })
}

fn known(open: &Open, id: &str) -> Result<SharedList, Fail> {
    open.core
        .shared_list(id.to_string())?
        .ok_or_else(|| Fail::new("gone", "That list isn’t shared."))
}

fn drawn(shared: &SharedList) -> Value {
    json!({
        "owner": shared.is_owner(),
        "members": shared.members.iter().map(|member| json!({
            "accountId": member.account_id,
            "email": member.email,
            "owner": member.role == "owner",
            "you": member.you,
        })).collect::<Vec<_>>(),
    })
}
