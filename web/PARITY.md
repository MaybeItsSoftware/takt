# The web app and the other apps

What a person can do in the Mac app (`desktop/src`), Android (`mobile/android`)
and the iPhone app (`mobile/ios`), and whether the web does it. Read from the
source on 1 January 2027, and compared with `docs/parity.md`; where the two
differ, the source won.

- **Done**: works on the web, by the core's rules, on the same synced rows.
- **Missing**: can be done in a browser and isn't yet.
- **Needs setup**: built, but off until something outside this repository exists.
- **Not in a browser**: a browser has no way to do it. The note says what.

## Today

| Feature | In | Web | Notes |
| --- | --- | --- | --- |
| The day in sections, finish time, estimate against logged | all | Done | |
| Dailies with progress; tick, skip today | all | Done | |
| Up next, and what is ruled out by where you are | all | Done | |
| Add a task to today | all | Done | |
| Arrange the day by dragging, and move up / down | all | Done | |
| Put a task off: tomorrow, next week | phones | Done | |
| Time logged and tasks done today and this week | all | Done | Under the finish time |
| Say where you are and how long you have | all | Done | |
| Arrange dailies | Mac | Done | |
| The day's calendar events | all | Needs setup | As Google Calendar, below |
| Time worked without the timer | all | Done | |
| Daily measured in pages, words and so on: record a number | Mac | Done | |

## Focus

| Feature | In | Web | Notes |
| --- | --- | --- | --- |
| Start, pause, resume, complete, end a session; queue | all | Done | |
| Choose the block's length; an open-ended timer | all | Done | |
| Break after a block, break length, back to work | all | Done | |
| Rate a finished block, ×0, points and today's total | all | Done | |
| "Focus points" off | all | Done | Off to start with, as on the Mac |
| Log and keep the task open | all | Done | |
| Alert when a block or a break ends | all | Done | While Takt is open in a tab |
| Alert after Takt is closed | all | Not in a browser | A closed page can't wait for a time; push from the server would be a new service |
| A block left running or paused from another day | phones | Done | One left paused is settled; one left running may still be running on another device, so it asks how it went instead |
| Focus page: ladder with reasons, mode, free time | all | Done | |
| See the queue, start the next one | all | Done | |
| Stage anyway, defer until, pin, reset the order | phones | Done | |
| Floating panel over other windows, menu bar clock | Mac | Not in a browser | The clock is in the tab's title instead |
| Lock screen and notification controls, Live Activity | phones | Not in a browser | |
| Blocking other apps (focus lock) | planned | Not in a browser | A page can't see or stop other apps. No app ships it yet (`docs/focus-lock-plan.md`) |

## Review

| Feature | In | Web | Notes |
| --- | --- | --- | --- |
| Timeline of a day's blocks, day by day | all | Done | |
| Time by task, points | all | Done | |
| Progress over 7, 30 … days: focused, finished, added, net | all | Done | |
| What was finished, by day; reopen, reveal | all | Done | |
| One task's progress | Mac, iPhone | Done | For a daily: today, the week, the month and its goal |

## Lists

| Feature | In | Web | Notes |
| --- | --- | --- | --- |
| Inbox, lists, folders, nested lists, Everything, filter lists | all | Done | |
| New list or folder; rename, archive a list | all | Done | |
| Rename, move, delete a folder; new one inside another | all | Done | |
| Delete, complete, reopen a list | all | Done | |
| Archived lists: see and restore | all | Done | |
| Move a list between folders; order lists and folders; drag | all | Done | |
| Colour and icon | Mac, iPhone | Done | The colour syncs; the icon is this browser’s own, as the Mac’s is the Mac’s |
| Prioritise lists and order them | all | Done | |
| Pin a nested list; archive one | all | Done | |
| Convert a list to a task, a task to a list, take a branch out as a list | all | Done | |
| Make a filter list, edit its rules | Mac | Done | |
| List settings: root task, what it needs | Mac | Done | |
| Share a list: invite, join, people, remove, leave, stop | all | Done | |
| Choose where new tasks go | Mac | Done | |

## Outline

| Feature | In | Web | Notes |
| --- | --- | --- | --- |
| Nesting, folding, hide finished, add, tick | all | Done | |
| Drag to reorder and to nest, by mouse and by touch | all | Done | |
| Fold all, unfold all | all | Done | |
| Add above, below, or inside a task | all | Done | |
| Rename in place | Mac, iPhone | Done | |
| Blocked and later tasks under their own headings | all | Done | |
| Hide tasks that start later | Mac | Done | |
| Cancel and reinstate a task | all | Done | |
| Act on several tasks at once | none | – | No app has it |

## Board

| Feature | In | Web | Notes |
| --- | --- | --- | --- |
| Columns, cards, move a card, add a card | all | Done | |
| Drag cards by touch | phones | Done | |
| Add, rename, move, remove a column | all | Done | |
| Column rules; default columns | Mac | Done | |
| Subtasks on a card, with ticks | all | Done | |

## Matrix

| Feature | In | Web | Notes |
| --- | --- | --- | --- |
| Urgent and important grid, what isn't placed, drag to place | all | Done | |

## A task

| Feature | In | Web | Notes |
| --- | --- | --- | --- |
| Title, notes, due, start, estimate, priority, tags, list, subtasks | all | Done | |
| Plan for today, daily on set days with a target | all | Done | |
| Repeat presets; changing one turn of a repeat or the series | all | Done | |
| Skip one turn, or stop the series, when deleting | Mac | Done | |
| Blocked by: add, make, remove; what waits on this | all | Done | |
| Waiting on someone, with follow-ups | all | Done | |
| What it needs: conditions, any of, not; inherited ones | all | Done | |
| Links: add, open, remove | all | Done | |
| Habit: how often, appears in, missed days, end | all | Done | |
| Commit periodically | Mac | Done | |
| Daily every few days; its goal in pages or words | all, Mac | Done | |
| Times before it is done | Mac | Done | |
| Minimum block, finish in one sitting | all | Done | |
| Board column and matrix place | phones | Done | |
| Apply conditions and start to subtasks | all | Done | |
| Assign to someone in a shared list; who added it | all | Done | |
| Work logged, when it was made | all | Done | |
| Notes full size, with a Markdown preview | all, Mac | Done | |
| Notes kept in an Obsidian file | Mac | Not in a browser | Needs the vault folder on this computer |
| Agent context on a task or list | Mac | Done | Text other tools read |

## Conditions

| Feature | In | Web | Notes |
| --- | --- | --- | --- |
| Add, rename, file, archive, order, merge | all | Done | |
| What one provides; the device one means | all | Done | |
| What each day starts with | Mac | Done | |
| The tasks that need one | Mac | Done | |
| Places on a map | Mac | Done | Each opens on OpenStreetMap in a new tab; no map is drawn in the page |

## Finding and keys

| Feature | In | Web | Notes |
| --- | --- | --- | --- |
| Search tasks and notes | all | Done | |
| Include finished tasks; reveal in its list | all | Done | |
| Find commands, lists and tasks in one box | all | Done | |
| Typed commands (`due friday 9am`) | Mac | Done | |
| The Mac's keys, and a page that lists them | Mac | Done | Less the few a browser keeps for itself, such as ⌘T and ⌘N |
| Changing keys | Mac | Done | |
| Undo and redo | all | Done | |
| History: go back to a step | all | Done | |
| Back and forward | Mac | Done | The browser's |
| Full add form: when, how long, priority, needs, where | phones | Done | |
| Quick add from anywhere, system hotkeys | Mac, phones | Not in a browser | An installed Takt gets an Add shortcut on its icon |

## Settings

| Feature | In | Web | Notes |
| --- | --- | --- | --- |
| Light, dark, or the system's; themes; your own; import, export | all | Done | |
| Fonts and text size | all | Done | |
| How rows are framed | Android | Done | |
| What a row does as it is finished, sound | all | Done | |
| Reminders: due times, due today, dailies left | all | Done | While Takt is open in a tab |
| Ask before deleting | Mac | Done | Off to start with: undo is always offered |
| Export as Markdown or JSON | all | Done | |
| Version and licences | all | Done | |
| Open at login, menu bar item | Mac | Not in a browser | |
| Diagnostics | Mac | Done | |

## Account

| Feature | In | Web | Notes |
| --- | --- | --- | --- |
| Email and password, reset, sign out, sync | all | Done | |
| Google sign-in | all | Done | |
| Apple sign-in | all | Done | Through the auth server, as the Mac does; not yet tried against Apple itself |
| Devices, change the password, delete the account | all | Done | Deleting doesn’t revoke Apple’s own record of the sign-in |
| Takt Sync status | all | Done | |
| Buying Takt Sync | phones | Not in a browser | Sold by the App Store and Google Play only, as on the Mac |
| Your own server | all | Done | It has to name the page in `WEB_APP_ORIGINS` |
| Works without a connection | all | Done | The built page is kept by a service worker |

## Integrations

| Feature | In | Web | Notes |
| --- | --- | --- | --- |
| Google Calendar: events in Today, timed tasks both ways | all | Needs setup | A Google web client for the site (README.md). Google lets a page in for an hour at a time, so it asks again after that; staying connected needs the server to keep the longer token |
| Google Tasks mirror | Mac | Missing | The Mac keeps the record of what it has mirrored on the Mac. A second mirror without it would make every task twice, so that record has to sync first |
| Link files from Google Drive | all | Missing | Google’s file picker needs an API key and a web client for the site. A Drive link can be pasted on a task |
| Google Docs word and page counts | Mac | Missing | Needs the Drive picker’s leave for each file; a count can be typed |
| Word and page counts from Obsidian, Beat, Pages files | Mac | Not in a browser | Files on the computer |
| Checkvist import | Mac | Done | List by list; the key isn’t kept |
| Agent panel (Claude Code, Codex) | Mac | Not in a browser | Runs a program on the Mac |
| MCP server, `takt` command, adding Takt to assistants | Mac | Not in a browser | Programs on the computer |
| Daily log files | Mac | Not in a browser | Files on the computer |
| Home-screen widgets, watch apps, quick settings tile | phones | Not in a browser | |
