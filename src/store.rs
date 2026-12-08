//! Items, the activity log and where everything lives on disk.
//!
//! Data sits in `%USERPROFILE%\.sticky` (not AppData: Claude and other MSIX apps get a private
//! copy of AppData, so a copy started from them would see different data).
//! `items.json` is the single source of truth and is shared by every Sticky process and by the
//! desk dashboard tile. Writers take `store.lock`, re-read, change, and replace the file atomically.

use chrono::{DateTime, Datelike, Duration, Local, NaiveDate};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::time::SystemTime;

pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("STICKY_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join(".sticky")))
        .unwrap_or_else(|| PathBuf::from(".sticky"));
    let _ = fs::create_dir_all(&base);
    base
}
pub fn items_path() -> PathBuf {
    data_dir().join("items.json")
}
pub fn log_path() -> PathBuf {
    data_dir().join("log.jsonl")
}
pub fn settings_path() -> PathBuf {
    data_dir().join("settings.json")
}
pub fn request_path() -> PathBuf {
    data_dir().join("ui.request")
}
pub fn mtime(p: &PathBuf) -> Option<SystemTime> {
    fs::metadata(p).and_then(|m| m.modified()).ok()
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Task,
    Note,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
    #[default]
    None,
    Low,
    Medium,
    High,
}
impl Priority {
    pub const ALL: [Priority; 4] = [Priority::None, Priority::Low, Priority::Medium, Priority::High];
    pub fn label(self) -> &'static str {
        match self {
            Priority::None => "No priority",
            Priority::Low => "Low",
            Priority::Medium => "Medium",
            Priority::High => "High",
        }
    }
}

pub use crate::repeat::Repeat;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Step {
    pub text: String,
    #[serde(default)]
    pub done: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Item {
    pub id: u64,
    pub text: String,
    #[serde(default)]
    pub kind: Kind,
    #[serde(default)]
    pub done: bool,
    pub created: DateTime<Local>,
    #[serde(default)]
    pub done_at: Option<DateTime<Local>>,
    /// When it is due. With `remind` set, a pop-up appears at this time.
    #[serde(default)]
    pub due: Option<DateTime<Local>>,
    /// Due on a day with no particular time.
    #[serde(default)]
    pub all_day: bool,
    #[serde(default)]
    pub remind: bool,
    /// The pop-up for the current `due` has been shown.
    #[serde(default)]
    pub fired: bool,
    #[serde(default)]
    pub snoozed_until: Option<DateTime<Local>>,
    #[serde(default)]
    pub repeat: Option<Repeat>,
    #[serde(default)]
    pub priority: Priority,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub pinned: bool,
    /// Manual order inside a category (lower first).
    #[serde(default)]
    pub order: i64,
    /// Steps (sub-tasks). Ticking the last one ticks the item off.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<Step>,
    /// Your own notes on the item (several lines, links work).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    /// A second line, for alerts ("Took 11h 56m").
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
    /// Where an alert came from ("3D printer", "Home Assistant"); empty for your own items.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    /// A picture file in `.sticky\pictures`, shown on the pop-up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    /// A sound for this item's pop-up instead of the usual one (the doorbell's ding-dong).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sound: String,
    /// A Home Assistant camera the pop-up shows live for a few minutes (the doorbell).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub live: String,
    /// Where the alert's Open button goes: "beeper:<chat id>" opens that chat in Beeper.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub open: String,
    /// An alert that stays on screen until it's closed (`sticky alert --stay`), instead of
    /// closing itself like a home alert. Alerts stay on this PC, so this never syncs.
    #[serde(default, skip_serializing_if = "is_false")]
    pub stay: bool,
    /// Sync: the item's id on every device (empty for alerts, which stay on this PC).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub uid: String,
    /// Sync: when it last changed, in milliseconds since 1970.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub updated: i64,
    /// Sync: changed here and not yet sent.
    #[serde(default, skip_serializing_if = "is_false")]
    pub dirty: bool,
}

fn is_zero(n: &i64) -> bool {
    *n == 0
}
fn is_false(b: &bool) -> bool {
    !*b
}

/// A synced item deleted here, still to be sent so other devices drop it too.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Gone {
    pub uid: String,
    pub at: i64,
}

pub fn now_ms() -> i64 {
    Local::now().timestamp_millis()
}

/// A new sync id: 32 hex characters, random enough to never meet another device's.
pub fn new_uid() -> String {
    use sha2::{Digest, Sha256};
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    h.write_u32(std::process::id());
    let seed = format!("{}{:?}{}", h.finish(), std::thread::current().id(), std::env::var("COMPUTERNAME").unwrap_or_default());
    Sha256::digest(seed.as_bytes()).iter().take(16).map(|b| format!("{b:02x}")).collect()
}

impl Item {
    /// Alerts (printer, doorbell, Home Assistant, chats) belong to the PC that showed them.
    pub fn syncs(&self) -> bool {
        self.source.is_empty()
    }

    /// Whether the item shows in `folder`'s list: its own folder, and with `gather_today` the Today
    /// folder also lists anything due today from every other folder (it stays in its own as well).
    pub fn in_folder(&self, folder: &str, gather_today: bool) -> bool {
        self.category == folder
            || (gather_today && folder.eq_ignore_ascii_case("today") && self.due.is_some_and(|d| d.date_naive() == Local::now().date_naive()))
    }

    /// Does the item match a search? Every word typed has to turn up somewhere: the text, notes,
    /// steps, folder, tags or an alert's details. Punctuation counts as a space, so "ai pet" finds
    /// "github.com/x/ai-pet", and "aipet" finds it too.
    pub fn matches(&self, query: &str) -> bool {
        let words = search_text(query);
        if words.trim().is_empty() {
            return true;
        }
        let mut hay = String::new();
        for s in [&self.text, &self.notes, &self.detail, &self.category, &self.source] {
            hay.push_str(s);
            hay.push(' ');
        }
        for t in &self.tags {
            hay.push_str(t);
            hay.push(' ');
        }
        for st in &self.steps {
            hay.push_str(&st.text);
            hay.push(' ');
        }
        let hay = search_text(&hay);
        let joined: String = hay.split_whitespace().collect();
        words.split_whitespace().all(|w| hay.contains(w) || joined.contains(w))
    }
}

/// Text made ready for searching: lower case, with anything that isn't a letter or digit as a space.
pub fn search_text(s: &str) -> String {
    s.chars().map(|c| if c.is_alphanumeric() { c.to_lowercase().next().unwrap_or(c) } else { ' ' }).collect()
}

/// Every searched word appears in `text` (for the activity log).
pub fn text_matches(text: &str, query: &str) -> bool {
    let hay = search_text(text);
    let joined: String = hay.split_whitespace().collect();
    search_text(query).split_whitespace().all(|w| hay.contains(w) || joined.contains(w))
}

impl Item {
    /// When the next pop-up is due, if any.
    pub fn alarm_at(&self) -> Option<DateTime<Local>> {
        if self.done || !self.remind {
            return None;
        }
        if let Some(s) = self.snoozed_until {
            return Some(s);
        }
        if self.fired {
            return None;
        }
        self.due
    }
    pub fn is_overdue(&self, now: DateTime<Local>) -> bool {
        if self.done {
            return false;
        }
        match self.due {
            Some(d) if self.all_day => d.date_naive() < now.date_naive(),
            Some(d) => d < now,
            None => false,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Data {
    #[serde(default = "one")]
    pub next_id: u64,
    #[serde(default)]
    pub items: Vec<Item>,
    /// Written on every save so readers (the desk dashboard) can show "as of".
    #[serde(default)]
    pub saved: Option<DateTime<Local>>,
    /// Sync: deletes not yet sent.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gone: Vec<Gone>,
}
fn one() -> u64 {
    1
}

impl Data {
    pub fn get(&self, id: u64) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }
    pub fn get_mut(&mut self, id: u64) -> Option<&mut Item> {
        self.items.iter_mut().find(|i| i.id == id)
    }
    pub fn add(&mut self, mut item: Item) -> u64 {
        item.id = self.next_id.max(self.items.iter().map(|i| i.id + 1).max().unwrap_or(1));
        self.next_id = item.id + 1;
        item.order = self.items.iter().map(|i| i.order).min().unwrap_or(0) - 1;
        let id = item.id;
        self.items.push(item);
        id
    }
}

pub fn load() -> Data {
    let p = items_path();
    match fs::read(&p) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            // Keep the unreadable file aside rather than overwrite it later.
            let bad = p.with_extension(format!("bad-{}.json", Local::now().format("%Y%m%d%H%M%S")));
            let _ = fs::copy(&p, &bad);
            eprintln!("items.json unreadable ({e}); copied to {}", bad.display());
            Data { next_id: 1, ..Default::default() }
        }),
        Err(_) => Data { next_id: 1, ..Default::default() },
    }
}

fn save(data: &mut Data) -> std::io::Result<()> {
    data.saved = Some(Local::now());
    let p = items_path();
    let tmp = p.with_extension("json.tmp");
    let json = serde_json::to_vec_pretty(data).map_err(std::io::Error::other)?;
    fs::write(&tmp, json)?;
    // Retry: a reader (dashboard, other process) may hold the file open for a moment.
    let mut last = Ok(());
    for _ in 0..20 {
        last = fs::rename(&tmp, &p);
        if last.is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    last
}

/// Lock, re-read, change, save. Returns what the closure returns. Items the change touched are
/// stamped for sync (new id, change time, still to send); deleted ones are remembered.
pub fn update<R>(f: impl FnOnce(&mut Data) -> R) -> R {
    update_with(true, f)
}

/// `update` without the sync stamps: for applying what came from the sync server.
pub fn update_synced<R>(f: impl FnOnce(&mut Data) -> R) -> R {
    update_with(false, f)
}

fn update_with<R>(stamp: bool, f: impl FnOnce(&mut Data) -> R) -> R {
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(data_dir().join("store.lock"));
    if let Ok(l) = &lock {
        let _ = l.lock();
    }
    let mut data = load();
    let before: std::collections::HashMap<u64, String> =
        if stamp { data.items.iter().map(|i| (i.id, serde_json::to_string(i).unwrap_or_default())).collect() } else { Default::default() };
    let uids: Vec<String> = if stamp { data.items.iter().filter(|i| !i.uid.is_empty()).map(|i| i.uid.clone()).collect() } else { vec![] };
    let r = f(&mut data);
    if stamp {
        let now = now_ms();
        for i in data.items.iter_mut().filter(|i| i.syncs()) {
            let changed = before.get(&i.id).is_none_or(|b| *b != serde_json::to_string(i).unwrap_or_default());
            if changed {
                if i.uid.is_empty() {
                    i.uid = new_uid();
                }
                i.updated = now.max(i.updated + 1);
                i.dirty = true;
            }
        }
        for u in uids {
            if !data.items.iter().any(|i| i.uid == u) && !data.gone.iter().any(|g| g.uid == u) {
                data.gone.push(Gone { uid: u, at: now });
            }
        }
    }
    if let Err(e) = save(&mut data) {
        eprintln!("save failed: {e}");
    }
    if let Ok(l) = &lock {
        let _ = l.unlock();
    }
    r
}

// ---------------------------------------------------------------- activity log

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct LogEntry {
    pub at: DateTime<Local>,
    pub action: String,
    #[serde(default)]
    pub id: u64,
    #[serde(default)]
    pub text: String,
}

pub fn log(action: &str, id: u64, text: &str) {
    let e = LogEntry { at: Local::now(), action: action.into(), id, text: text.into() };
    if let Ok(line) = serde_json::to_string(&e) {
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(log_path()) {
            let _ = writeln!(f, "{line}");
        }
    }
}

/// The newest `max` entries, newest first.
pub fn read_log(max: usize) -> Vec<LogEntry> {
    let Ok(f) = File::open(log_path()) else { return vec![] };
    let mut all: Vec<LogEntry> = BufReader::new(f)
        .lines()
        .map_while(Result::ok)
        .filter_map(|l| serde_json::from_str(&l).ok())
        .collect();
    all.reverse();
    all.truncate(max);
    all
}

// ---------------------------------------------------------------- shared actions

/// Tick or untick. A repeating item moves to its next occurrence instead of closing.
pub fn set_done(id: u64, done: bool) {
    let msg = update(|d| {
        let item = d.get_mut(id)?;
        if done && item.repeat.is_some() && item.due.is_some() {
            let r = item.repeat.unwrap();
            let mut next = r.next(item.due.unwrap());
            let now = Local::now();
            while next <= now {
                next = r.next(next);
            }
            item.due = Some(next);
            item.fired = false;
            item.snoozed_until = None;
            for st in item.steps.iter_mut() {
                st.done = false;
            }
            return Some(("done (repeats)", item.text.clone()));
        }
        item.done = done;
        item.done_at = done.then(Local::now);
        if done {
            item.snoozed_until = None;
        }
        Some((if done { "done" } else { "reopened" }, item.text.clone()))
    });
    if let Some((a, t)) = msg {
        log(a, id, &t);
    }
}

/// Save an item's steps. When the last one is ticked the item is ticked off (a repeating item moves
/// on to its next time, with its steps unticked, unless `advance` is false because the reminder
/// already moved it); unticking a step of a finished item reopens it. True when it completed.
pub fn set_steps(id: u64, steps: Vec<Step>, advance: bool) -> bool {
    let r = update(|d| {
        let i = d.get_mut(id)?;
        let unticked = i.steps.iter().any(|o| o.done && steps.iter().any(|n| n.text == o.text && !n.done));
        i.steps = steps;
        let all = !i.steps.is_empty() && i.steps.iter().all(|s| s.done);
        Some((all, unticked, i.done, i.repeat.is_some(), i.text.clone()))
    });
    let Some((all, unticked, done, repeats, text)) = r else { return false };
    if all && !done {
        if repeats && !advance {
            update(|d| {
                if let Some(i) = d.get_mut(id) {
                    for st in i.steps.iter_mut() {
                        st.done = false;
                    }
                }
            });
            log("done (repeats)", id, &text);
        } else {
            set_done(id, true);
        }
        log("all steps done", id, &text);
        return true;
    }
    if done && unticked {
        set_done(id, false);
    }
    false
}

pub fn snooze(id: u64, minutes: i64) {
    let until = Local::now() + Duration::minutes(minutes);
    let t = update(|d| {
        d.get_mut(id).map(|i| {
            i.snoozed_until = Some(until);
            i.text.clone()
        })
    });
    if let Some(t) = t {
        log(&format!("snoozed {minutes} min"), id, &t);
    }
}

pub fn dismiss(id: u64) {
    update(|d| {
        if let Some(i) = d.get_mut(id) {
            i.snoozed_until = None;
            i.fired = true;
        }
    });
}

/// Close an alert: it goes from the list altogether rather than counting as a finished task.
pub fn close_alert(id: u64) {
    let t = update(|d| {
        let pos = d.items.iter().position(|i| i.id == id)?;
        Some(d.items.remove(pos).text)
    });
    if let Some(t) = t {
        log("closed alert", id, &t);
    }
}

pub fn delete(id: u64) {
    let t = update(|d| {
        let pos = d.items.iter().position(|i| i.id == id)?;
        Some(d.items.remove(pos).text)
    });
    if let Some(t) = t {
        log("deleted", id, &t);
    }
}

/// Human description of a due time relative to now: "4:00 pm", "Tomorrow 9:00 am", "Fri 26 Dec".
pub fn describe_due(due: DateTime<Local>, all_day: bool, h24: bool) -> String {
    let now = Local::now();
    let today = now.date_naive();
    let d = due.date_naive();
    let time = if h24 { due.format("%H:%M").to_string() } else { fmt_12(due) };
    let day = day_word(d, today);
    match (all_day, day.as_str()) {
        (true, _) => day,
        (false, "Today") => time,
        (false, _) => format!("{day} {time}"),
    }
}

pub fn fmt_12(t: DateTime<Local>) -> String {
    t.format("%-I:%M %P").to_string()
}

pub fn day_word(d: NaiveDate, today: NaiveDate) -> String {
    let diff = (d - today).num_days();
    match diff {
        0 => "Today".into(),
        1 => "Tomorrow".into(),
        -1 => "Yesterday".into(),
        2..=6 => d.format("%A").to_string(),
        _ if d.year() == today.year() => d.format("%a %-d %b").to_string(),
        _ => d.format("%-d %b %Y").to_string(),
    }
}

#[cfg(test)]
mod step_tests {
    use super::*;

    fn item(text: &str, steps: &[(&str, bool)]) -> Item {
        let mut i = crate::ui::item_from(&crate::parse::parse(text, Local::now().naive_local(), &crate::parse::Opts { categories: &[], remind_when_timed: true, default_time: chrono::NaiveTime::from_hms_opt(9, 0, 0).unwrap() }), &crate::settings::Settings::default(), None);
        i.steps = steps.iter().map(|(t, d)| Step { text: t.to_string(), done: *d }).collect();
        i
    }

    #[test]
    fn last_step_completes_and_untick_reopens() {
        let dir = std::env::temp_dir().join(format!("sticky-steps-{}", std::process::id()));
        unsafe { std::env::set_var("STICKY_HOME", &dir) };
        let id = update(|d| d.add(item("pack for the trip", &[("socks", true), ("charger", false)])));
        let mut steps = load().get(id).unwrap().steps.clone();
        steps[1].done = true;
        assert!(set_steps(id, steps.clone(), true));
        assert!(load().get(id).unwrap().done);
        steps[0].done = false;
        assert!(!set_steps(id, steps, true));
        assert!(!load().get(id).unwrap().done, "unticking a step reopens it");

        // a repeating one moves on with its steps unticked
        let id = update(|d| d.add(item("water the plants every day", &[("front", true), ("back", false)])));
        let due = load().get(id).unwrap().due;
        let mut steps = load().get(id).unwrap().steps.clone();
        steps[1].done = true;
        assert!(set_steps(id, steps, true));
        let i = load().get(id).unwrap().clone();
        assert!(!i.done && i.due > due && i.steps.iter().all(|s| !s.done));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod search_tests {
    use super::*;

    #[test]
    fn finds_words_in_notes_and_links() {
        let mut i: Item = serde_json::from_str(r#"{"id":1,"text":"Github.com","created":"2026-12-02T10:00:00+11:00","category":"Up next"}"#).unwrap();
        i.notes = "https://github.com/Hansoll/ai-pet".into();
        for q in ["ai pet", "AI-PET", "aipet", "hansoll", "github ai", "up next", ""] {
            assert!(i.matches(q), "{q}");
        }
        for q in ["ai dog", "petrol"] {
            assert!(!i.matches(q), "{q}");
        }
    }
}
