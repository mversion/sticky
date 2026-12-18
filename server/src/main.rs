//! Sticky's sync server. Sign in with Google, then each account's items and folders sync
//! between its devices (Windows Sticky, the Android app).
//!
//! Sync is record based: every item (and the folder list) is a record with a unique id, the
//! time it last changed on a device and its JSON. The newest change wins. Each accepted change
//! gets the account's next sequence number, and a device asks for everything after the last
//! number it saw.
//!
//! Settings come from the environment:
//! - STICKY_DATA (/data): where sticky.db lives
//! - STICKY_PORT (8096)
//! - STICKY_ALLOWED_EMAILS: comma separated Google accounts that may sign in
//! - STICKY_GOOGLE_WEB_CLIENT_ID: the audience of Android sign-in ID tokens
//! - STICKY_GOOGLE_DESKTOP_CLIENT_ID, STICKY_GOOGLE_DESKTOP_CLIENT_SECRET: the Windows app's
//!   sign-in. The secret stays here; the app sends the one-time code and the server swaps it.

// the Windows app's parser, shared as is
#[allow(dead_code)]
#[path = "../../src/parse.rs"]
mod parse;
#[allow(dead_code)]
#[path = "../../src/repeat.rs"]
mod repeat;
mod words;
/// What parse.rs needs from the Windows app's store
mod store {
    use serde::{Deserialize, Serialize};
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
}

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use axum::body::Bytes;
use base64::Engine;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tracing::{info, warn};

struct Config {
    allowed: Vec<String>,
    web_client: String,
    desktop_client: String,
    desktop_secret: String,
    /// STICKY_DEV_LOGIN=1: sign in with just an allowed email (testing only, never in production)
    dev_login: bool,
}

struct App {
    data: String,
    db: Mutex<Connection>,
    cfg: Config,
    http: reqwest::Client,
}

type Shared = Arc<App>;

fn env(name: &str, default: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| default.to_string())
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into())).init();
    let data = env("STICKY_DATA", "/data");
    let _ = std::fs::create_dir_all(&data);
    let db = Connection::open(format!("{data}/sticky.db")).expect("open sticky.db");
    db.execute_batch(
        "PRAGMA journal_mode=WAL;
         PRAGMA synchronous=NORMAL;
         CREATE TABLE IF NOT EXISTS sessions (
            token_hash TEXT PRIMARY KEY, email TEXT NOT NULL, device TEXT NOT NULL DEFAULT '',
            created INTEGER NOT NULL, last_used INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS records (
            email TEXT NOT NULL, uid TEXT NOT NULL, kind TEXT NOT NULL,
            updated INTEGER NOT NULL, deleted INTEGER NOT NULL DEFAULT 0,
            data TEXT NOT NULL, seq INTEGER NOT NULL, device TEXT NOT NULL DEFAULT '',
            PRIMARY KEY (email, uid));
         CREATE INDEX IF NOT EXISTS records_seq ON records (email, seq);
         CREATE TABLE IF NOT EXISTS accounts (email TEXT PRIMARY KEY, seq INTEGER NOT NULL DEFAULT 0);",
    )
    .expect("create tables");
    let cfg = Config {
        allowed: env("STICKY_ALLOWED_EMAILS", "").split(',').map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()).collect(),
        web_client: env("STICKY_GOOGLE_WEB_CLIENT_ID", ""),
        desktop_client: env("STICKY_GOOGLE_DESKTOP_CLIENT_ID", ""),
        desktop_secret: env("STICKY_GOOGLE_DESKTOP_CLIENT_SECRET", ""),
        dev_login: env("STICKY_DEV_LOGIN", "0") == "1",
    };
    if cfg.dev_login {
        warn!("STICKY_DEV_LOGIN is on: anyone can sign in as an allowed email. Testing only.");
    }
    info!("{} account(s) allowed", cfg.allowed.len());
    let app = Arc::new(App { data: data.clone(), db: Mutex::new(db), cfg, http: reqwest::Client::builder().timeout(std::time::Duration::from_secs(20)).build().unwrap() });
    let router = Router::new()
        .route("/", get(|| async { "Sticky sync server" }))
        .route("/health", get(|| async { "ok" }))
        .route("/app/android/{file}", get(android_file))
        .route("/api/auth/config", get(auth_config))
        .route("/api/auth/desktop", post(auth_desktop))
        .route("/api/auth/idtoken", post(auth_idtoken))
        .route("/api/auth/signout", post(signout))
        .route("/api/auth/dev", post(auth_dev))
        .route("/api/me", get(me))
        .route("/api/sync", post(sync))
        .route("/api/parse", post(parse_route))
        .route("/api/next", post(next_route))
        .route("/api/labels", post(labels_route))
        .route("/api/files/{name}", get(file_get).put(file_put))
        .layer(DefaultBodyLimit::max(20 * 1024 * 1024))
        .with_state(app);
    let port = env("STICKY_PORT", "8096");
    let listener = tokio::net::TcpListener::bind(format!("0.0.0.0:{port}")).await.expect("bind");
    info!("listening on :{port}");
    axum::serve(listener, router)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
        .unwrap();
}

/// The Android app for download: `<data>/app/android/latest.json` and the APKs beside it.
async fn android_file(State(app): State<Shared>, axum::extract::Path(file): axum::extract::Path<String>) -> Response {
    let ok = !file.is_empty() && file.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) && !file.starts_with('.');
    let kind = if file.ends_with(".apk") {
        "application/vnd.android.package-archive"
    } else if file.ends_with(".json") {
        "application/json"
    } else {
        ""
    };
    if !ok || kind.is_empty() {
        return StatusCode::NOT_FOUND.into_response();
    }
    match tokio::fs::read(format!("{}/app/android/{file}", app.data)).await {
        Ok(bytes) => {
            let cache = if kind == "application/json" { "no-cache" } else { "public, max-age=86400" };
            ([("content-type", kind), ("cache-control", cache)], bytes).into_response()
        }
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

// ---------------------------------------------------------------- pictures in notes

/// A picture's name: the start of its SHA-256 (hex) and its type, so the same picture is the
/// same file everywhere and an upload can't overwrite a different one.
fn file_name_ok(name: &str) -> bool {
    let Some((stem, ext)) = name.split_once('.') else { return false };
    (16..=64).contains(&stem.len()) && stem.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()) && ["png", "jpg", "gif", "webp"].contains(&ext)
}

fn file_path(app: &App, email: &str, name: &str) -> String {
    format!("{}/files/{}/{name}", app.data, &hash(email)[..16])
}

/// A picture from a note, for this account only.
async fn file_get(State(app): State<Shared>, headers: HeaderMap, axum::extract::Path(name): axum::extract::Path<String>) -> Result<Response, Fail> {
    let (email, _) = who(&app, &headers)?;
    if !file_name_ok(&name) {
        return Err(bad("bad file name"));
    }
    let kind = match name.rsplit('.').next() {
        Some("png") => "image/png",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        _ => "image/jpeg",
    };
    match tokio::fs::read(file_path(&app, &email, &name)).await {
        Ok(bytes) => Ok(([("content-type", kind), ("cache-control", "private, max-age=31536000, immutable")], bytes).into_response()),
        Err(_) => Err(Fail(StatusCode::NOT_FOUND, "no such picture".into())),
    }
}

/// Store a picture from a note. Its name has to match its contents.
async fn file_put(State(app): State<Shared>, headers: HeaderMap, axum::extract::Path(name): axum::extract::Path<String>, body: Bytes) -> Result<Json<Value>, Fail> {
    let (email, device) = who(&app, &headers)?;
    if !file_name_ok(&name) {
        return Err(bad("bad file name"));
    }
    if body.is_empty() {
        return Err(bad("empty picture"));
    }
    let stem = name.split('.').next().unwrap_or("");
    if !hex::encode(Sha256::digest(&body)).starts_with(stem) {
        return Err(bad("the name doesn't match the picture"));
    }
    let path = file_path(&app, &email, &name);
    if tokio::fs::metadata(&path).await.is_err() {
        let dir = path.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default();
        tokio::fs::create_dir_all(&dir).await.map_err(oops)?;
        let tmp = format!("{path}.tmp");
        tokio::fs::write(&tmp, &body).await.map_err(oops)?;
        tokio::fs::rename(&tmp, &path).await.map_err(oops)?;
        info!("picture {name} ({} KB) from {email} ({device})", body.len() / 1024);
    }
    Ok(Json(json!({ "ok": true })))
}

// ---------------------------------------------------------------- errors

struct Fail(StatusCode, String);

impl IntoResponse for Fail {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

fn bad(msg: &str) -> Fail {
    Fail(StatusCode::BAD_REQUEST, msg.to_string())
}
fn denied(msg: &str) -> Fail {
    Fail(StatusCode::UNAUTHORIZED, msg.to_string())
}
fn oops(e: impl std::fmt::Display) -> Fail {
    warn!("{e}");
    Fail(StatusCode::INTERNAL_SERVER_ERROR, "server error".into())
}

// ---------------------------------------------------------------- sign-in

async fn auth_config(State(app): State<Shared>) -> Json<Value> {
    Json(json!({ "desktop_client_id": app.cfg.desktop_client, "web_client_id": app.cfg.web_client }))
}

#[derive(Deserialize)]
struct DesktopSignIn {
    code: String,
    code_verifier: String,
    redirect_uri: String,
    #[serde(default)]
    device: String,
}

/// The Windows app did the browser part (PKCE, loopback redirect); swap its code for tokens.
async fn auth_desktop(State(app): State<Shared>, Json(req): Json<DesktopSignIn>) -> Result<Json<Value>, Fail> {
    if app.cfg.desktop_client.is_empty() {
        return Err(bad("desktop sign-in isn't set up on the server"));
    }
    if !req.redirect_uri.starts_with("http://127.0.0.1:") && !req.redirect_uri.starts_with("http://localhost:") {
        return Err(bad("redirect must be a loopback address"));
    }
    let r = app
        .http
        .post("https://oauth2.googleapis.com/token")
        .form(&[
            ("code", req.code.as_str()),
            ("code_verifier", req.code_verifier.as_str()),
            ("redirect_uri", req.redirect_uri.as_str()),
            ("client_id", app.cfg.desktop_client.as_str()),
            ("client_secret", app.cfg.desktop_secret.as_str()),
            ("grant_type", "authorization_code"),
        ])
        .send()
        .await
        .map_err(oops)?;
    let status = r.status();
    let body: Value = r.json().await.map_err(oops)?;
    if !status.is_success() {
        warn!("google token exchange failed: {}", body["error"]);
        return Err(denied("Google didn't accept the sign-in. Try again."));
    }
    // Straight from Google over TLS, so its claims can be read without checking the signature.
    let claims = jwt_claims(body["id_token"].as_str().unwrap_or("")).ok_or_else(|| denied("no ID token from Google"))?;
    if claims["aud"].as_str() != Some(app.cfg.desktop_client.as_str()) {
        return Err(denied("ID token is for another app"));
    }
    start_session(&app, &claims, &req.device)
}

#[derive(Deserialize)]
struct IdTokenSignIn {
    id_token: String,
    #[serde(default)]
    device: String,
}

/// Android: Credential Manager hands the app an ID token for the web client; Google checks it.
async fn auth_idtoken(State(app): State<Shared>, Json(req): Json<IdTokenSignIn>) -> Result<Json<Value>, Fail> {
    let r = app.http.get("https://oauth2.googleapis.com/tokeninfo").query(&[("id_token", req.id_token.as_str())]).send().await.map_err(oops)?;
    if !r.status().is_success() {
        return Err(denied("Google didn't accept the ID token"));
    }
    let claims: Value = r.json().await.map_err(oops)?;
    let aud = claims["aud"].as_str().unwrap_or("");
    if aud.is_empty() || (aud != app.cfg.web_client && aud != app.cfg.desktop_client) {
        return Err(denied("ID token is for another app"));
    }
    start_session(&app, &claims, &req.device)
}

async fn auth_dev(State(app): State<Shared>, Json(req): Json<Value>) -> Result<Json<Value>, Fail> {
    if !app.cfg.dev_login {
        return Err(Fail(StatusCode::NOT_FOUND, "not found".into()));
    }
    let claims = json!({ "email": req["email"], "email_verified": true });
    start_session(&app, &claims, req["device"].as_str().unwrap_or("dev"))
}

fn start_session(app: &App, claims: &Value, device: &str) -> Result<Json<Value>, Fail> {
    let email = claims["email"].as_str().unwrap_or("").to_lowercase();
    let verified = claims["email_verified"].as_bool().unwrap_or(false) || claims["email_verified"].as_str() == Some("true");
    if email.is_empty() || !verified {
        return Err(denied("that Google account has no verified email"));
    }
    if !app.cfg.allowed.contains(&email) {
        warn!("sign-in refused for {email}");
        return Err(Fail(StatusCode::FORBIDDEN, format!("{email} isn't allowed on this Sticky server")));
    }
    let token = {
        let mut b = [0u8; 32];
        rand::fill(&mut b);
        hex::encode(b)
    };
    let device: String = device.chars().take(80).collect();
    let db = app.db.lock().unwrap();
    db.execute(
        "INSERT INTO sessions (token_hash, email, device, created, last_used) VALUES (?1, ?2, ?3, ?4, ?4)",
        params![hash(&token), email, device, now_ms()],
    )
    .map_err(oops)?;
    db.execute("INSERT OR IGNORE INTO accounts (email, seq) VALUES (?1, 0)", params![email]).map_err(oops)?;
    info!("signed in {email} on {device}");
    Ok(Json(json!({ "token": token, "email": email, "name": claims["name"], "picture": claims["picture"] })))
}

fn jwt_claims(jwt: &str) -> Option<Value> {
    let part = jwt.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(part.trim_end_matches('=')).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn hash(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

/// The account behind the request's bearer token, and the device it signed in from.
fn who(app: &App, headers: &HeaderMap) -> Result<(String, String), Fail> {
    let token = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or_else(|| denied("sign in first"))?;
    let db = app.db.lock().unwrap();
    let h = hash(token.trim());
    let row: Option<(String, String)> = db
        .query_row("SELECT email, device FROM sessions WHERE token_hash = ?1", params![h], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()
        .map_err(oops)?;
    let (email, device) = row.ok_or_else(|| denied("signed out: sign in again"))?;
    if !app.cfg.allowed.contains(&email) {
        return Err(Fail(StatusCode::FORBIDDEN, "account no longer allowed".into()));
    }
    let _ = db.execute("UPDATE sessions SET last_used = ?1 WHERE token_hash = ?2", params![now_ms(), h]);
    Ok((email, device))
}

async fn signout(State(app): State<Shared>, headers: HeaderMap) -> Result<Json<Value>, Fail> {
    who(&app, &headers)?;
    let token = headers.get("authorization").and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")).unwrap_or("");
    app.db.lock().unwrap().execute("DELETE FROM sessions WHERE token_hash = ?1", params![hash(token.trim())]).map_err(oops)?;
    Ok(Json(json!({ "ok": true })))
}

async fn me(State(app): State<Shared>, headers: HeaderMap) -> Result<Json<Value>, Fail> {
    let (email, device) = who(&app, &headers)?;
    Ok(Json(json!({ "email": email, "device": device })))
}

// ---------------------------------------------------------------- plain English

async fn parse_route(State(app): State<Shared>, headers: HeaderMap, Json(req): Json<words::ParseReq>) -> Result<Json<Value>, Fail> {
    who(&app, &headers)?;
    words::parse_text(&req).map(Json).map_err(|e| bad(&e))
}

async fn next_route(State(app): State<Shared>, headers: HeaderMap, Json(req): Json<words::NextReq>) -> Result<Json<Value>, Fail> {
    who(&app, &headers)?;
    words::next_due(&req).map(Json).map_err(|e| bad(&e))
}

async fn labels_route(State(app): State<Shared>, headers: HeaderMap, Json(req): Json<Value>) -> Result<Json<Value>, Fail> {
    who(&app, &headers)?;
    Ok(Json(json!({ "labels": words::labels(req["codes"].as_array().map(Vec::as_slice).unwrap_or(&[])) })))
}

// ---------------------------------------------------------------- sync

#[derive(Deserialize, Serialize, Clone)]
struct Record {
    uid: String,
    /// "item" or "folders"
    #[serde(default = "item_kind")]
    kind: String,
    /// Milliseconds since 1970 when it last changed on a device
    updated: i64,
    #[serde(default)]
    deleted: bool,
    /// The item's JSON (null once deleted)
    #[serde(default)]
    data: Value,
    #[serde(default, skip_deserializing)]
    seq: i64,
}
fn item_kind() -> String {
    "item".into()
}

#[derive(Deserialize)]
struct SyncReq {
    /// The last sequence number this device has seen (0 = everything)
    #[serde(default)]
    since: i64,
    #[serde(default)]
    changes: Vec<Record>,
}

async fn sync(State(app): State<Shared>, headers: HeaderMap, Json(req): Json<SyncReq>) -> Result<Json<Value>, Fail> {
    let (email, device) = who(&app, &headers)?;
    let mut db = app.db.lock().unwrap();
    let tx = db.transaction().map_err(oops)?;
    let mut accepted = 0;
    let mut kept: Vec<String> = vec![];
    for c in &req.changes {
        if c.uid.is_empty() || c.uid.len() > 100 {
            continue;
        }
        let have: Option<i64> =
            tx.query_row("SELECT updated FROM records WHERE email = ?1 AND uid = ?2", params![email, c.uid], |r| r.get(0)).optional().map_err(oops)?;
        // the newest change wins; a tie goes to the one already here
        if have.is_some_and(|h| h >= c.updated) {
            kept.push(c.uid.clone());
            continue;
        }
        tx.execute("UPDATE accounts SET seq = seq + 1 WHERE email = ?1", params![email]).map_err(oops)?;
        let seq: i64 = tx.query_row("SELECT seq FROM accounts WHERE email = ?1", params![email], |r| r.get(0)).map_err(oops)?;
        let data = if c.deleted { "null".to_string() } else { c.data.to_string() };
        tx.execute(
            "INSERT INTO records (email, uid, kind, updated, deleted, data, seq, device) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT (email, uid) DO UPDATE SET kind = ?3, updated = ?4, deleted = ?5, data = ?6, seq = ?7, device = ?8",
            params![email, c.uid, c.kind, c.updated, c.deleted, data, seq, device],
        )
        .map_err(oops)?;
        accepted += 1;
    }
    let seq: i64 = tx.query_row("SELECT seq FROM accounts WHERE email = ?1", params![email], |r| r.get(0)).optional().map_err(oops)?.unwrap_or(0);
    let mut out: Vec<Record> = vec![];
    {
        let mut q = tx.prepare("SELECT uid, kind, updated, deleted, data, seq FROM records WHERE email = ?1 AND seq > ?2 ORDER BY seq").map_err(oops)?;
        let rows = q
            .query_map(params![email, req.since], |r| {
                let data: String = r.get(4)?;
                Ok(Record {
                    uid: r.get(0)?,
                    kind: r.get(1)?,
                    updated: r.get(2)?,
                    deleted: r.get(3)?,
                    data: serde_json::from_str(&data).unwrap_or(Value::Null),
                    seq: r.get(5)?,
                })
            })
            .map_err(oops)?;
        for r in rows {
            out.push(r.map_err(oops)?);
        }
    }
    // the server's newer copy of anything this device sent but lost, even if it saw it before
    for uid in &kept {
        if out.iter().any(|r| &r.uid == uid) {
            continue;
        }
        let r = tx
            .query_row("SELECT uid, kind, updated, deleted, data, seq FROM records WHERE email = ?1 AND uid = ?2", params![email, uid], |r| {
                let data: String = r.get(4)?;
                Ok(Record {
                    uid: r.get(0)?,
                    kind: r.get(1)?,
                    updated: r.get(2)?,
                    deleted: r.get(3)?,
                    data: serde_json::from_str(&data).unwrap_or(Value::Null),
                    seq: r.get(5)?,
                })
            })
            .map_err(oops)?;
        out.push(r);
    }
    tx.commit().map_err(oops)?;
    if accepted > 0 || !out.is_empty() {
        info!("sync {email} ({device}): {accepted} in, {} out, seq {seq}", out.len());
    }
    let out: Vec<Value> = out
        .into_iter()
        .map(|r| json!({ "uid": r.uid, "kind": r.kind, "updated": r.updated, "deleted": r.deleted, "data": r.data, "seq": r.seq }))
        .collect();
    Ok(Json(json!({ "seq": seq, "changes": out })))
}
