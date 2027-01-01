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
| Time logged and tasks done today and this week | all | Missing | |
| Say where you are and how long you have | all | Missing | |
| Arrange dailies | Mac | Missing | |
| The day's calendar events | all | Missing | |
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
| What was finished, by day; reopen, reveal | all | Missing | |
| One task's progress | Mac, iPhone | Missing | |

## Lists

| Feature | In | Web | Notes |
| --- | --- | --- | --- |
| Inbox, lists, folders, nested lists, Everything, filter lists | all | Done | |
| New list or folder; rename, archive a list | all | Done | |
| Rename, move, delete a folder; new one inside another | all | Missing | |
| Delete, complete, reopen a list | all | Missing | |
| Archived lists: see and restore | all | Missing | |
| Move a list between folders; order lists and folders; drag | all | Missing | |
| Colour and icon | Mac, iPhone | Missing | |
| Prioritise lists and order them | all | Missing | |
| Pin a nested list; archive one | all | Missing | |
| Convert a list to a task, a task to a list, take a branch out as a list | all | Missing | |
| Make a filter list, edit its rules | Mac | Missing | |
| List settings: root task, what it needs | Mac | Missing | |
| Share a list: invite, join, people, remove, leave, stop | all | Missing | |
| Choose where new tasks go | Mac | Missing | |

## Outline

| Feature | In | Web | Notes |
| --- | --- | --- | --- |
| Nesting, folding, hide finished, add, tick | all | Done | |
| Drag to reorder and to nest, by mouse and by touch | all | Missing | Mouse only, and only among siblings |
| Fold all, unfold all | all | Missing | |
| Add above, below, or inside a task | all | Missing | |
| Rename in place | Mac, iPhone | Missing | |
| Blocked and later tasks under their own headings | all | Missing | |
| Hide tasks that start later | Mac | Missing | |
| Cancel and reinstate a task | all | Missing | |
| Act on several tasks at once | none | – | No app has it |

## Board

| Feature | In | Web | Notes |
| --- | --- | --- | --- |
| Columns, cards, move a card, add a card | all | Done | |
| Drag cards by touch | phones | Missing | |
| Add, rename, move, remove a column | all | Missing | |
| Column rules; default columns | Mac | Missing | |
| Subtasks on a card, with ticks | all | Missing | |

## Matrix

| Feature | In | Web | Notes |
| --- | --- | --- | --- |
| Urgent and important grid, what isn't placed, drag to place | all | Missing | |

## A task

| Feature | In | Web | Notes |
| --- | --- | --- | --- |
| Title, notes, due, start, estimate, priority, tags, list, subtasks | all | Done | |
| Plan for today, daily on set days with a target | all | Done | |
| Repeat presets; changing one turn of a repeat or the series | all | Missing | Typed only |
| Skip one turn, or stop the series, when deleting | Mac | Missing | |
| Blocked by: add, make, remove; what waits on this | all | Missing | Shown only |
| Waiting on someone, with follow-ups | all | Missing | Shown only |
| What it needs: conditions, any of, not; inherited ones | all | Missing | Shown only |
| Links: add, open, remove | all | Missing | Shown only |
| Habit: how often, appears in, missed days, end | all | Missing | |
| Commit periodically | Mac | Missing | |
| Daily every few days; its goal in pages or words | all, Mac | Missing | |
| Times before it is done | Mac | Missing | |
| Minimum block, finish in one sitting | all | Missing | |
| Board column and matrix place | phones | Missing | |
| Apply conditions and start to subtasks | all | Missing | |
| Assign to someone in a shared list; who added it | all | Missing | |
| Work logged, when it was made | all | Missing | |
| Notes full size, with a Markdown preview | all, Mac | Missing | |
| Notes kept in an Obsidian file | Mac | Not in a browser | Needs the vault folder on this computer |
| Agent context on a task or list | Mac | Missing | Text other tools read |

## Conditions

| Feature | In | Web | Notes |
| --- | --- | --- | --- |
| Add, rename, file, archive, order, merge | all | Missing | |
| What one provides; the device one means | all | Missing | |
| What each day starts with | Mac | Missing | |
| The tasks that need one | Mac | Missing | |
| Places on a map | Mac | Missing | |

## Finding and keys

| Feature | In | Web | Notes |
| --- | --- | --- | --- |
| Search tasks and notes | all | Done | |
| Include finished tasks; reveal in its list | all | Missing | |
| Find commands, lists and tasks in one box | all | Missing | |
| Typed commands (`due friday 9am`) | Mac | Missing | |
| The Mac's keys, and a page that lists them | Mac | Missing | A few work |
| Changing keys | Mac | Missing | |
| Undo and redo | all | Done | |
| History: go back to a step | all | Missing | |
| Back and forward | Mac | Done | The browser's |
| Full add form: when, how long, priority, needs, where | phones | Missing | |
| Quick add from anywhere, system hotkeys | Mac, phones | Not in a browser | An installed Takt gets an Add shortcut on its icon |

## Settings

| Feature | In | Web | Notes |
| --- | --- | --- | --- |
| Light, dark, or the system's; themes; your own; import, export | all | Missing | |
| Fonts and text size | all | Missing | |
| How rows are framed | Android | Missing | |
| What a row does as it is finished, sound | all | Missing | |
| Reminders: due times, due today, dailies left | all | Missing | While Takt is open |
| Ask before deleting | Mac | Missing | |
| Export as Markdown or JSON | all | Missing | |
| Version and licences | all | Missing | |
| Open at login, menu bar item | Mac | Not in a browser | |
| Diagnostics | Mac | Missing | |

## Account

| Feature | In | Web | Notes |
| --- | --- | --- | --- |
| Email and password, reset, sign out, sync | all | Done | |
| Google sign-in | all | Done | |
| Apple sign-in | all | Missing | |
| Devices, change the password, delete the account | all | Missing | |
| Takt Sync status | all | Missing | |
| Buying Takt Sync | phones | Not in a browser | Sold by the App Store and Google Play only, as on the Mac |
| Your own server | all | Missing | |
| Works without a connection | all | Missing | The tasks are here; the page itself isn't kept |

## Integrations

| Feature | In | Web | Notes |
| --- | --- | --- | --- |
| Google Calendar: events in Today, timed tasks both ways | all | Missing | |
| Google Tasks mirror | Mac | Missing | |
| Link files from Google Drive | all | Missing | |
| Google Docs word and page counts | Mac | Missing | |
| Word and page counts from Obsidian, Beat, Pages files | Mac | Not in a browser | Files on the computer |
| Checkvist import | Mac | Missing | |
| Agent panel (Claude Code, Codex) | Mac | Not in a browser | Runs a program on the Mac |
| MCP server, `takt` command, adding Takt to assistants | Mac | Not in a browser | Programs on the computer |
| Daily log files | Mac | Not in a browser | Files on the computer |
| Home-screen widgets, watch apps, quick settings tile | phones | Not in a browser | |
