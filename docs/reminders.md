# Reminders

Local notifications for what is due. Each device keeps its own settings (Settings → Reminders on the Mac, iPhone and
Android), off until switched on:

| Reminder | Default | Goes off |
|---|---|---|
| At a task's start or due time | — | when an open task's start *time* or due *time* comes |
| Due today | 09:00 | each day something is due, naming it (timed or a due day) |
| Dailies left | 20:00 | each day with dailies due and not yet ticked, naming them |

Nothing is sent from a server: the sync server never reads what a task says (`docs/e2e-sync-plan.md`), so reminders
are scheduled on the device. The settings don't sync, since they're about which device buzzes. Every platform uses
the same keys: `reminders.dueTime.enabled`, `reminders.dueToday.enabled`/`.minute`,
`reminders.dailiesLeft.enabled`/`.minute` (minutes after local midnight).

## What goes off: the core

`core/src/reminders.rs`, `CoreWorkspace.reminders(settings, now, zone, days, limit)`, decides every reminder for the
next `days` local days, soonest first. A client never works it out itself; it hands the list to the platform. A start on a day alone (midnight) does not ring, and a start that equals the due
time rings once. This is what stands in for a calendar event's alert: Google Tasks keeps no time, so it cannot ring
at one. Ids are
stable (`start.<task>`, `due.<task>`, `today.<day>`, `dailies.<day>`), so setting the list again replaces in place. Open tasks only:
not done, not archived, not lists, not inside a closed or archived list item. A daily counts as done for the day when
its contribution for that local calendar day has `completedAt`.

## Which apps ring at a task's time

| App | Rings | Limits |
|---|---|---|
| Mac (`desktop/`) | yes | only while the app is running; one missed by more than ten minutes is not shown |
| iPhone | yes | set a week ahead, so a task added on another device rings only after the iPhone app next runs; off until switched on |
| Android | yes | within a ten-minute window; off until switched on |
| Wear OS, `takt` CLI and MCP | no | |

## Mac and iPhone

- **Mac**: `desktop/src/state/reminders.rs` asks the core every twenty seconds and shows what has just fallen due.
- **iPhone**: `Sources/TaktWorkspace/WorkspaceReminders.swift` holds `ReminderPreferences` (UserDefaults) and
  `ReminderScheduler`, which replaces every pending `takt.reminder.*` request with calendar-triggered ones. iOS keeps
  at most 64 pending notifications per app, so it asks for a week, at most 48.
  `mobile/ios/TaktMobile/Features/Reminders/ReminderService.swift` runs it on every `WorkspaceModel` change; a tap
  opens the task's inspector.

Text is fixed when set, so a reminder written on another device after the app last ran isn't set until the app next
opens or syncs.

## Android

`mobile/android/app/.../reminders/Reminders.kt`. Each reminder is an alarm with a ten-minute window
(`AlarmManager.setWindow`) rather than an exact alarm, which needs a permission Play only gives alarm-clock apps. When
one goes off, `ReminderReceiver` asks the core again *then*: a task finished since stays quiet, the text is current,
and the alarms are set again. So Android keeps reminding without the app being opened. Alarms are set again after a
restart, an app update, or a clock or time-zone change (`ReminderRescheduleReceiver`). Android 13 and later ask for
notification permission when the first reminder is switched on.
