# Sticky

Post-it notes, to-dos and reminders for Windows, written in Rust. Type what you mean:
"remind me to clean the coffee machine at 4pm" becomes a reminder that pops up at 4pm.

## Install or upgrade

Download `sticky-setup.exe` from the [latest release](https://github.com/mversion/sticky/releases/latest)
and run it. It installs for your account only (no admin) into `%LOCALAPPDATA%\Programs\Sticky`,
adds Sticky to the Start menu and to Settings > Apps (uninstall it there), can start it with
Windows and add a Kite launcher command, and closes any other copy that is running.
The exe isn't signed, so Windows SmartScreen may warn the first time: More info > Run anyway.

Or without the window, in PowerShell:

```powershell
irm https://raw.githubusercontent.com/mversion/sticky/main/install.ps1 | iex
```

After that Sticky updates itself: the tray helper checks the GitHub releases twice a day and
installs a new version when no Sticky window is open (Settings > Updates, or tray > Check for
updates to do it now). Your notes and settings live in `%USERPROFILE%\.sticky` and survive
upgrades and uninstalling.

## Using it

| How | What happens |
|---|---|
| **Ctrl+Alt+N** (Settings > Quick-add hotkey) | Quick-add box on the main display (Settings > Open Sticky on: main display, a particular screen, or where the mouse is) |
| Start menu: Sticky | The main window |
| Tray icon | Left-click opens Sticky; right-click: quick add, sticky note, settings, log, updates, quit |
| Kite launcher: `p` Tab *text* Enter | Adds it straight away (`sticky kite` sets this up) |
| `sticky add <text>` | Adds from a script or another launcher |

Quick add: Enter adds, Esc closes, Ctrl+O opens the full window, Ctrl+, opens settings. It closes
when you click away.

The main window has All open (grouped by folder), each folder (+ next to Folders adds one; right-click a folder to rename, move or delete it, or give it a colour and an icon), Reminders, Notes, Done, an
Activity log and a searchable Settings page. Click an item to open its details in a pane on the right (drag its edge to resize); hover for pin and delete.
An optional always-on-top sticky note shows open items and what got done today.

## What you can type

- `remind me to …`, `reminder: …`, `don't forget to …` turn on the pop-up; any time on its own does too (setting)
- times: `at 4pm`, `4:30pm`, `16:30`, `at 4` (1-6 means afternoon), `noon`, `tonight`, `tomorrow morning`, `this arvo`
- relative: `in 10 min`, `in 2h`, `in an hour`, `in half an hour`, `in 3 days`
- dates: `today`, `tomorrow`, `friday`, `next week`, `25/12` (day first), `3 jan`, `dec 1st`
- repeats: `every day`, `daily`, `every weekday`, `every weekend`, `every monday`, `every mon, wed and fri`, `weekly`, `fortnightly`, `monthly`, `yearly`, `every other day`, `every 3 days`, `every 2 weeks`, `every 30 minutes`, `every 2h`, `hourly`, and for those `between 9am and 5pm` / `from 9 to 5`. The item editor has the same as Microsoft To Do (daily, weekdays, weekly, monthly, yearly, custom) plus every N minutes or hours
- priority: `!` `!!` `!!!`, `!high`, `p1`, `urgent`, `asap`
- folder: `#upnext`, `#later`, `#today`, `#someday` (prefixes work: `#up`); other `#words` become tags
- `note: …` makes a note (no tick box); anything added on the Notes page is a note
- web addresses (`https://…`, `www.…`) stay as typed and show as clickable link chips
- a Claude session link (`claude://claude.ai/epitaxy/local_…`) is a link too, in the text or the
  notes: it shows as a "Claude session" chip and opens that session in the Claude desktop app.
  No other app link is clickable (`file://`, `ms-settings://` and the rest stay plain text)

Click an item to edit it: notes, steps (ticking the last step ticks the item off; a repeating one moves to its next time with its steps cleared), when, pop-up, repeat, folder, priority, type. Steps can be ticked on the reminder pop-up too.

Reminder pop-ups stay on top with Done, Snooze and more snooze choices, and play a sound you pick in Settings > Reminders (Alarm by default, with a Test button, a loudness boost up to x8, music turned down while it plays, and an option to repeat it every minute until you respond). Reminders missed while the
PC was off pop up when it's back.

## Alerts from Home Assistant

Settings > Home Assistant connects Sticky to your Home Assistant (its address plus a long-lived
access token from your Home Assistant profile, Security tab; the token is stored encrypted with
Windows DPAPI). The background helper keeps a websocket open and turns these into pop-ups:

- **3D prints**: a printer from the Moonraker integration finishing, being cancelled or failing,
  with a photo from its camera (the printer's own camera by default, or any camera you pick).
  A print that ended while the PC was off pops up when Sticky reconnects (up to 12 hours later).
- **Doorbell**: when someone presses the doorbell (a Reolink, or any doorbell with a
  `binary_sensor.*_visitor`), Sticky plays a ding-dong and pops up with the doorbell's camera
  shown live (about three pictures a second) for 3 minutes; click the picture to watch again.
- **Anything else**: a Home Assistant notification whose ID starts with `sticky` pops up and is
  then cleared. A Markdown picture in the message, `![](/api/camera_proxy/camera.x)` or
  `![](https://…)`, shows on the pop-up. **Copy webhook setup** copies a ready-made automation
  with a webhook trigger, so any service can send an alert:

  ```
  POST https://<your home assistant>/api/webhook/sticky-<random>
  {"title": "Print done", "message": "Took 2h", "camera": "camera.printer"}   ("image": "https://…" works too)
  ```

  Keep the webhook address private: anyone who has it can send you alerts.

A line `open: rustdesk:<id>` in the message becomes a **Connect with RustDesk** button on the
pop-up (it runs `rustdesk.exe --connect <id>`, so a saved password is used) and is left out of
the text; `open: beeper:<chat id>` gives Open in Beeper. For example, an automation that waits for
a wake-on-LAN switch's PC to answer after someone turns it on can pop up "PC is on, connect".

Locally, `sticky alert <text> [--detail <text>] [--picture <file>] [--error|--stay]` pops one up
from a script. `--error` makes it a red error alert; `--stay` keeps an ordinary alert on screen
until you close it (the issues tracker's "ready to check" alerts use this).

An alert isn't a task: **Close** (or ticking it in the list) removes it rather than counting it as
done. Pop-ups stack in the corner from Settings, oldest nearest the corner; when one closes the
others slide along to fill the gap. Drag one away and it stays where you put it.

Home alerts (the printer, the doorbell, Home Assistant automations, webhooks and `sticky alert`)
close themselves after 5 minutes on screen, so you don't come back to a pile of them. The mouse
on a pop-up holds the timer. Change the time, or 0 to keep them, in Settings > Reminders >
Close home alerts after. Chat alerts, your own reminders, error alerts and alerts sent with
`--stay` always wait for you.

## Chat alerts through Beeper

Sticky can pop up new messages from chats on any network Beeper Desktop has (Slack, WhatsApp,
Telegram, Messenger, Instagram, LinkedIn and more), so you don't need each app installed.
Settings > Chat alerts > **Connect to Beeper** opens Beeper's approval page; approve Sticky there
(read only; the token is stored encrypted with Windows DPAPI). Then pick the chats under
**Chats to watch**.

The helper asks Beeper Desktop's local API (`127.0.0.1:23373`) every 5 seconds. Each new message
from someone else pops up as an alert with **Open in Beeper**; several at once come as one pop-up.
A chat added later starts from then, and messages that arrived while the PC was off pop up when
the helper starts. Beeper has to be running on this PC.

## Sync across devices

Settings > Sync > **Sign in with Google** keeps your tasks, notes and folders the same on every PC
and the phone app. Your browser opens Google's account picker; Sticky catches the answer on a
local port and hands the one-time code to the sync server, which signs you in (the Google app
secret stays on the server). The session is stored encrypted with Windows DPAPI.

- A change here goes up within seconds; changes made elsewhere come down within 30 seconds.
- Each item and each folder syncs on its own, and the newest change wins. Deletes carry across.
- Signing in on a second PC merges its items and folders with what's already there.
- Home alerts (printer, doorbell, Home Assistant, chats) stay on the PC that showed them.
- Sign out keeps everything on this PC; it just stops syncing.

The phone app is in [`android/`](android/README.md): the same items with reminders as
notifications. Download it from `https://sticky.mversion.com/app/android/latest.json`'s file.

The server is in [`server/`](server/README.md): a small Rust service with SQLite, run in Docker at
home and published as `sticky.mversion.com`. Only Google accounts on its allowed list can sign in,
and each account has its own items.

## How it's built

One small exe (about 6 MB) that runs in roles, so nothing heavy stays in memory:

| Role | Memory | Runs |
|---|---|---|
| `daemon`: tray, hotkey, reminder clock, update check, sync, Home Assistant connection, chat alerts | about 2 MB private | always (HKCU Run key `Sticky`) |
| `ui`: quick add and the main window | about 65 MB, mostly the GL driver | while open |
| `popup`: a reminder | about 65 MB | until you act on it |
| `note`: the desktop sticky note | about 65 MB | only if turned on |

Data lives in `%USERPROFILE%\.sticky`: `items.json` (all items; other tools can read it),
`log.jsonl` (activity), `settings.json` (hand edits apply within a second) and `sync.json` (who's
signed in and how far this PC has synced). It is kept out of
AppData on purpose, because packaged (MSIX) apps that start Sticky get their own copy of AppData.

### Commands

```
sticky                      quick add               sticky add <text>       add without a window
sticky open|settings|log    main window on a page   sticky done|undo <id>   tick or untick
sticky note                 the desktop note        sticky export           all items as JSON
sticky kite [keyword]       add the Kite runner     sticky update           install the latest release
sticky setup                installer window        sticky install          install without a window
sticky uninstall [--quiet]  remove it               sticky version
sticky alert <text> [--detail <text>] [--picture <file>] [--error|--stay]   pop up an alert now
sticky delete <id>          delete an item          sticky sync             sync now
```

### Developing

```powershell
cargo test
cargo build --release
```

`STICKY_HOME=<folder>` runs against a test data folder, beside the real copy (it gets its own
window locks). `tools\grab.ps1 -Title "Sticky" -Out x.png [-ProcessId n]` screenshots a Sticky
window. `sticky ha-import` copies the desk dashboard's Home Assistant sign-in into the settings,
`sticky ha-watch` runs only the Home Assistant connection, `sticky beeper-watch` only the chat alerts, and `STICKY_FAKE_PRINT_END=1` makes it
send a print alert as soon as it connects. `STICKY_SETTINGS_SEARCH=<words>` pre-fills the settings
search and `STICKY_EDIT=<id>` opens that item's details pane, and `STICKY_NO_FOCUS=1` opens windows
without taking keyboard focus (for screenshots), `STICKY_MUTE=1` plays no sounds and
`STICKY_FAKE_DOORBELL=1` makes the helper act as if the doorbell was pressed once it connects.
For sync tests, run the server locally with `STICKY_DEV_LOGIN=1` and sign a test data folder in
with `STICKY_SYNC_DEV=1 sticky sync-dev-login <server> <email>`.

### Releasing

```powershell
.\scripts\release.ps1 0.2.0
```

That sets the version in `Cargo.toml`, runs the tests, commits, tags `v0.2.0` and pushes. The
GitHub Actions workflow builds `sticky.exe`, publishes it with its SHA-256 as a release, and
running copies update themselves.

## Licence

MIT
