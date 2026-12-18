//! Sync with the Sticky server (sticky.mversion.com): sign in with Google, then items and
//! folders go both ways between this PC, other PCs and the phone.
//!
//! Every change to an item stamps it (store::update): a sync id, the time and "still to send".
//! A sync sends those and the deletes, plus the folder list when it changed, and gets back
//! whatever changed elsewhere since the last sync. The newest change to an item wins. Alerts
//! (printer, doorbell, Home Assistant, chats) stay on the PC that showed them.

use crate::net::{self, Url};
use crate::settings::Settings;
use crate::store::{self, Item};
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub const DEFAULT_SERVER: &str = "https://sticky.mversion.com";
/// How often to look for changes made elsewhere
const PULL_EVERY: Duration = Duration::from_secs(30);

/// sync.json: who's signed in and how far this PC has synced. Written only by sync code.
#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct State {
    pub server: String,
    pub email: String,
    /// The server's session token, sealed for this Windows account
    pub token: String,
    /// The last change number seen from the server
    pub seq: i64,
    /// Each folder as last synced (lower-case name: its record), to see what changed here
    pub folders_seen: std::collections::BTreeMap<String, Value>,
    /// "ok", "error", "off"
    pub state: String,
    pub detail: String,
    pub at: Option<DateTime<Local>>,
    /// The first sync after signing in went through
    pub first_done: bool,
    /// Note pictures the server has (sent from here, or fetched from it)
    pub pictures: std::collections::BTreeSet<String>,
}

fn path() -> PathBuf {
    store::data_dir().join("sync.json")
}

pub fn load() -> State {
    std::fs::read(path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Read, change, write, under a lock so the helper and the settings page don't trip each other.
fn modify<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(store::data_dir().join("sync.lock"));
    if let Ok(l) = &lock {
        let _ = l.lock();
    }
    let mut s = load();
    let r = f(&mut s);
    if let Ok(j) = serde_json::to_vec_pretty(&s) {
        let tmp = path().with_extension("json.tmp");
        if std::fs::write(&tmp, j).is_ok() {
            let _ = std::fs::rename(&tmp, path());
        }
    }
    if let Ok(l) = &lock {
        let _ = l.unlock();
    }
    r
}

fn server_url(s: &State) -> Option<Url> {
    let addr = if s.server.trim().is_empty() { DEFAULT_SERVER } else { s.server.trim() };
    Url::parse(addr)
}

fn device() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Windows".into())
}

/// The server's error message, or the HTTP code.
fn error_text(code: u32, body: &[u8]) -> String {
    serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|v| v["error"].as_str().map(str::to_string))
        .unwrap_or_else(|| match code {
            502..=504 | 530 => "the sync server isn't reachable right now".into(),
            c => format!("the sync server said HTTP {c}"),
        })
}

// ---------------------------------------------------------------- signing in

/// What the settings page shows while signing in, and its Cancel.
#[derive(Default)]
pub struct SignInProgress {
    /// Google's sign-in link, once the server has said which app to use (for Copy link)
    pub link: Option<String>,
    /// Why the browser didn't open, when it didn't
    pub open_error: Option<String>,
    /// Set by Cancel; the wait stops within a moment
    pub cancel: bool,
}
pub type Progress = std::sync::Arc<std::sync::Mutex<SignInProgress>>;

/// Sign in with Google: opens the browser on Google's account picker, waits (up to 5 minutes,
/// or until Cancel) for the answer on a local port, and hands the one-time code to the server,
/// which swaps it (the app's secret stays on the server). Returns the account's email.
pub fn sign_in(server: &str, progress: &Progress) -> Result<String, String> {
    use crate::beeper::{b64url, enc, query_params, random_hex};
    use std::io::{Read, Write};
    use std::net::TcpListener;
    let server = if server.trim().is_empty() { DEFAULT_SERVER.to_string() } else { server.trim().trim_end_matches('/').to_string() };
    let url = Url::parse(&server).ok_or("That server address doesn't look right")?;
    let (code, body) = net::request(&url, "GET", "/api/auth/config", None, "", &[]).map_err(|e| format!("Can't reach {server}: {e}"))?;
    if code != 200 {
        return Err(error_text(code, &body));
    }
    let cfg: Value = serde_json::from_slice(&body).map_err(|_| "The server's answer wasn't readable".to_string())?;
    let client_id = cfg["desktop_client_id"].as_str().filter(|s| !s.is_empty()).ok_or("Google sign-in isn't set up on the server")?.to_string();

    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let redirect = format!("http://127.0.0.1:{port}/callback");
    let verifier = random_hex(64);
    let challenge = {
        use sha2::{Digest, Sha256};
        b64url(&Sha256::digest(verifier.as_bytes()))
    };
    let state = random_hex(16);
    let auth = format!(
        "https://accounts.google.com/o/oauth2/v2/auth?response_type=code&client_id={}&redirect_uri={}&scope={}&state={state}&code_challenge={challenge}&code_challenge_method=S256&prompt=select_account",
        enc(&client_id),
        enc(&redirect),
        enc("openid email profile")
    );
    let opened = crate::win::open_url(&auth);
    if let Ok(mut p) = progress.lock() {
        p.link = Some(auth.clone());
        p.open_error = opened.err();
    }

    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let end = Instant::now() + Duration::from_secs(300);
    let code = loop {
        if progress.lock().is_ok_and(|p| p.cancel) {
            return Err("Sign-in cancelled.".into());
        }
        if Instant::now() > end {
            return Err("No answer from Google within 5 minutes. Try again, or use Copy link and paste it into your browser.".into());
        }
        let mut conn = match listener.accept() {
            Ok((c, _)) => c,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(200));
                continue;
            }
            Err(e) => return Err(e.to_string()),
        };
        let _ = conn.set_nonblocking(false);
        let _ = conn.set_read_timeout(Some(Duration::from_secs(5)));
        let mut buf = vec![0u8; 8192];
        let n = conn.read(&mut buf).unwrap_or(0);
        let req = String::from_utf8_lossy(&buf[..n]).to_string();
        let target = req.split_whitespace().nth(1).unwrap_or("").to_string();
        let Some(query) = target.strip_prefix("/callback?") else {
            let _ = conn.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            continue;
        };
        let q = query_params(query);
        let (ok, page) = match (q.get("error"), q.get("state"), q.get("code")) {
            (Some(e), _, _) => (Err(format!("Google sign-in was cancelled ({e})")), "Sticky wasn't signed in. You can close this tab."),
            (_, Some(s), Some(c)) if *s == state => (Ok(c.clone()), "Signed in. You can close this tab and go back to Sticky."),
            _ => (Err("Google's answer didn't match".to_string()), "Sticky wasn't signed in. You can close this tab."),
        };
        let html = format!("<!doctype html><meta charset=utf-8><title>Sticky</title><body style=\"font:16px Segoe UI,sans-serif;padding:40px\">{page}</body>");
        let _ = conn.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}", html.len()).as_bytes());
        break ok?;
    };

    let req = json!({ "code": code, "code_verifier": verifier, "redirect_uri": redirect, "device": device() });
    let (status, body) = net::request(&url, "POST", "/api/auth/desktop", None, "application/json", req.to_string().as_bytes()).map_err(|e| format!("Can't reach {server}: {e}"))?;
    if status != 200 {
        return Err(error_text(status, &body));
    }
    let v: Value = serde_json::from_slice(&body).map_err(|_| "The server's answer wasn't readable".to_string())?;
    let token = v["token"].as_str().ok_or("The server sent no session")?;
    let email = v["email"].as_str().unwrap_or("").to_string();
    // everything here goes up on the first sync and merges with what's there already
    signed_in_as(&server, token, &email)
}

/// Testing only: sign in to a server started with STICKY_DEV_LOGIN=1.
pub fn dev_sign_in(server: &str, email: &str) -> Result<String, String> {
    let url = Url::parse(server).ok_or("bad server address")?;
    let req = json!({ "email": email, "device": device() });
    let (status, body) = net::request(&url, "POST", "/api/auth/dev", None, "application/json", req.to_string().as_bytes())?;
    if status != 200 {
        return Err(error_text(status, &body));
    }
    let v: Value = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    signed_in_as(server, v["token"].as_str().unwrap_or(""), email)
}

/// Keep the session and send everything here up on the first sync.
fn signed_in_as(server: &str, token: &str, email: &str) -> Result<String, String> {
    let sealed = crate::secret::seal(token);
    modify(|s| {
        *s = State { server: server.to_string(), email: email.to_string(), token: sealed, state: "ok".into(), detail: "Signed in, first sync next".into(), ..Default::default() };
    });
    store::update_synced(|d| {
        let now = store::now_ms();
        for i in d.items.iter_mut().filter(|i| i.syncs()) {
            if i.uid.is_empty() {
                i.uid = store::new_uid();
            }
            if i.updated == 0 {
                i.updated = now;
            }
            i.dirty = true;
        }
    });
    store::log("signed in to sync", 0, email);
    let _ = sync_once();
    Ok(email.to_string())
}

/// Sign out: the server forgets this PC's session. Items stay on this PC.
pub fn sign_out() {
    let s = load();
    if let (Some(url), Some(token)) = (server_url(&s), crate::secret::open(&s.token)) {
        let _ = net::request(&url, "POST", "/api/auth/signout", Some(&token), "application/json", b"{}");
    }
    modify(|s| {
        let server = s.server.clone();
        *s = State { server, state: "off".into(), detail: "Signed out".into(), ..Default::default() };
    });
    store::log("signed out of sync", 0, "");
}

pub fn signed_in() -> bool {
    crate::secret::open(&load().token).is_some()
}

// ---------------------------------------------------------------- syncing

/// Each folder as a record of its own (so two devices' folders merge): name, place, look.
fn folder_docs(s: &Settings) -> std::collections::BTreeMap<String, Value> {
    s.categories
        .iter()
        .enumerate()
        .map(|(n, c)| {
            let style = s.folder_styles.get(c).cloned().unwrap_or_default();
            (c.to_lowercase(), json!({ "name": c, "order": n, "color": style.color, "icon": style.icon }))
        })
        .collect()
}

/// Put the folders back into settings, in their order (ties by name).
fn set_folders(s: &mut Settings, folders: &std::collections::BTreeMap<String, Value>) {
    let mut list: Vec<&Value> = folders.values().collect();
    list.sort_by(|a, b| {
        let oa = a["order"].as_i64().unwrap_or(0);
        let ob = b["order"].as_i64().unwrap_or(0);
        oa.cmp(&ob).then_with(|| a["name"].as_str().unwrap_or("").cmp(b["name"].as_str().unwrap_or("")))
    });
    s.categories = list.iter().filter_map(|f| f["name"].as_str().map(str::to_string)).filter(|n| !n.is_empty()).collect();
    s.folder_styles.retain(|k, _| s.categories.contains(k));
    for f in list {
        let name = f["name"].as_str().unwrap_or("").to_string();
        let color = f["color"].as_str().unwrap_or("").to_string();
        let icon = f["icon"].as_str().unwrap_or("").to_string();
        if color.is_empty() && icon.is_empty() {
            s.folder_styles.remove(&name);
        } else {
            s.folder_styles.insert(name, crate::settings::FolderStyle { color, icon });
        }
    }
}

/// An item as the server keeps it: everything but this PC's own numbering.
fn item_doc(i: &Item) -> Value {
    let mut v = serde_json::to_value(i).unwrap_or(Value::Null);
    if let Some(o) = v.as_object_mut() {
        o.remove("id");
        o.remove("dirty");
    }
    v
}

fn item_from(rec: &Value) -> Option<Item> {
    let mut v = rec["data"].clone();
    let o = v.as_object_mut()?;
    o.insert("id".into(), json!(0));
    o.insert("uid".into(), rec["uid"].clone());
    o.insert("updated".into(), rec["updated"].clone());
    o.remove("dirty");
    serde_json::from_value(v).ok()
}

/// One round: send what changed here, take what changed elsewhere. Returns (sent, received).
pub fn sync_once() -> Result<(usize, usize), String> {
    let st = load();
    let token = crate::secret::open(&st.token).ok_or("Not signed in")?;
    let url = server_url(&st).ok_or("The server address doesn't look right")?;

    // items from before sync was on get their id now
    if store::load().items.iter().any(|i| i.syncs() && i.uid.is_empty()) {
        store::update_synced(|d| {
            let now = store::now_ms();
            for i in d.items.iter_mut().filter(|i| i.syncs() && i.uid.is_empty()) {
                i.uid = store::new_uid();
                i.updated = i.updated.max(now);
                i.dirty = true;
            }
        });
    }
    let data = store::load();
    let mut changes: Vec<Value> = vec![];
    let mut sent_items: Vec<(String, i64)> = vec![];
    for i in data.items.iter().filter(|i| i.syncs() && i.dirty && !i.uid.is_empty()) {
        changes.push(json!({ "uid": i.uid, "kind": "item", "updated": i.updated, "deleted": false, "data": item_doc(i) }));
        sent_items.push((i.uid.clone(), i.updated));
    }
    let sent_gone: Vec<(String, i64)> = data.gone.iter().map(|g| (g.uid.clone(), g.at)).collect();
    for (uid, at) in &sent_gone {
        changes.push(json!({ "uid": uid, "kind": "item", "updated": at, "deleted": true }));
    }
    // folders added, changed (moved, coloured) or deleted here since the last sync
    let folders_now = folder_docs(&Settings::load());
    let at = store::now_ms();
    let mut folders_sent: Vec<(String, Option<Value>)> = vec![];
    // the first sync after signing in only takes the account's folders; this PC's own extra
    // ones go up on the next sync, so a new device can't reshuffle the order set elsewhere
    for (k, v) in folders_now.iter().filter(|_| st.first_done) {
        if st.folders_seen.get(k) != Some(v) {
            changes.push(json!({ "uid": format!("folder:{k}"), "kind": "folder", "updated": at, "data": v }));
            folders_sent.push((k.clone(), Some(v.clone())));
        }
    }
    for k in st.folders_seen.keys().filter(|k| st.first_done && !folders_now.contains_key(*k)) {
        changes.push(json!({ "uid": format!("folder:{k}"), "kind": "folder", "updated": at, "deleted": true }));
        folders_sent.push((k.clone(), None));
    }

    let req = json!({ "since": st.seq, "changes": changes });
    let (code, body) = match net::request(&url, "POST", "/api/sync", Some(&token), "application/json", req.to_string().as_bytes()) {
        Ok(r) => r,
        Err(e) => return fail(format!("Can't reach the sync server ({e})")),
    };
    if code != 200 {
        return fail(error_text(code, &body));
    }
    let reply: Value = serde_json::from_slice(&body).map_err(|_| "The server's answer wasn't readable".to_string())?;
    let seq = reply["seq"].as_i64().unwrap_or(st.seq);
    let recs = reply["changes"].as_array().cloned().unwrap_or_default();

    let mut folders_in: Vec<(String, Option<Value>)> = vec![];
    let received = store::update_synced(|d| {
        // what was sent is no longer waiting
        for i in d.items.iter_mut() {
            if i.dirty && sent_items.iter().any(|(u, t)| *u == i.uid && *t == i.updated) {
                i.dirty = false;
            }
        }
        d.gone.retain(|g| !sent_gone.iter().any(|(u, t)| *u == g.uid && *t == g.at));
        let mut n = 0;
        for rec in &recs {
            let uid = rec["uid"].as_str().unwrap_or("");
            let updated = rec["updated"].as_i64().unwrap_or(0);
            if rec["kind"].as_str() == Some("folder") {
                let k = uid.strip_prefix("folder:").unwrap_or(uid).to_string();
                // our own change coming back
                if updated == at && folders_sent.iter().any(|(x, _)| *x == k) {
                    continue;
                }
                let deleted = rec["deleted"].as_bool().unwrap_or(false);
                folders_in.push((k, if deleted { None } else { Some(rec["data"].clone()) }));
                continue;
            }
            if uid.is_empty() {
                continue;
            }
            let pos = d.items.iter().position(|i| i.uid == uid);
            // a newer change here, not sent yet, beats it
            if let Some(p) = pos
                && d.items[p].dirty
                && d.items[p].updated > updated
            {
                continue;
            }
            if rec["deleted"].as_bool().unwrap_or(false) {
                if let Some(p) = pos {
                    d.items.remove(p);
                    n += 1;
                }
                d.gone.retain(|g| g.uid != uid);
                continue;
            }
            // deleted here after that change
            if pos.is_none() && d.gone.iter().any(|g| g.uid == uid && g.at >= updated) {
                continue;
            }
            let Some(mut item) = item_from(rec) else { continue };
            item.dirty = false;
            match pos {
                Some(p) => {
                    let same = item_doc(&d.items[p]) == item_doc(&{
                        let mut x = item.clone();
                        x.id = d.items[p].id;
                        x
                    });
                    item.id = d.items[p].id;
                    d.items[p] = item;
                    if !same {
                        n += 1;
                    }
                }
                None => {
                    item.id = d.next_id.max(d.items.iter().map(|i| i.id + 1).max().unwrap_or(1));
                    d.next_id = item.id + 1;
                    d.items.push(item);
                    n += 1;
                }
            }
        }
        n
    });

    let mut seen = st.folders_seen.clone();
    for (k, v) in folders_sent.iter().chain(folders_in.iter()) {
        match v {
            Some(v) => {
                seen.insert(k.clone(), v.clone());
            }
            None => {
                seen.remove(k);
            }
        }
    }
    let folders_got = folders_in.len();
    if !folders_in.is_empty() {
        let mut s = Settings::load();
        let mut folders = folder_docs(&s);
        for (k, v) in folders_in {
            match v {
                Some(v) => {
                    folders.insert(k, v);
                }
                None => {
                    folders.remove(&k);
                }
            }
        }
        set_folders(&mut s, &folders);
        s.save();
    }
    let received = received + folders_got;
    let sent = changes.len();
    modify(|s| {
        // signed out (or in again) meanwhile: leave it be
        if s.token != st.token {
            return;
        }
        s.seq = seq;
        s.folders_seen = seen;
        s.state = "ok".into();
        s.first_done = true;
        s.detail = match (sent, received) {
            (0, 0) => "Up to date".into(),
            (a, 0) => format!("Sent {a} change{}", if a == 1 { "" } else { "s" }),
            (0, b) => format!("Got {b} change{}", if b == 1 { "" } else { "s" }),
            (a, b) => format!("Sent {a}, got {b}"),
        };
        s.at = Some(Local::now());
    });
    if sent > 0 || received > 0 {
        store::log("synced", 0, &format!("{sent} sent, {received} received"));
    }
    pictures(&url, &token, &st);
    Ok((sent, received))
}

/// Pictures in notes travel on their own: each goes up once from the device it was added on,
/// and comes down to any device whose notes use it but doesn't have it yet. A picture the
/// server hasn't got (its device hasn't synced yet) is asked for again after a while.
fn pictures(url: &Url, token: &str, st: &State) {
    use std::sync::Mutex;
    static TRIED: Mutex<Vec<(String, Instant)>> = Mutex::new(Vec::new());
    let data = store::load();
    let mut names: Vec<String> = vec![];
    for i in data.items.iter().filter(|i| i.syncs()) {
        for n in crate::md::pictures(&i.notes) {
            if !names.contains(&n) {
                names.push(n);
            }
        }
    }
    let mut have = st.pictures.clone();
    let before = have.clone();
    for n in &names {
        let path = crate::picture::note_path(n);
        if path.exists() {
            if have.contains(n) {
                continue;
            }
            let Ok(bytes) = std::fs::read(&path) else { continue };
            match net::request(url, "PUT", &format!("/api/files/{n}"), Some(token), "application/octet-stream", &bytes) {
                Ok((200, _)) => {
                    have.insert(n.clone());
                }
                Ok((code, body)) => store::log("picture not sent", 0, &format!("{n}: {}", error_text(code, &body))),
                Err(_) => return, // offline: next time
            }
            continue;
        }
        let recent = TRIED.lock().map(|t| t.iter().any(|(x, at)| x == n && at.elapsed() < Duration::from_secs(120))).unwrap_or(false);
        if recent {
            continue;
        }
        match net::request(url, "GET", &format!("/api/files/{n}"), Some(token), "", &[]) {
            Ok((200, bytes)) if !bytes.is_empty() => {
                let tmp = path.with_extension("part");
                if std::fs::write(&tmp, &bytes).is_ok() && std::fs::rename(&tmp, &path).is_ok() {
                    have.insert(n.clone());
                }
            }
            Ok(_) => {
                if let Ok(mut t) = TRIED.lock() {
                    t.retain(|(x, at)| x != n && at.elapsed() < Duration::from_secs(600));
                    t.push((n.clone(), Instant::now()));
                }
            }
            Err(_) => return,
        }
    }
    if have != before {
        modify(|s| {
            if s.token == st.token {
                s.pictures = have;
            }
        });
    }
}

fn fail<T>(msg: String) -> Result<T, String> {
    modify(|s| {
        s.state = "error".into();
        s.detail = msg.clone();
        s.at = Some(Local::now());
    });
    Err(msg)
}

/// The helper's sync loop: soon after a change here, and every 30 seconds for changes elsewhere.
pub fn start() {
    std::thread::spawn(|| {
        let mut last_pull: Option<Instant> = None;
        let mut seen_mtime = None;
        let mut changed_at: Option<Instant> = None;
        let mut backoff = PULL_EVERY;
        loop {
            std::thread::sleep(Duration::from_secs(2));
            if !signed_in() {
                last_pull = None;
                continue;
            }
            let mtime = std::fs::metadata(store::items_path()).and_then(|m| m.modified()).ok();
            if mtime != seen_mtime {
                seen_mtime = mtime;
                changed_at = Some(Instant::now());
            }
            // a change here: wait a moment for more, then send if anything's waiting
            let local = changed_at.is_some_and(|t| t.elapsed() >= Duration::from_millis(1500)) && {
                let d = store::load();
                d.items.iter().any(|i| i.dirty) || !d.gone.is_empty()
            };
            if changed_at.is_some_and(|t| t.elapsed() >= Duration::from_millis(1500)) {
                changed_at = None;
            }
            let due = last_pull.is_none_or(|t| t.elapsed() >= backoff);
            if !local && !due {
                continue;
            }
            match sync_once() {
                Ok(_) => backoff = PULL_EVERY,
                // the server or network is down: try less often, up to every 5 minutes
                Err(_) => backoff = (backoff * 2).min(Duration::from_secs(300)),
            }
            last_pull = Some(Instant::now());
            seen_mtime = std::fs::metadata(store::items_path()).and_then(|m| m.modified()).ok();
        }
    });
}
