#![cfg_attr(not(test), windows_subsystem = "windows")]
//! Sticky: post-it notes, to-dos and reminders.
//!
//!   sticky                       quick add (starts the helper if needed)
//!   sticky add <text>            add straight away ("remind me to … at 4pm"); empty text opens quick add
//!   sticky open|settings|log     the main window on that page
//!   sticky daemon                the background helper: tray, hotkey, reminder clock
//!   sticky note                  the sticky note window
//!   sticky popup <id> <slot> <t> a reminder pop-up (started by the helper)
//!   sticky done|undo <id>        tick or untick an item (the desk dashboard uses this)
//!   sticky kite [keyword]        add the Kite runner command
//!   sticky alert <text> [--detail <text>] [--picture <file>] [--error|--stay]   pop up an alert now (for scripts)
//!   sticky export                print all items as JSON (for scripts)
//!   sticky update [--auto]       install the latest GitHub release if it's newer
//!   sticky setup                 the installer window (also what sticky-setup.exe shows)
//!   sticky install [--no-autostart] [--no-kite]   install without the window
//!   sticky uninstall [--quiet]   remove it (Settings > Apps runs this)

mod beeper;
mod sync;
mod titles;
mod daemon;
mod ha;
mod icon;
mod kite;
mod md;
mod net;
mod parse;
mod picture;
mod repeat;
mod secret;
mod settings;
mod setup;
mod sound;
mod store;
mod ui;
mod update;
mod win;

use settings::Settings;

fn main() {
    // Per-monitor DPI so placement maths is in real pixels.
    unsafe {
        windows_sys::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows_sys::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(|s| s.to_lowercase()).unwrap_or_default();
    let rest = args.iter().skip(1).cloned().collect::<Vec<_>>().join(" ");
    if cmd.is_empty() && setup::is_setup_exe() {
        ui::setup::run();
        return;
    }
    match cmd.as_str() {
        "setup" => ui::setup::run(),
        "install" => {
            let s = Settings::load();
            let o = setup::Options {
                autostart: !args.iter().any(|a| a == "--no-autostart"),
                kite: (!args.iter().any(|a| a == "--no-kite")).then(|| kite::existing_keyword().unwrap_or(s.kite_keyword)),
            };
            match setup::install(&o) {
                Ok((exe, notes)) => println!("Installed {}\n{}", exe.display(), notes.join("\n")),
                Err(e) => {
                    eprintln!("Install failed: {e}");
                    std::process::exit(1);
                }
            }
        }
        "uninstall" => setup::uninstall(args.iter().any(|a| a == "--quiet")),
        "" | "capture" | "new" => {
            daemon::ensure_running();
            daemon::open_ui("capture");
        }
        "ui" => ui::main_window::run(args.get(1).map(String::as_str).unwrap_or("full")),
        "open" | "full" => daemon::open_ui("full"),
        "settings" => daemon::open_ui("settings"),
        "log" => daemon::open_ui("log"),
        "daemon" => daemon::run(),
        "alert" => alert(&args[1..]),
        // sync with the server now (the helper also does it by itself)
        "sync" => match sync::sync_once() {
            Ok((a, b)) => println!("synced: {a} sent, {b} received"),
            Err(e) => eprintln!("sync failed: {e}"),
        },
        // for testing against a server started with STICKY_DEV_LOGIN=1
        "sync-dev-login" if std::env::var_os("STICKY_SYNC_DEV").is_some() => {
            match sync::dev_sign_in(args.get(1).map(String::as_str).unwrap_or(""), args.get(2).map(String::as_str).unwrap_or("")) {
                Ok(e) => println!("signed in as {e}"),
                Err(e) => eprintln!("sign-in failed: {e}"),
            }
        }
        // for trying things out: run only the chat alerts, in the foreground
        "beeper-watch" => {
            beeper::start();
            loop {
                std::thread::sleep(std::time::Duration::from_secs(3600));
            }
        }
        // for trying things out: run only the Home Assistant connection, in the foreground
        "ha-watch" => {
            ha::start();
            loop {
                std::thread::sleep(std::time::Duration::from_secs(3600));
            }
        }
        // same as Settings > "Use the desk dashboard's sign-in"
        "ha-import" => {
            if let Some((url, token)) = secret::desk_dashboard_credential().and_then(|p| secret::read_clixml(&p)) {
                let mut s = Settings::load();
                s.ha_url = url.trim_end_matches('/').to_string();
                s.ha_token = secret::seal(&token);
                s.save();
            }
        }
        "ring" => sound::run(args.get(1).map(String::as_str).unwrap_or("alarm")),
        "note" => ui::note::run(),
        "popup" => {
            let id = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(0);
            let slot = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(0);
            let was = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(0);
            ui::popup::run(id, slot, was);
        }
        "add" => add(rest.trim().trim_matches('"').trim()),
        // used by the desk dashboard tile
        "delete" => {
            if let Some(id) = args.get(1).and_then(|s| s.parse().ok()) {
                store::delete(id);
            }
        }
        "done" | "undo" => {
            if let Some(id) = args.get(1).and_then(|s| s.parse().ok()) {
                store::set_done(id, cmd == "done");
            }
        }
        "kite" => {
            let kw = if rest.trim().is_empty() { Settings::load().kite_keyword } else { rest.trim().to_string() };
            let msg = kite::install(&kw).unwrap_or_else(|e| format!("Kite not updated: {e}"));
            store::log("kite", 0, &msg);
            println!("{msg}");
        }
        "update" => update::run(args.iter().any(|a| a == "--auto")),
        "version" | "--version" => println!("sticky {}", update::VERSION),
        "export" => {
            println!("{}", serde_json::to_string_pretty(&store::load()).unwrap_or_default());
        }
        // anything else is text to add: `sticky buy milk tomorrow`
        _ => add(&args.join(" ")),
    }
}

fn add(text: &str) {
    daemon::ensure_running();
    if text.is_empty() {
        daemon::open_ui("capture");
        return;
    }
    let s = Settings::load();
    let p = ui::parse_with(text, &s);
    if p.text.is_empty() {
        daemon::open_ui("capture");
        return;
    }
    let item = ui::item_from(&p, &s, None);
    let title = item.text.clone();
    let mut detail = vec![];
    if let Some(d) = item.due {
        detail.push(format!("{} {}", if item.remind { "Reminder" } else { "Due" }, store::describe_due(d, item.all_day, s.use_24h)));
    }
    if let Some(r) = item.repeat {
        detail.push(r.label().to_string());
    }
    detail.push(item.category.clone());
    if item.priority != store::Priority::None {
        detail.push(format!("{} priority", item.priority.label()));
    }
    let id = store::update(|d| d.add(item));
    store::log("added", id, &title);
    ui::toast::run(title, detail.join(" · "));
}

/// `sticky alert Print done --detail "Took 2h" --picture C:\shot.jpg`
fn alert(args: &[String]) {
    let (mut text, mut detail, mut pic, mut error, mut stay) = (vec![], String::new(), None, false, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--detail" => detail = it.next().cloned().unwrap_or_default(),
            "--picture" => pic = it.next().cloned(),
            // an error: a red glowing pop-up, bigger detail text, stays until closed
            "--error" => error = true,
            // a normal alert that stays until closed instead of closing itself after a while
            "--stay" => stay = true,
            _ => text.push(a.clone()),
        }
    }
    let text = text.join(" ");
    if text.trim().is_empty() {
        eprintln!("usage: sticky alert <text> [--detail <text>] [--picture <file>] [--error|--stay]");
        return;
    }
    daemon::ensure_running();
    let picture = pic.and_then(|p| std::fs::read(p).ok()).and_then(|b| picture::save(&b));
    if error {
        // built whole before it's added, so it pops up red from the start
        let mut item = ha::new_alert(&text, &detail, "Alert");
        item.picture = picture;
        item.priority = store::Priority::High;
        let id = store::update(|d| d.add(item));
        store::log("alert from alert (error)", id, &text);
    } else if stay {
        // built whole before it's added, so the pop-up never starts its close timer
        let mut item = ha::new_alert(&text, &detail, "Alert");
        item.picture = picture;
        item.stay = true;
        let id = store::update(|d| d.add(item));
        store::log("alert from alert (stays)", id, &text);
    } else {
        ha::add_alert(&text, &detail, "Alert", picture);
    }
}
