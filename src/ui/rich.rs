//! Formatted notes on screen (see md.rs): the notes box styles its Markdown as you type, and
//! away from the box the notes show formatted, pictures and all.

use super::{Pal, icon, semi};
use crate::md::{self, Kind, LineStyle};
use eframe::egui::{self, Color32, FontFamily, FontId, RichText, Sense, Stroke, Vec2, text::LayoutJob};
use std::collections::HashMap;
use std::time::{Duration, Instant};

fn heading_size(level: u8, base: f32) -> f32 {
    base * match level {
        1 => 1.45,
        2 => 1.25,
        _ => 1.1,
    }
}

/// How big a picture shows in the notes box: never wider than the box (`wrap`) or taller than
/// `max_h`, and never bigger than it really is.
pub fn pic_size(tex: Vec2, wrap: f32, max_h: f32) -> Vec2 {
    let w = tex.x.min((wrap - 4.0).max(40.0)).max(1.0);
    let mut s = tex * (w / tex.x.max(1.0));
    if s.y > max_h {
        s *= max_h / s.y;
    }
    s
}

/// The notes box's text, styled: headings bigger, bold bold, marks faint. A picture whose size
/// is known (`sizes`, by name) becomes an empty row as tall as the picture, painted over after.
pub fn edit_job(text: &str, pal: &Pal, base: f32, sizes: &HashMap<String, Vec2>, wrap: f32, max_h: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let fmt = |size: f32, family: FontFamily, color: Color32| egui::TextFormat { font_id: FontId::new(size, family), color, ..Default::default() };
    for raw in text.split_inclusive('\n') {
        let (l, nl) = match raw.strip_suffix('\n') {
            Some(x) => (x, true),
            None => (raw, false),
        };
        let p = md::line(l);
        let (size, family) = match p.kind {
            Kind::Heading(h) => (heading_size(h, base), FontFamily::Name("semi".into())),
            _ => (base, FontFamily::Proportional),
        };
        if let Kind::Picture(name) = &p.kind
            && let Some(sz) = sizes.get(name)
        {
            let h = pic_size(*sz, wrap, max_h).y + 8.0;
            let tf = egui::TextFormat { font_id: FontId::proportional(1.0), color: Color32::TRANSPARENT, line_height: Some(h), ..Default::default() };
            job.append(raw, 0.0, tf);
            continue;
        }
        match &p.kind {
            Kind::Picture(_) => job.append(l, 0.0, fmt(base * 0.85, FontFamily::Proportional, pal.faint)),
            Kind::Rule => job.append(l, 0.0, fmt(base, FontFamily::Proportional, pal.faint)),
            _ => {
                let mark = match p.kind {
                    Kind::Heading(_) | Kind::Quote => pal.faint,
                    _ => pal.accent,
                };
                job.append(p.prefix, 0.0, fmt(size, family.clone(), mark));
                let done = p.kind == Kind::Check(true);
                for sp in md::spans(p.body) {
                    let f = sp.fmt;
                    let fam = if f.bold { FontFamily::Name("semi".into()) } else { family.clone() };
                    let fam = if f.code { FontFamily::Monospace } else { fam };
                    let color = if f.marker {
                        pal.faint
                    } else if f.link {
                        pal.blue
                    } else if done || p.kind == Kind::Quote {
                        pal.dim
                    } else {
                        pal.text
                    };
                    let mut tf = fmt(if f.code { size * 0.9 } else { size }, fam, color);
                    tf.italics = f.italic && !f.marker;
                    if (f.strike || done) && !f.marker {
                        tf.strikethrough = Stroke::new(1.0, color);
                    }
                    if f.link {
                        tf.underline = Stroke::new(1.0, pal.blue.gamma_multiply(0.5));
                    }
                    if f.code {
                        tf.background = pal.hover;
                    }
                    job.append(&p.body[sp.range], 0.0, tf);
                }
            }
        }
        if nl {
            job.append("\n", 0.0, fmt(size, family, pal.text));
        }
    }
    if text.is_empty() {
        job.append("", 0.0, fmt(base, FontFamily::Proportional, pal.text));
    }
    job
}

/// Pictures for notes, decoded once into textures. A missing one (not synced here yet) is
/// looked for again every few seconds.
#[derive(Default)]
pub struct Pics {
    have: HashMap<String, egui::TextureHandle>,
    missing: HashMap<String, Instant>,
}

impl Pics {
    pub fn get(&mut self, ctx: &egui::Context, name: &str) -> Option<egui::TextureHandle> {
        if let Some(t) = self.have.get(name) {
            return Some(t.clone());
        }
        if self.missing.get(name).is_some_and(|t| t.elapsed() < Duration::from_secs(5)) {
            return None;
        }
        let loaded = std::fs::read(crate::picture::note_path(name)).ok().and_then(|b| crate::picture::decode_plain(&b, 1600));
        match loaded {
            Some((w, h, px)) => {
                let img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &px);
                let t = ctx.load_texture(format!("note-pic-{name}"), img, egui::TextureOptions::LINEAR);
                self.have.insert(name.to_string(), t.clone());
                self.missing.remove(name);
                Some(t)
            }
            None => {
                self.missing.insert(name.to_string(), Instant::now());
                None
            }
        }
    }
}

/// What a click on the formatted notes asks for.
pub enum ViewAct {
    /// Tick or untick the checklist item on this line
    Toggle(usize),
    /// Open the picture full size
    Open(String),
    /// Edit the notes
    Edit,
}

fn inline(ui: &mut egui::Ui, body: &str, size: f32, heading: bool, color: Color32, pal: &Pal, done: bool) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for sp in md::spans(body).into_iter().filter(|s| !s.fmt.marker) {
            let f = sp.fmt;
            let t = &body[sp.range];
            let mut rt = RichText::new(t).size(size).color(if f.link { pal.blue } else { color });
            if f.bold || heading {
                rt = rt.family(FontFamily::Name("semi".into()));
            }
            if f.italic {
                rt = rt.italics();
            }
            if f.strike || done {
                rt = rt.strikethrough();
            }
            if f.code {
                rt = rt.family(FontFamily::Monospace).size(size * 0.9).background_color(pal.hover);
            }
            match sp.url {
                Some(url) => {
                    super::hyperlink(ui, rt.underline(), &url).on_hover_text(&url);
                }
                None => {
                    // not selectable, so a click on the words opens the notes for typing
                    ui.add(egui::Label::new(rt).selectable(false));
                }
            }
        }
    });
}

/// The notes, formatted. Clicking a blank part asks to edit.
pub fn view(ui: &mut egui::Ui, text: &str, pal: &Pal, base: f32, pics: &mut Pics) -> Option<ViewAct> {
    let mut act = None;
    let id = ui.scope_id().with("notes-view");
    // the click-to-edit area goes in first so links, ticks and pictures on top of it still work
    let prev: Option<egui::Rect> = ui.ctx().data(|d| d.get_temp(id));
    if let Some(r) = prev {
        let bg = ui.interact(r, id, Sense::click());
        if bg.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
        }
        if bg.clicked() {
            act = Some(ViewAct::Edit);
        }
    }
    let inner = ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        for (n, l) in text.split('\n').enumerate() {
            let p = md::line(l);
            let pad = p.indent as f32 * 18.0;
            match &p.kind {
                Kind::Blank => {
                    ui.add_space(base * 0.5);
                }
                Kind::Heading(h) => {
                    ui.add_space(3.0);
                    inline(ui, p.body, heading_size(*h, base), true, pal.text, pal, false);
                }
                Kind::Text => inline(ui, p.body, base, false, pal.text, pal, false),
                Kind::Rule => {
                    ui.separator();
                }
                Kind::Quote => {
                    let r = ui.horizontal(|ui| {
                        ui.add_space(12.0);
                        inline(ui, p.body, base, false, pal.dim, pal, false);
                    });
                    let rr = r.response.rect;
                    ui.painter().line_segment([rr.left_top() + Vec2::new(3.0, 1.0), rr.left_bottom() + Vec2::new(3.0, -1.0)], Stroke::new(3.0, pal.border));
                }
                Kind::Bullet | Kind::Number(..) | Kind::Check(_) => {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.add_space(pad);
                        let done = p.kind == Kind::Check(true);
                        match p.kind {
                            Kind::Bullet => {
                                let mark = if p.indent % 2 == 1 { "◦" } else { "•" };
                                ui.add_sized([14.0, base * 1.3], egui::Label::new(RichText::new(mark).size(base).color(pal.accent)).selectable(false));
                            }
                            Kind::Number(k, m) => {
                                ui.add(egui::Label::new(RichText::new(format!("{k}{m}")).size(base).color(pal.accent)).selectable(false));
                            }
                            Kind::Check(d) => {
                                let mut d2 = d;
                                if ui.checkbox(&mut d2, "").on_hover_text(if d { "Untick" } else { "Tick" }).changed() {
                                    act = Some(ViewAct::Toggle(n));
                                }
                            }
                            _ => {}
                        }
                        inline(ui, p.body, base, false, if done { pal.dim } else { pal.text }, pal, done);
                    });
                }
                Kind::Picture(name) => match pics.get(ui.ctx(), name) {
                    Some(t) => {
                        let sz = t.size_vec2();
                        let w = sz.x.min(ui.available_width()).max(1.0);
                        let mut s = sz * (w / sz.x);
                        if s.y > 420.0 {
                            s *= 420.0 / s.y;
                        }
                        let r = ui.add(egui::Image::new((t.id(), s)).corner_radius(6).sense(Sense::click()));
                        if r.on_hover_text("Open full size").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            act = Some(ViewAct::Open(name.clone()));
                        }
                    }
                    None => {
                        ui.label(RichText::new(format!("{} Picture still to come from another device (next sync)", '\u{1F5BC}')).size(base * 0.85).color(pal.faint));
                    }
                },
            }
        }
    });
    let mut r = inner.response.rect;
    r.max.x = r.max.x.max(r.min.x + ui.available_width());
    ui.ctx().data_mut(|d| d.insert_temp(id, r));
    act
}

/// The formatting buttons over the notes box. Returns what was pressed.
pub fn toolbar(ui: &mut egui::Ui, pal: &Pal) -> Option<Tool> {
    let mut out = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let mut b = |ui: &mut egui::Ui, label: RichText, tip: &str, t: Tool| {
            if ui.add(egui::Button::new(label).frame(false).min_size(Vec2::new(26.0, 22.0))).on_hover_text(tip).clicked() {
                out = Some(t);
            }
        };
        b(ui, RichText::new("H").font(semi(14.0)).color(pal.dim), "Heading (again for a smaller one)", Tool::Line(LineStyle::Heading));
        b(ui, RichText::new("B").font(semi(14.0)).color(pal.dim), "Bold (Ctrl+B)", Tool::Wrap("**"));
        b(ui, RichText::new("I").size(14.0).italics().color(pal.dim), "Italic (Ctrl+I)", Tool::Wrap("*"));
        b(ui, RichText::new("S").size(14.0).strikethrough().color(pal.dim), "Strike through", Tool::Wrap("~~"));
        ui.add_space(4.0);
        b(ui, icon("\u{E8FD}", 14.0, pal.dim), "Bullets", Tool::Line(LineStyle::Bullet));
        b(ui, RichText::new("1.").font(semi(13.0)).color(pal.dim), "Numbered list", Tool::Line(LineStyle::Number));
        b(ui, icon("\u{E9D5}", 14.0, pal.dim), "Checklist", Tool::Line(LineStyle::Check));
        b(ui, RichText::new("❝").size(14.0).color(pal.dim), "Quote", Tool::Line(LineStyle::Quote));
        ui.add_space(4.0);
        b(ui, icon("\u{E8B9}", 14.0, pal.dim), "Add a picture (or paste one with Ctrl+V, or drop a file on the window)", Tool::Picture);
    });
    out
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool {
    Wrap(&'static str),
    Line(LineStyle),
    Picture,
}
