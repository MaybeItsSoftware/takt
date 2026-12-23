# Automations

Status: steps 0 to 4 and 6 built, 8 December 2026; step 5 (the desktop
inspector line, view and form) is next, then ramps. The code is
`core/src/automations.rs`; the agent's tools are in docs/mcp-server.md.

As built, the first version differs from the design below in small ways:
`task_completed` scopes are ids (`task`, `under`, `in_list`, `in_folder`),
not names; there is no `endsAt` or `undoneAt`, since a firing key that
includes the completion time already lets a re-completed task fire again;
and a `once` counts as done when it has a firing, rather than by a stored
`doneAt`, so undoing a firing cannot make it fire twice.

## Why

"Switch USTM daily to 45 minutes (ask Claude)" is a task whose only job is to
remind someone to edit something else on a date. That is a rule run by hand:
the trigger is 16 December, the action is changing a daily's estimate, and
the person is the engine. An automation is that rule written down so Takt
runs it.

They are called **automations**, not rules: "rules" already means a filter
list's or a board column's rules (`board_rules.rs`, `filter_lists.rs`).

## What already behaves like one

Takt has several trigger-and-action pairs, each built as its own feature:

| Trigger | Action | Where |
|---|---|---|
| A waiting task's follow-up time passes | Make a "Follow up with …" task | `waiting.rs`, `make_due_follow_ups` |
| A commitment's parent is completed | Archive the daily, close the subtask | `commitments.rs`, `tasks::set_status` |
| A repeating task is completed | Write its next occurrence | `recurrence.rs` |
| A habit's day comes or ends | Put it in its column, or take it out | `habits.rs`, `reconcile_habits` |
| The day changes | Reset the conditions to the day's start | `day_start.rs` |

These stay as they are. Automations are the general form for everything not
worth a feature of its own, and they reuse the same two techniques these
already use: a **pass** that runs on a tick and writes what has come due, and
**deterministic ids**, so two devices that both fire the same thing make the
same row and sync merges them (`waiting::follow_up_task_id`).

## Step 0: the desktop runs no engines

The Rust desktop app never calls `reconcile_habits`,
`reconcile_waiting_follow_ups` or the day start. Only Android does
(`ForegroundEngines.kt`, every 30 s while it is in the foreground). The
retired Swift Mac app did, and the doc comment there still says "the Mac runs
the same pass". So with only the Mac open, a habit is never put in its
column (the USTM commitment sat in Backlog while its `placementColumn` was
`today`), no follow-up is made, and the day never resets its conditions.

Fix this first, whatever happens to the rest of this plan. Add a desktop
engine tick that mirrors `ForegroundEngines`: once at launch and on wake, then
every 30 s: day start, then habits, then follow-ups. Each is one read when
nothing is due. Automations then join the same tick.

## The model

An automation is **when** (a trigger), optionally **only if** (a check), and
**then** (one or more actions), with a **mode**:

- **once**: fires one time, then is marked done and stays readable;
- **every**: fires every time its trigger happens, until disabled or its end
  date.

```json
{
  "name": "USTM to 45 minutes",
  "mode": "once",
  "when": { "at": "2026-12-16T00:00" },
  "then": [
    { "daily_set": { "task": "829B8E74-…", "title": "Write USTM for 45 minutes", "estimate_minutes": 45 } }
  ]
}
```

```json
{
  "name": "Review a COMP task three days after finishing it",
  "mode": "every",
  "when": { "task_completed": { "in_folder": "Computer Science" } },
  "then": [
    { "task_create": { "title": "Review: {task.title}", "parent": "{task.parent}", "start_in_days": 3 } }
  ]
}
```

`{task.…}` placeholders read the task that fired an event trigger. A small,
closed set (`title`, `id`, `parent`, `list`), not a template language.

### First version

Triggers:

- **`at`**: a local date and time, once, or a weekday or every-N-days cycle
  for `every` (the same schedule shape dailies use, `periodic.rs`).
- **`task_completed`**: a given task, or any task in a list, folder or
  subtree.

Actions:

- **`daily_set`**: a daily's title, estimate, schedule or metric targets
  (what `daily_update` and `workspace_task_update` already change).
- **`task_create`**: title, where (list, parent), column, start or due as an
  offset in days.
- **`task_update`**: column, status, priority, start or due.

That covers the USTM case and most "do X after Y" chains.

### Later

- **Streak and metric triggers**: "after 7 days in a row", "when the script
  passes 60 minutes". The metric is already read (`metricSourceJSON`).
- **Ramps**: a daily that steps up on its own, 10 → 20 → 45 minutes, each
  step after N completed days. It is a sequence of `daily_set` actions on
  streak triggers, but worth a single form because it is the most common
  wish.
- **Condition triggers**: when Campus starts holding, put these in Today.
- **Notify**: a device notification. This is per device, like reminders
  (`docs/reminders.md`), so it fires on the device that runs the pass and
  does not sync.
- **Checks** ("only if"): a filter list's rules, reused as the check, so
  there is one rule language and not two.

## Storage

Two tables in a new migration (`v44_automations`), both synced:

- **`automations`**: `id`, `workspaceId`, `name`, `mode`, `whenJSON`,
  `checkJSON`, `thenJSON`, `enabled`, `endsAt`, `disabledReason`,
  `createdAt`, `updatedAt`, `doneAt` (a `once` that has fired). This table
  is journalled: making, editing or deleting an automation is an undo step
  like any other edit.
- **`automation_firings`**: `id`, `automationId`, `firingKey`, `firedAt`,
  `undoneAt`. The id is `SHA-256("takt.automation:<automationId>:<firingKey>")`,
  where the key is the scheduled time for `at` and the completed task's id
  and completion time for `task_completed`. Two devices that fire the same
  automation make the same row, and anything an action creates takes an id
  derived from the firing id. So a double firing merges, just as follow-ups
  do.

`automation_firings` is **not** journalled, like focus sessions: it records
what happened. If it were journalled, undoing a firing would delete its
record, and the next pass would fire it again.

## When it runs

- **Time triggers**: `reconcile_automations(now, zone)`, run in the engine
  tick after habits and follow-ups. It is one read when nothing is due.
  Firings missed while every device was closed fire on the next pass, once
  each, oldest first. A `once` that is more than 7 days late asks first, and
  does not fire unseen.
- **Event triggers**: inside the write that causes them, in the same
  transaction. `tasks::set_status` already has a hook for this
  (`tick_instead_of_completing`). So completing a task and what it set off
  are one undo step, and undoing the completion undoes the automation too.
  The firing row stays, with `undoneAt` set, so completing the task again
  fires it again, as it should.

### Undo

A time-triggered firing is its own journalled step, labelled
"Automation: <name>". This differs from follow-ups, which are not journalled.
A follow-up only adds a task, but an automation can change things you already
have, so you must be able to take it back. Undoing it marks the firing
`undoneAt` and does not refire.

### Loops

An action can set off an event trigger. That chaining is the point ("when
phase 1's last task is done, open phase 2"), so it is allowed, with two
limits:

- **A depth limit of 5 per original write.** Past that, the chain stops, and
  the automation that would have fired is disabled with a reason.
- **One firing per automation per event.** The firing key makes a second one
  a no-op, which breaks cycles.

### When the target goes

If an action's task, daily or list is deleted, the automation is disabled
with a reason ("Write USTM for 45 minutes was deleted"), not left to fail on
every pass. Undoing the delete does not re-enable it on its own. It shows as
disabled with the reason.

## Seeing them

Nothing should change without a way to see why.

- **The inspector**: a task or daily an automation will change, or that
  triggers one, shows "1 automation" with what it will do and when. This is
  the main way in.
- **An Automations view** in the sidebar's system section: every
  automation, what is next and when, what last fired, and the disabled ones
  with their reasons.
- **Undo history** already names each time-triggered firing.

The editor can start small: the agent writes most automations at first (see
below). A form for the first version's triggers and actions comes after the
view.

## The agent

New MCP tools:

- **`automation_list`** (read-only), with the next firing time of each;
- **`automation_create`**, **`automation_update`**, **`automation_delete`**
  (writes, so each goes through the approval card).

These need `agent_tools.rs` classification, `agent_hints.rs`, the tool-count
test and `docs/mcp-server.md` updated. The CLI gets `takt ws auto
list|new|edit|rm`.

With these, "from the 16th make it 45 minutes" becomes one approved
`automation_create`, with no reminder task at all.

## Steps

0. **Desktop engine tick**: day start, habits, follow-ups, mirroring
   Android. Independent, and worth shipping on its own.
1. **Core**: the migration, types, validation (a known trigger, actions whose
   targets exist), deterministic firing ids, and tests for double firing
   across two databases merged by the sync rules.
2. **Time triggers**: `reconcile_automations` with `daily_set`,
   `task_create` and `task_update`, journalled per firing; the late-`once`
   rule; disabling on a missing target.
3. **Event triggers**: `task_completed` from `tasks::set_status`, in the
   same step, with the depth limit.
4. **Agent and CLI**: the four MCP tools and `takt ws auto`.
5. **Desktop**: the inspector line, then the Automations view, then a form.
6. **Android**: call `reconcile_automations` from `ForegroundEngines`; show
   the inspector line.
7. **Later**: streaks and metrics, ramps, condition triggers, notify, checks.

## Decided

7 December 2026:

- **A `once` more than 7 days late does not fire unseen.** It is disabled
  with the reason "Missed on <date>"; enabling it again fires it on the next
  pass.
- **The `{task.…}` set stays small** (`title`, `id`, `parent`, `list`) for
  now.
- **Ramps come before streak triggers**, as the first item after the first
  version.
