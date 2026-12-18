//! The reminder pop-up: stays on top until you tick it off, snooze it or dismiss it.

use super::*;
use crate::settings::Settings;
use crate::store;
use crate::win;
use chrono::{Local, TimeZone};
use eframe::egui::{self, Align, CornerRadius, Layout, Margin, RichText, Vec2, ViewportCommand};

struct Popup {
    id: u64,
    text: String,
    was: chrono::DateTime<Local>,
    settings: Settings,
    pal: Pal,
    hwnd: Option<windows_sys::Win32::Foundation::HWND>,
    frames: u32,
    snooze_open: bool,
    last_h: f32,
    repeats: bool,
    rang: u32,
    last_ring: std::time::Instant,
    detail: String,
    notes: String,
    steps: Vec<crate::store::Step>,
    source: String,
    picture: Option<(egui::TextureHandle, std::path::PathBuf)>,
    /// The item's own sound (doorbell), else the settings' one
    sound: String,
    /// A camera shown live (doorbell): frames arrive on `live_rx` until `live_until`
    live: String,
    live_rx: Option<std::sync::mpsc::Receiver<(u32, u32, Vec<u8>)>>,
    live_until: Option<std::time::Instant>,
    live_auto: bool,
    /// Where Open goes ("beeper:<chat id>"); empty hides it
    open: String,
    /// Set once you drag the pop-up: it leaves the stack and stays where you put it
    dragged: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// When it came on screen, or the mouse last left it (the home-alert close timer)
    shown: chrono::DateTime<Local>,
    /// An error alert (`sticky alert --error`, a high-priority alert): red glowing border,
    /// bigger detail text, and it stays until closed
    error: bool,
    /// `sticky alert --stay`: a normal-looking alert that waits until it's closed
    stay: bool,
    opened: std::time::Instant,
}

/// How long an error alert's glow pulses before it holds steady
const GLOW_PULSE: std::time::Duration = std::time::Duration::from_secs(60);

const W: f32 = 400.0;
/// How long the doorbell picture stays live after it pops up, or after a click
const LIVE_FOR: std::time::Duration = std::time::Duration::from_secs(180);

/// `_slot` is no longer used: the stack is worked out from the pop-ups on screen.
pub fn run(id: u64, _slot: i32, was: i64) {
    let data = store::load();
    let Some(item) = data.get(id).cloned() else { return };
    let settings = Settings::load();
    let was = (was > 0).then(|| Local.timestamp_opt(was, 0).single()).flatten().or(item.due).unwrap_or_else(Local::now);
    let error = !item.source.is_empty() && item.priority == crate::store::Priority::High;
    let vb = egui::ViewportBuilder::default()
        .with_title(format!("Sticky reminder {id}"))
        .with_inner_size(Vec2::new(W, if error { 200.0 } else { 150.0 }))
        .with_decorations(false)
        .with_resizable(false)
        .with_always_on_top()
        .with_taskbar(true)
        .with_active(std::env::var_os("STICKY_NO_FOCUS").is_none());
    let _ = eframe::run_native(
        "Sticky reminder",
        native_options(vb),
        Box::new(move |cc| {
            install_fonts(&cc.egui_ctx);
            let pal = palette(&settings);
            apply_style(&cc.egui_ctx, &pal, &settings);
            let hwnd = win::hwnd_from(cc);
            let dragged = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            if let Some(h) = hwnd {
                let edge = if error { pal.red } else { pal.accent };
                win::style_window(h, Some(u32::from_le_bytes([edge.r(), edge.g(), edge.b(), 0])));
                // newest on the outside: the order is when it popped up
                let order = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as isize).unwrap_or(1).max(1);
                win::mark_popup(h, order);
                keep_in_stack(h, &settings, cc.egui_ctx.clone(), dragged.clone());
            }
            // the photo on an alert, decoded at twice the pop-up width for sharp high-DPI screens
            let picture = item.picture.as_ref().and_then(|name| {
                let path = crate::picture::path(name);
                let bytes = std::fs::read(&path).ok()?;
                let (w, h, px) = crate::picture::decode(&bytes, (W * 2.0) as u32)?;
                let img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &px);
                Some((cc.egui_ctx.load_texture("picture", img, egui::TextureOptions::LINEAR), path))
            });
            Ok(Box::new(Popup {
                id,
                text: item.text.clone(),
                was,
                settings,
                pal,
                hwnd,
                frames: 0,
                snooze_open: false,
                last_h: 150.0,
                repeats: item.repeat.is_some(),
                rang: 0,
                last_ring: std::time::Instant::now(),
                detail: item.detail.clone(),
                notes: item.notes.clone(),
                steps: item.steps.clone(),
                source: item.source.clone(),
                picture,
                sound: item.sound.clone(),
                live: item.live.clone(),
                live_rx: None,
                live_until: None,
                // live straight away only for a fresh alert, not one snoozed or shown late
                live_auto: !item.live.is_empty() && (Local::now() - item.created).num_minutes() < 10,
                open: item.open.clone(),
                dragged,
                shown: Local::now(),
                error,
                stay: item.stay,
                opened: std::time::Instant::now(),
            }))
        }),
    );
}

/// Where this pop-up belongs: stacked after every older pop-up on screen, starting at the
/// corner from settings, and in a new column when one fills the screen.
fn stack_spot(me: windows_sys::Win32::Foundation::HWND, a: &win::Area, corner: &str) -> Option<(i32, i32)> {
    let stack = win::popup_stack();
    let w = (W * a.scale) as i32;
    let gap = (14.0 * a.scale) as i32;
    let room = a.bottom - a.top - 2 * gap;
    let (mut col, mut used) = (0, 0);
    for (_, h, height) in stack {
        if used > 0 && used + height > room {
            col += 1;
            used = 0;
        }
        if h == me {
            let x = match corner {
                "center" => a.left + (a.right - a.left - w) / 2 - col * (w + gap),
                _ => a.right - w - gap - col * (w + gap),
            };
            let y = match corner {
                "center" => a.top + (a.bottom - a.top) / 5 + used,
                "top-right" => a.top + gap + used,
                _ => a.bottom - gap - used - height,
            };
            return Some((x, y));
        }
        used += height + gap;
    }
    None
}

/// Keep the pop-up in its place in the stack: when one below it closes it slides down (or up,
/// for the top corner) into the gap. Runs until the pop-up closes or you drag it somewhere.
fn keep_in_stack(h: windows_sys::Win32::Foundation::HWND, s: &Settings, ctx: egui::Context, dragged: std::sync::Arc<std::sync::atomic::AtomicBool>) {
    use std::sync::atomic::Ordering;
    // the screen is picked once, so "where the mouse is" doesn't follow the mouse around
    let a = win::screen_area(&s.popup_monitor);
    let corner = s.popup_corner.clone();
    if let Some((x, y)) = stack_spot(h, &a, &corner) {
        win::move_window(h, x, y);
    }
    let hw = h as usize;
    std::thread::spawn(move || {
        let h = hw as windows_sys::Win32::Foundation::HWND;
        let mut last_height = win::window_height(h).unwrap_or(0);
        while win::is_window(h) && !dragged.load(Ordering::Relaxed) {
            let height = win::window_height(h).unwrap_or(0);
            let (Some(to), Some(at)) = (stack_spot(h, &a, &corner), win::window_pos(h)) else {
                std::thread::sleep(std::time::Duration::from_millis(100));
                continue;
            };
            if to == at {
                last_height = height;
                std::thread::sleep(std::time::Duration::from_millis(120));
                continue;
            }
            if height != last_height || (to.0 - at.0).abs() > 4 {
                // it changed size, or moved to another column: jump, don't slide
                last_height = height;
                win::move_window(h, to.0, to.1);
                continue;
            }
            // slide: a quarter of the way each frame, at least a pixel
            let dy = to.1 - at.1;
            let step = if dy.abs() <= 2 { dy } else { dy / 4 + dy.signum() };
            win::move_window(h, to.0, at.1 + step);
            std::thread::sleep(std::time::Duration::from_millis(12));
        }
        ctx.request_repaint();
    });
}

impl Popup {
    /// Fetch the camera's picture over and over (about three a second) for `LIVE_FOR`.
    fn start_live(&mut self, ctx: &egui::Context) {
        let Some(conn) = crate::ha::Conn::from_settings(&self.settings) else { return };
        let (tx, rx) = std::sync::mpsc::channel();
        let cam = self.live.clone();
        let ctx = ctx.clone();
        let until = std::time::Instant::now() + LIVE_FOR;
        std::thread::spawn(move || {
            while std::time::Instant::now() < until {
                let t0 = std::time::Instant::now();
                match crate::net::get(&conn.url, &format!("/api/camera_proxy/{cam}"), Some(&conn.token)) {
                    Ok(b) => {
                        if let Some(f) = crate::picture::decode(&b, (W * 2.0) as u32) {
                            if tx.send(f).is_err() {
                                break;
                            }
                            ctx.request_repaint();
                        }
                    }
                    Err(_) => std::thread::sleep(std::time::Duration::from_secs(1)),
                }
                let spent = t0.elapsed();
                let gap = std::time::Duration::from_millis(300);
                if spent < gap {
                    std::thread::sleep(gap - spent);
                }
            }
            ctx.request_repaint();
        });
        self.live_rx = Some(rx);
        self.live_until = Some(until);
    }

    fn is_live(&self) -> bool {
        self.live_until.is_some_and(|t| std::time::Instant::now() < t)
    }
}

impl eframe::App for Popup {
    fn clear_color(&self, _v: &egui::Visuals) -> [f32; 4] {
        self.pal.panel.to_normalized_gamma_f32()
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Drag to move. Added first so the buttons drawn later get the clicks.
        let bg = ui.interact(ctx.content_rect(), egui::Id::unique("drag"), egui::Sense::drag());
        if bg.drag_started() {
            // moved by hand: it leaves the stack and the others close up behind it
            self.dragged.store(true, std::sync::atomic::Ordering::Relaxed);
            if let Some(h) = self.hwnd {
                win::mark_popup(h, 0);
            }
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        self.frames += 1;
        if self.frames == 2
            && let Some(h) = self.hwnd
        {
            win::set_topmost(h, true);
        }
        // Sound once the pop-up is on screen, then every minute if asked (up to 10 times).
        if self.frames == 1 && self.live_auto {
            self.start_live(&ctx);
        }
        if let Some(rx) = &self.live_rx
            && let Some((w, h, px)) = rx.try_iter().last()
        {
            let img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &px);
            match &mut self.picture {
                Some((tex, _)) => tex.set(img, egui::TextureOptions::LINEAR),
                None => self.picture = Some((ctx.load_texture("picture", img, egui::TextureOptions::LINEAR), std::path::PathBuf::new())),
            }
        }
        if !self.sound.is_empty() {
            if self.rang == 0 && self.frames >= 2 {
                crate::sound::ring(&self.sound);
                self.rang = 1;
            } else if self.rang == 0 {
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
            }
        } else if self.settings.sound {
            let due = if self.rang == 0 { self.frames >= 2 } else { self.settings.sound_repeat && self.rang < 10 && self.last_ring.elapsed().as_secs() >= 60 };
            if due {
                crate::sound::ring(&self.settings.sound_name);
                self.rang += 1;
                self.last_ring = std::time::Instant::now();
            }
            if self.rang == 0 || (self.settings.sound_repeat && self.rang < 10) {
                ctx.request_repaint_after(std::time::Duration::from_millis(if self.rang == 0 { 50 } else { 1000 }));
            }
        }
        let pal = self.pal;
        let mut close = false;
        // an alert (printer, doorbell, Home Assistant) isn't a task: it closes, it isn't ticked off
        let alert = !self.source.is_empty();
        let r = egui::CentralPanel::default().frame(egui::Frame::new().fill(pal.panel).inner_margin(Margin { left: 18, right: 14, top: 14, bottom: 14 })).show(ui, |ui| {
            let top = ui.cursor().top();
            let accent = if self.error { pal.red } else { pal.accent };
            // accent bar
            let full = ui.ctx().content_rect();
            ui.painter().rect_filled(egui::Rect::from_min_size(full.left_top(), Vec2::new(4.0, full.height())), CornerRadius::ZERO, accent);
            if self.error {
                // a red glow around the edge: pulses for the first minute, then holds steady
                let t = self.opened.elapsed();
                let k = if t < GLOW_PULSE { 0.65 + 0.35 * (t.as_secs_f32() * 3.0).sin().abs() } else { 0.8 };
                for i in 0..7 {
                    let a = (k * 150.0 * (1.0 - i as f32 / 7.0).powi(2)) as u8;
                    let c = egui::Color32::from_rgba_unmultiplied(pal.red.r(), pal.red.g(), pal.red.b(), a);
                    ui.painter().rect_stroke(full.shrink(i as f32 * 1.5), CornerRadius::same(8), egui::Stroke::new(2.0, c), egui::StrokeKind::Inside);
                }
                if t < GLOW_PULSE {
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(40));
                }
            }
            ui.horizontal(|ui| {
                ui.label(icon(ic::BELL, 15.0, accent));
                let head = if self.error { "ERROR".to_string() } else if self.source.is_empty() { "REMINDER".to_string() } else { self.source.to_uppercase() };
                ui.label(RichText::new(head).size(11.0).color(accent).strong());
                let ago = (Local::now() - self.was).num_minutes();
                let when = store::describe_due(self.was, false, self.settings.use_24h);
                let txt = if ago >= 2 { format!("{when} · {ago} min ago") } else { when };
                ui.label(RichText::new(txt).size(12.0).color(pal.faint));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let tip = if alert { "Close" } else { "Dismiss" };
                    if ui.add(egui::Button::new(icon(ic::CLOSE, 10.0, pal.dim)).frame(false)).on_hover_text(tip).clicked() {
                        if alert {
                            store::close_alert(self.id);
                        } else {
                            store::dismiss(self.id);
                        }
                        close = true;
                    }
                });
            });
            ui.add_space(6.0);
            ui.add(egui::Label::new(RichText::new(&self.text).font(semi(18.0 * self.settings.font_scale)).color(pal.text)).wrap());
            if !self.detail.is_empty() {
                if self.error {
                    // each line is an error to read: bigger, brighter, a gap between them
                    ui.add_space(6.0);
                    for line in self.detail.lines().filter(|l| !l.trim().is_empty()) {
                        ui.add(egui::Label::new(RichText::new(line).size(14.0 * self.settings.font_scale).color(pal.text)).wrap());
                        ui.add_space(4.0);
                    }
                } else {
                    ui.add_space(2.0);
                    ui.add(egui::Label::new(RichText::new(&self.detail).size(13.0 * self.settings.font_scale).color(pal.dim)).wrap());
                }
            }
            if !self.steps.is_empty() {
                ui.add_space(4.0);
                let mut changed = false;
                for st in self.steps.iter_mut() {
                    let t = if st.done { RichText::new(&st.text).color(pal.faint).strikethrough() } else { RichText::new(&st.text).color(pal.text) };
                    if ui.checkbox(&mut st.done, t).changed() {
                        changed = true;
                    }
                }
                if changed && crate::store::set_steps(self.id, self.steps.clone(), !self.repeats) {
                    close = true; // all steps done: the item is done
                }
            }
            if !crate::md::plain(&self.notes).is_empty() {
                ui.add_space(4.0);
                let n: String = crate::md::plain(&self.notes).chars().take(600).collect();
                ui.add(egui::Label::new(RichText::new(n).size(13.0 * self.settings.font_scale).color(pal.dim)).wrap());
            }
            let links = crate::parse::links(&format!("{} {} {}", self.text, self.detail, self.notes));
            if !links.is_empty() {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(icon(ic::LINK, 12.0, pal.dim));
                    for l in &links {
                        ui.hyperlink_to(RichText::new(crate::parse::link_label(l)).color(pal.blue), l).on_hover_text(l.as_str());
                    }
                });
            }
            let mut watch_again = false;
            if let Some((tex, path)) = &self.picture {
                ui.add_space(8.0);
                let w = ui.available_width();
                let sz = tex.size_vec2();
                let h = (w * sz.y / sz.x).min(420.0);
                let r = ui.add(egui::Image::new(tex).fit_to_exact_size(Vec2::new(h * sz.x / sz.y, h)).corner_radius(8).sense(egui::Sense::click()));
                if !self.live.is_empty() {
                    let live = self.is_live();
                    let (txt, col) = if live { ("●  LIVE", pal.red) } else { ("Click to watch live", pal.text) };
                    let font = egui::FontId::proportional(11.5);
                    let galley = ui.painter().layout_no_wrap(txt.to_string(), font, col);
                    let at = r.rect.left_top() + Vec2::new(8.0, 8.0);
                    let bg = egui::Rect::from_min_size(at, galley.size() + Vec2::new(12.0, 6.0));
                    ui.painter().rect_filled(bg, CornerRadius::same(5), egui::Color32::from_black_alpha(170));
                    ui.painter().galley(at + Vec2::new(6.0, 3.0), galley, col);
                    let tip = if live { "Live from the doorbell camera" } else { "Watch the doorbell camera live again" };
                    if r.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !live {
                        watch_again = true;
                    }
                    if live {
                        // the badge turns back when the time is up
                        ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
                    }
                } else if r.on_hover_text("Open the picture").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    let _ = std::process::Command::new("explorer").arg(path).spawn();
                }
            }
            if watch_again {
                self.start_live(ui.ctx());
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let label = if alert { format!("{}  Close", ic::CLOSE) } else { format!("{}  Done", ic::CHECK) };
                let (fill, ink) = if self.error { (pal.red, egui::Color32::WHITE) } else { (pal.accent, pal.on_accent) };
                let done = egui::Button::new(RichText::new(label).color(ink)).fill(fill).min_size(Vec2::new(96.0, 30.0));
                if ui.add(done).clicked() {
                    if alert {
                        store::close_alert(self.id);
                    } else if self.repeats {
                        // the helper already moved it to the next occurrence
                        store::log("done (repeats)", self.id, &self.text);
                    } else {
                        store::set_done(self.id, true);
                    }
                    close = true;
                }
                let open = if self.open.starts_with("beeper:") {
                    Some(("Open in Beeper", "Opens the chat in Beeper and closes this"))
                } else if self.open.starts_with("rustdesk:") {
                    Some(("Connect with RustDesk", "Opens RustDesk on this connection and closes this"))
                } else {
                    None
                };
                if let Some((label, tip)) = open
                    && ui.add(egui::Button::new(label).min_size(Vec2::new(0.0, 30.0))).on_hover_text(tip).clicked()
                {
                    if let Some(id) = self.open.strip_prefix("rustdesk:") {
                        if !win::rustdesk_connect(id) {
                            store::log("rustdesk", self.id, "couldn't start RustDesk");
                        }
                    } else {
                        crate::beeper::open(&self.open);
                    }
                    store::close_alert(self.id);
                    close = true;
                }
                // nothing to snooze about someone at the door, or a PC that's now on
                if self.live.is_empty() && !self.open.starts_with("rustdesk:") {
                    let sn = self.settings.snooze_minutes;
                    if ui.add(egui::Button::new(format!("{}  Snooze {sn} min", ic::SNOOZE)).min_size(Vec2::new(0.0, 30.0))).clicked() {
                        store::snooze(self.id, sn as i64);
                        close = true;
                    }
                    // a chat alert's Open in Beeper takes this one's room
                    if self.open.is_empty() && ui.add(egui::Button::new("…").min_size(Vec2::new(30.0, 30.0))).on_hover_text("More snooze options").clicked() {
                        self.snooze_open = !self.snooze_open;
                    }
                }
            });
            if self.snooze_open {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for (l, m) in [("5 min", 5), ("30 min", 30), ("1 hour", 60), ("3 hours", 180)] {
                        if ui.button(l).clicked() {
                            store::snooze(self.id, m);
                            close = true;
                        }
                    }
                    if ui.button("Tomorrow 9am").clicked() {
                        let t = (Local::now() + chrono::Duration::days(1)).date_naive().and_time(self.settings.default_time());
                        let mins = (t.and_local_timezone(Local).single().unwrap_or_else(Local::now) - Local::now()).num_minutes();
                        store::snooze(self.id, mins.max(1));
                        close = true;
                    }
                });
            }
            ui.cursor().top() - top
        });
        let h = (r.inner.ceil() + 28.0).clamp(if self.error { 200.0 } else { 100.0 }, 800.0);
        if (h - self.last_h).abs() > 1.0 {
            self.last_h = h;
            // the stack keeper moves it to fit its new height
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(W, h)));
        }
        // a home alert (printer, doorbell, Home Assistant, webhook) closes itself after a while;
        // chat alerts and your own reminders wait for you. The mouse on it holds the timer.
        let mins = self.settings.alert_close_minutes as i64;
        // an error, and an alert sent with --stay, stays until it's been read and closed
        if alert && mins > 0 && !self.error && !self.stay && !self.open.starts_with("beeper:") && !close {
            if ctx.input(|i| i.pointer.has_pointer()) {
                self.shown = Local::now();
            } else if Local::now() - self.shown >= chrono::Duration::minutes(mins) {
                self.settings.alert_close_minutes = 0; // once: it may draw again before it goes
                store::log(&format!("alert closed itself after {mins} min"), self.id, &self.text);
                store::close_alert(self.id);
                close = true;
            }
        }
        if close {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        // keep the "min ago" fresh
        ctx.request_repaint_after(std::time::Duration::from_secs(30));
    }
}
