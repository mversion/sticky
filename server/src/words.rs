//! The phone's plain-English input, using the Windows app's own parser (`src/parse.rs` and
//! `src/repeat.rs` are compiled into the server), so "remind me at 4pm #later" means the same
//! everywhere.

use crate::parse::{Opts, parse};
use crate::repeat::Repeat;
use chrono::{NaiveDateTime, NaiveTime};
use serde::Deserialize;
use serde_json::{Value, json};

const FMT: &str = "%Y-%m-%dT%H:%M:%S";

#[derive(Deserialize)]
pub struct ParseReq {
    pub text: String,
    /// The phone's local time, "2026-12-01T09:30:00"
    pub now: String,
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default = "yes")]
    pub remind_when_timed: bool,
    /// "09:00": the time for a reminder given only a day
    #[serde(default)]
    pub default_time: String,
}
fn yes() -> bool {
    true
}

pub fn parse_text(r: &ParseReq) -> Result<Value, String> {
    let now = NaiveDateTime::parse_from_str(&r.now, FMT).map_err(|_| "now must look like 2026-12-01T09:30:00".to_string())?;
    let default_time = NaiveTime::parse_from_str(&r.default_time, "%H:%M").unwrap_or_else(|_| NaiveTime::from_hms_opt(9, 0, 0).unwrap());
    let p = parse(&r.text, now, &Opts { categories: &r.categories, remind_when_timed: r.remind_when_timed, default_time });
    Ok(json!({
        "text": p.text,
        "kind": p.kind,
        "due": p.due.map(|d| d.format(FMT).to_string()),
        "all_day": p.all_day,
        "remind": p.remind,
        "priority": p.priority,
        "category": p.category,
        "tags": p.tags,
        "repeat": p.repeat,
        "repeat_label": p.repeat.map(|r| r.label()),
    }))
}

#[derive(Deserialize)]
pub struct NextReq {
    /// The item's repeat code, as stored ("daily", "every 2 weeks …")
    pub repeat: Value,
    /// Its current due time (local), and the phone's local time now
    pub due: String,
    pub now: String,
}

/// A repeating item ticked off: its next due time after now.
pub fn next_due(r: &NextReq) -> Result<Value, String> {
    let rep: Repeat = serde_json::from_value(r.repeat.clone()).map_err(|e| e.to_string())?;
    let due = NaiveDateTime::parse_from_str(&r.due, FMT).map_err(|_| "bad due".to_string())?;
    let now = NaiveDateTime::parse_from_str(&r.now, FMT).map_err(|_| "bad now".to_string())?;
    let mut next = rep.next_naive(due);
    let mut guard = 0;
    while next <= now && guard < 100_000 {
        next = rep.next_naive(next);
        guard += 1;
    }
    Ok(json!({ "due": next.format(FMT).to_string(), "label": rep.label() }))
}

/// Labels for repeat codes ("every weekday at …"), for showing on the phone.
pub fn labels(codes: &[Value]) -> Value {
    Value::Array(codes.iter().map(|c| serde_json::from_value::<Repeat>(c.clone()).map(|r| json!(r.label())).unwrap_or(Value::Null)).collect())
}
