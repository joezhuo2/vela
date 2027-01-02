use crate::{config, ipc, safety};
use eframe::egui::{
    self, Align2, Color32, ColorImage, CornerRadius, CursorIcon, FontData, FontDefinitions, FontFamily, FontId, Galley, Id, Key, Pos2, Rect, Response, ScrollArea, Sense, Stroke,
    StrokeKind, TextureHandle, TextureOptions, Ui, UiBuilder, Vec2, ViewportCommand, WidgetInfo, WidgetType, pos2, text::LayoutJob, text::TextWrapping, vec2,
};
use egui_phosphor::regular as icon;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const S4: f32 = 4.0;
const S8: f32 = 8.0;
const S12: f32 = 12.0;
const S16: f32 = 16.0;
const S24: f32 = 24.0;
const S32: f32 = 32.0;
const ROUND: u8 = 8;
const BTN: f32 = 32.0;
const FAST: f32 = 0.12;

const FRAME: Color32 = Color32::from_rgb(16, 18, 20);
const PANEL: Color32 = Color32::from_rgb(23, 26, 29);
const RAISED: Color32 = Color32::from_rgb(33, 37, 41);
const HOVER: Color32 = Color32::from_rgb(43, 48, 53);
const LINE: Color32 = Color32::from_rgb(41, 45, 50);
const INK: Color32 = Color32::from_rgb(233, 236, 238);
const DIM: Color32 = Color32::from_rgb(163, 172, 180);
const FAINT: Color32 = Color32::from_rgb(128, 137, 145);
const ACCENT: Color32 = Color32::from_rgb(111, 211, 192);
const ACCENT_INK: Color32 = Color32::from_rgb(9, 32, 28);
const WARN: Color32 = Color32::from_rgb(240, 180, 90);
const BAD: Color32 = Color32::from_rgb(240, 134, 124);

#[derive(Default)]
struct Shared {
    out: Option<TcpStream>,
    state: Value,
    fresh: bool,
    online: bool,
    frame: Option<(String, ColorImage)>,
    error: Option<String>,
    focus: bool,
    view: Option<String>,
    opened: bool,
}

type Link = Arc<Mutex<Shared>>;

fn listen(link: &Link, ctx: &egui::Context) {
    loop {
        match ipc::connect() {
            Ok(mut s) => {
                let view = link.lock().unwrap().view.clone();
                let hello = format!("{}\n{}\n", json!({"cmd": "watch"}), json!({"cmd": "view", "session": view}));
                if s.write_all(hello.as_bytes()).is_ok()
                    && let Ok(r) = s.try_clone()
                {
                    link.lock().unwrap().out = Some(s);
                    for l in BufReader::new(r).lines().map_while(Result::ok) {
                        let Ok(v) = serde_json::from_str::<Value>(&l) else { continue };
                        receive(link, v);
                        ctx.request_repaint();
                    }
                }
            }
            Err(e) => link.lock().unwrap().error = Some(e),
        }
        {
            let mut l = link.lock().unwrap();
            l.out = None;
            l.online = false;
            l.frame = None;
        }
        ctx.request_repaint();
        std::thread::sleep(Duration::from_millis(1500));
    }
}

fn receive(link: &Link, mut v: Value) {
    match v["ev"].as_str() {
        Some("state") => {
            let mut l = link.lock().unwrap();
            l.state = v;
            l.online = true;
            l.fresh = true;
        }
        Some("frame") => {
            let Some(d) = v["data"].as_str().map(crate::codec::decode) else { return };
            let Ok(i) = image::load_from_memory(&d) else { return };
            let i = i.to_rgb8();
            let c = ColorImage::from_rgb([i.width() as usize, i.height() as usize], &i);
            link.lock().unwrap().frame = Some((v["session"].as_str().unwrap_or("").into(), c));
        }
        Some("focus") => link.lock().unwrap().focus = true,
        _ if v["ok"] == false => link.lock().unwrap().error = v["text"].take().as_str().map(str::to_owned),
        _ if v["id"] == "browse" => link.lock().unwrap().opened = true,
        _ => {}
    }
}

struct App {
    link: Link,
    state: Value,
    online: bool,
    pic: Option<(String, TextureHandle)>,
    session: String,
    settings: bool,
    flows: bool,
    side: bool,
    url: String,
    adding: bool,
    block: String,
    allow: String,
    files: String,
    error: Option<(String, Instant)>,
    asks: usize,
    card: (Value, Instant),
    copied: Option<Instant>,
    ending: Option<(String, Instant)>,
    busy: Option<Instant>,
    typed: bool,
    wide_font: bool,
    saved: String,
}

pub fn run() {
    let lock = std::fs::File::options().create(true).truncate(false).write(true).open(config::home().join("app.lock"));
    if lock.as_ref().is_ok_and(|l| l.try_lock().is_err()) {
        let _ = ipc::ask(&json!({"cmd": "focus"}));
        return;
    }
    let ui: Value = std::fs::read_to_string(config::home().join("window.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let n = |i: usize, d: f64| ui["size"][i].as_f64().filter(|v| (300.0..8000.0).contains(v)).unwrap_or(d) as f32;
    let mut viewport = egui::ViewportBuilder::default().with_title("Vela").with_inner_size([n(0, 1180.0), n(1, 760.0)]).with_min_inner_size([400.0, 420.0]);
    if let Ok(i) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/vela.png")) {
        viewport = viewport.with_icon(i);
    }
    if std::env::var_os("VELA_TEST_WINDOW").is_some() {
        viewport = viewport.with_active(false).with_position([-3000.0, 100.0]);
    }
    let r = eframe::run_native(
        "Vela",
        eframe::NativeOptions { viewport, ..Default::default() },
        Box::new(move |cc| {
            style(&cc.egui_ctx, false);
            let link = Link::default();
            let s = |k: &str| ui[k].as_str().unwrap_or("").to_owned();
            link.lock().unwrap().view = Some(s("session")).filter(|s| !s.is_empty());
            let (l, ctx) = (link.clone(), cc.egui_ctx.clone());
            std::thread::spawn(move || listen(&l, &ctx));
            Ok(Box::new(App {
                link,
                state: Value::Null,
                online: false,
                pic: None,
                session: s("session"),
                settings: ui["settings"] == true,
                flows: ui["flows"] == true,
                side: ui["side"] != false,
                url: s("url"),
                adding: ui["adding"] == true,
                block: s("block"),
                allow: s("allow"),
                files: s("files"),
                error: None,
                asks: 0,
                card: (Value::Null, Instant::now()),
                copied: None,
                ending: None,
                busy: None,
                typed: false,
                wide_font: false,
                saved: String::new(),
            }))
        }),
    );
    if let Err(e) = r {
        let _ = std::fs::write(config::home().join("app-error.txt"), e.to_string());
    }
    drop(lock);
}

fn style(ctx: &egui::Context, wide: bool) {
    let mut f = FontDefinitions::default();
    f.font_data.insert("inter".into(), Arc::new(FontData::from_static(include_bytes!("../assets/fonts/Inter.ttf"))));
    egui_phosphor::add_to_fonts(&mut f, egui_phosphor::Variant::Regular);
    let p = f.families.get_mut(&FontFamily::Proportional).unwrap();
    p.insert(0, "inter".into());
    f.families.insert(FontFamily::Name("icons".into()), vec!["phosphor".into()]);
    if wide && let Ok(b) = std::fs::read("C:/Windows/Fonts/msyh.ttc") {
        f.font_data.insert("wide".into(), Arc::new(FontData::from_owned(b)));
        f.families.get_mut(&FontFamily::Proportional).unwrap().push("wide".into());
    }
    ctx.set_fonts(f);
    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut_of(egui::Theme::Dark, |s| {
        s.animation_time = FAST;
        s.visuals.panel_fill = FRAME;
        s.visuals.window_fill = RAISED;
        s.visuals.override_text_color = Some(INK);
        s.visuals.selection.bg_fill = Color32::from_rgb(36, 84, 77);
        s.visuals.selection.stroke = Stroke::new(1.0, INK);
        s.visuals.popup_shadow = egui::Shadow::NONE;
        s.visuals.window_stroke = Stroke::new(1.0, LINE);
        s.interaction.tooltip_delay = 0.35;
        s.spacing.scroll = egui::style::ScrollStyle::thin();
        s.spacing.item_spacing = vec2(S8, S8);
        for (_, id) in &mut s.text_styles {
            id.size = 13.0;
        }
    });
}

fn font(size: f32) -> FontId {
    FontId::proportional(size)
}

fn fit(ui: &Ui, text: &str, size: f32, color: Color32, width: f32, rows: usize) -> Arc<Galley> {
    let mut j = LayoutJob::simple(text.replace('\n', " "), font(size), color, width.max(1.0));
    j.wrap = TextWrapping { max_width: width.max(1.0), max_rows: rows, break_anywhere: rows == 1, overflow_character: Some('…') };
    ui.painter().layout_job(j)
}

fn put(ui: &Ui, at: Pos2, a: Align2, text: &str, size: f32, color: Color32) -> Rect {
    let glyph = text.chars().all(|c| ('\u{e000}'..'\u{f8ff}').contains(&c)) && !text.is_empty();
    ui.painter().text(at, a, text, if glyph { FontId::new(size, FontFamily::Name("icons".into())) } else { font(size) }, color)
}

fn ring(ui: &Ui, r: &Response, round: u8) {
    if r.has_focus() {
        ui.painter().rect_stroke(r.rect.expand(2.0), CornerRadius::same(round + 2), Stroke::new(1.5, ACCENT), StrokeKind::Outside);
    }
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    a.lerp_to_gamma(b, t)
}

#[derive(Clone, Copy, PartialEq)]
enum Look {
    Main,
    Soft,
    Bad,
}

fn button_width(ui: &Ui, text: &str) -> f32 {
    ui.painter().layout_no_wrap(text.into(), font(13.0), INK).size().x + 2.0 * S12
}

fn button_at(ui: &mut Ui, rect: Rect, text: &str, look: Look, on: bool) -> Response {
    let r = ui.interact(rect, ui.id().with(("b", text, rect.min.x as i32, rect.min.y as i32)), if on { Sense::click() } else { Sense::hover() });
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, on, text));
    let h = ui.ctx().animate_bool_with_time(r.id, r.hovered() && on, FAST);
    let (base, over, ink) = match look {
        Look::Main => (ACCENT, Color32::from_rgb(141, 226, 210), ACCENT_INK),
        Look::Soft => (RAISED, HOVER, INK),
        Look::Bad => (RAISED, Color32::from_rgb(74, 42, 40), BAD),
    };
    let mut fill = mix(base, over, h);
    if r.is_pointer_button_down_on() {
        fill = mix(fill, FRAME, 0.25);
    }
    let a = if on { 1.0 } else { 0.4 };
    ui.painter().rect_filled(rect, CornerRadius::same(ROUND), fill.gamma_multiply(a));
    let g = fit(ui, text, 13.0, ink.gamma_multiply(a), rect.width() - 2.0 * S8, 1);
    ui.painter().galley(rect.center() - g.size() / 2.0, g, ink);
    ring(ui, &r, ROUND);
    if on { r.on_hover_cursor(CursorIcon::PointingHand) } else { r }
}

fn icon_at(ui: &mut Ui, rect: Rect, glyph: &str, tip: &str, color: Color32) -> Response {
    let r = ui.interact(rect, ui.id().with(("i", tip, rect.min.x as i32, rect.min.y as i32)), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, tip));
    let h = ui.ctx().animate_bool_with_time(r.id, r.hovered(), FAST);
    let fill = if r.is_pointer_button_down_on() { RAISED } else { HOVER };
    ui.painter().rect_filled(rect, CornerRadius::same(ROUND), fill.gamma_multiply(h));
    put(ui, rect.center(), Align2::CENTER_CENTER, glyph, 16.0, mix(color, INK, h));
    ring(ui, &r, ROUND);
    r.on_hover_text(tip).on_hover_cursor(CursorIcon::PointingHand)
}

fn switch(ui: &mut Ui, label: &str, on: bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, on, label));
    let h = ui.ctx().animate_bool_with_time(r.id.with("h"), r.hovered(), FAST);
    let t = ui.ctx().animate_bool_with_time(r.id, on, FAST);
    let back = rect.expand2(vec2(S12, 0.0));
    ui.painter().rect_filled(back, CornerRadius::same(ROUND), RAISED.gamma_multiply(h));
    let track = Rect::from_center_size(pos2(rect.right() - 17.0, rect.center().y), vec2(34.0, 20.0));
    ui.painter().rect_filled(track, CornerRadius::same(10), mix(HOVER, ACCENT, t));
    ui.painter().circle_filled(pos2(egui::lerp(track.left() + 10.0..=track.right() - 10.0, t), track.center().y), 7.0, mix(DIM, ACCENT_INK, t));
    let g = fit(ui, label, 13.0, INK, rect.width() - 34.0 - S16, 1);
    ui.painter().galley(pos2(rect.left(), rect.center().y - g.size().y / 2.0), g, INK);
    if r.has_focus() {
        ui.painter().rect_stroke(back, CornerRadius::same(ROUND), Stroke::new(1.5, ACCENT), StrokeKind::Inside);
    }
    r.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

fn field(ui: &mut Ui, rect: Rect, text: &mut String, hint: &str) -> (Response, bool) {
    let id = ui.id().with(("f", hint));
    let on = ui.memory(|m| m.has_focus(id));
    let over = ui.rect_contains_pointer(rect);
    ui.painter().rect_filled(rect, CornerRadius::same(ROUND), RAISED);
    let edge = if on { ACCENT } else if over { FAINT } else { LINE };
    ui.painter().rect_stroke(rect, CornerRadius::same(ROUND), Stroke::new(1.0, edge), StrokeKind::Inside);
    let r = ui.put(
        rect.shrink2(vec2(S12, 0.0)),
        egui::TextEdit::singleline(text).id(id).frame(egui::Frame::NONE).font(font(13.0)).hint_text(egui::RichText::new(hint).color(FAINT)).vertical_align(egui::Align::Center).margin(egui::Margin::ZERO),
    );
    r.widget_info(|| {
        let mut i = WidgetInfo::text_edit(true, "", text.as_str(), hint);
        i.label = Some(hint.into());
        i
    });
    let go = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    (r, go)
}

fn child<R>(ui: &mut Ui, id: &str, rect: Rect, f: impl FnOnce(&mut Ui) -> R) -> R {
    let mut c = ui.new_child(UiBuilder::new().id_salt(id).max_rect(rect));
    c.set_clip_rect(rect.expand(3.0).intersect(ui.clip_rect()));
    f(&mut c)
}

fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

fn host(url: &str) -> String {
    safety::host(url).trim_start_matches("www.").to_owned()
}

fn sentence(step: &Value) -> String {
    let on = text(step, "on");
    let name = on.split_once('"').map_or(on, |x| x.1.trim_end_matches('"'));
    let name = if name.is_empty() { on } else { name };
    let t = text(step, "text");
    match text(step, "do") {
        "open" | "open_tab" => format!("Opened {}", host(t)),
        "click" | "double_click" => format!("Clicked {name}"),
        "right_click" => format!("Right-clicked {name}"),
        "click_at" => format!("Clicked at {t}"),
        "fill" | "type" if step["secret"] == true => format!("Filled {name}"),
        "fill" | "type" => format!("Typed \"{t}\" in {name}"),
        "select" => format!("Chose {t} in {name}"),
        "check" => format!("Checked {name}"),
        "uncheck" => format!("Unchecked {name}"),
        "press" => format!("Pressed {t}"),
        "hover" => format!("Pointed at {name}"),
        "scroll" => format!("Scrolled {}", if t.is_empty() { "down" } else { t }),
        "wait" => format!("Waited for {t}"),
        "back" => "Went back".into(),
        "forward" => "Went forward".into(),
        "reload" => "Reloaded".into(),
        "upload" => format!("Uploaded {}", t.rsplit(['/', '\\']).next().unwrap_or(t)),
        "drag" => format!("Dragged {name}"),
        "dialog" => if t == "dismiss" { "Dismissed a dialog" } else { "Accepted a dialog" }.into(),
        d => d.to_owned(),
    }
}

fn clock(ms: u64) -> String {
    let ago = crate::hub::now_ms().saturating_sub(ms) / 1000;
    match ago {
        0..=59 => "now".into(),
        60..=3599 => format!("{}m", ago / 60),
        3600..=86399 => format!("{}h", ago / 3600),
        _ => format!("{}d", ago / 86400),
    }
}

impl App {
    fn send(&mut self, v: &Value) -> bool {
        let ok = self.link.lock().unwrap().out.as_mut().is_some_and(|s| writeln!(s, "{v}").is_ok());
        if !ok {
            self.fail("Vela's background process is not answering. Trying again.");
        }
        ok
    }

    fn fail(&mut self, e: &str) {
        self.error = Some((e.into(), Instant::now()));
    }

    fn choose(&mut self, name: &str) {
        self.settings = false;
        if self.session != name {
            self.session = name.into();
            self.pic = None;
            self.link.lock().unwrap().view = Some(name.into());
            self.send(&json!({"cmd": "view", "session": name}));
        }
    }

    fn sessions(&self) -> Vec<Value> {
        self.state["sessions"].as_array().cloned().unwrap_or_default()
    }

    fn sync(&mut self, ctx: &egui::Context) {
        let mut l = self.link.lock().unwrap();
        self.online = l.online;
        let frame = l.frame.take();
        let (focus, error, opened) = (std::mem::take(&mut l.focus), l.error.take(), std::mem::take(&mut l.opened));
        if std::mem::take(&mut l.fresh) {
            self.state = std::mem::take(&mut l.state);
        }
        drop(l);
        if let Some(e) = error {
            self.busy = None;
            self.fail(&e);
        }
        if let Some((name, img)) = frame
            && name == self.session
        {
            match &mut self.pic {
                Some((n, t)) if *n == name && t.size() == img.size => t.set(img, TextureOptions::LINEAR),
                p => *p = Some((name, ctx.load_texture("view", img, TextureOptions::LINEAR))),
            }
        }
        if opened && self.busy.take().is_some() && self.typed {
            self.adding = false;
            self.url.clear();
        }
        let asks = self.state["asks"].as_array().map_or(0, Vec::len) + self.sessions().iter().filter(|s| waiting(s)).count();
        if focus || asks > self.asks {
            if focus {
                ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(ViewportCommand::Focus);
            }
            ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(egui::UserAttentionType::Critical));
            if let Some(n) = self.state["asks"][0]["session"].as_str().map(str::to_owned).or_else(|| self.sessions().iter().find(|s| waiting(s)).map(|s| text(s, "name").to_owned())) {
                self.adding = false;
                self.choose(&n);
            }
        }
        self.asks = asks;
        let names: Vec<String> = self.sessions().iter().map(|s| text(s, "name").to_owned()).collect();
        if self.online && !names.contains(&self.session) {
            let n = names.last().cloned().unwrap_or_default();
            let was = self.settings;
            self.choose(&n);
            self.settings = was;
        }
        if !self.wide_font && self.state.to_string().chars().any(|c| ('\u{2e80}'..'\u{fb00}').contains(&c)) {
            self.wide_font = true;
            style(ctx, true);
        }
    }

    fn remember(&mut self, ctx: &egui::Context) {
        let size = ctx.input(|i| i.viewport().inner_rect.map(|r| r.size())).unwrap_or(vec2(1180.0, 760.0));
        let v = json!({"size": [size.x.round(), size.y.round()], "session": self.session, "settings": self.settings, "flows": self.flows, "side": self.side,
                       "url": self.url, "adding": self.adding, "block": self.block, "allow": self.allow, "files": self.files})
        .to_string();
        if v != self.saved && !ctx.input(|i| i.pointer.any_down()) {
            let _ = config::write(&config::home().join("window.json"), &v);
            self.saved = v;
        }
    }

    fn sidebar(&mut self, ui: &mut Ui, rect: Rect, narrow: bool) {
        let head = Rect::from_min_size(rect.min + vec2(S8, S8), vec2(rect.width() - S16, 40.0));
        if !narrow {
            put(ui, head.left_center() + vec2(S12, 0.0), Align2::LEFT_CENTER, "Vela", 15.0, INK);
        }
        let plus = Rect::from_center_size(if narrow { head.center() } else { head.right_center() - vec2(BTN / 2.0, 0.0) }, Vec2::splat(BTN));
        if icon_at(ui, plus, icon::PLUS, "Open a site (Ctrl+T)", DIM).clicked() {
            self.adding = self.settings || !self.adding;
            self.settings = false;
        }
        let foot = Rect::from_min_max(pos2(rect.left() + S8, rect.bottom() - S8 - 36.0), rect.right_bottom() - vec2(S8, S8));
        let own = Rect::from_min_size(pos2(rect.left() + S8, head.bottom() + S8), vec2(rect.width() - S16, 48.0));
        self.own_browser(ui, own, narrow);
        let list = Rect::from_min_max(pos2(rect.left() + S8, own.bottom() + S16), pos2(rect.right() - S8, foot.top() - S8));
        let all = self.sessions();
        let row = 52.0;
        let mut go = None;
        let mut end = None;
        child(ui, "sessions", list, |ui| {
            if all.is_empty() && !narrow {
                let t = if self.online { "No agents yet" } else { "Starting…" };
                put(ui, list.min + vec2(S12, S8), Align2::LEFT_TOP, t, 13.0, FAINT);
            }
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ScrollArea::vertical().auto_shrink(false).show_rows(ui, row, all.len(), |ui, rows| {
                let top = ui.cursor().min;
                if let Some(i) = all.iter().position(|s| text(s, "name") == self.session).filter(|_| !self.settings) {
                    let y = ui.ctx().animate_value_with_time(Id::new("chosen"), i as f32 * row, FAST);
                    let r = Rect::from_min_size(top + vec2(0.0, y - rows.start as f32 * row), vec2(list.width(), row - S4));
                    ui.painter().rect_filled(r, CornerRadius::same(ROUND), RAISED);
                }
                for s in &all[rows] {
                    let name = text(s, "name");
                    let (r, _) = ui.allocate_exact_size(vec2(list.width(), row), Sense::hover());
                    let r = Rect::from_min_size(r.min, vec2(r.width(), row - S4));
                    let resp = ui.interact(r, Id::new(("s", name)), Sense::click());
                    resp.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, name == self.session, name));
                    let over = ui.rect_contains_pointer(r);
                    let h = ui.ctx().animate_bool_with_time(resp.id, over && name != self.session, FAST);
                    ui.painter().rect_filled(r, CornerRadius::same(ROUND), RAISED.gamma_multiply(h * 0.6));
                    let dot = if narrow { r.center() } else { pos2(r.left() + S16, r.top() + 17.0) };
                    let asking = waiting(s) || self.state["asks"].as_array().is_some_and(|a| a.iter().any(|a| a["session"] == name));
                    status(ui, dot, s, asking);
                    ring(ui, &resp, ROUND);
                    if narrow {
                        if resp.on_hover_text(name).clicked() {
                            go = Some(name.to_owned());
                        }
                        continue;
                    }
                    let x = r.left() + S32;
                    let w = r.right() - x - S12 - if over { 28.0 } else { 0.0 };
                    let g = fit(ui, name, 13.0, INK, w, 1);
                    ui.painter().galley(pos2(x, r.top() + S8), g, INK);
                    let sub = if asking { "Needs you".to_owned() } else { Some(host(text(s, "url"))).filter(|h| !h.is_empty()).unwrap_or_else(|| "No page".into()) };
                    let c = if asking { WARN } else { FAINT };
                    let g = fit(ui, &sub, 12.0, c, w, 1);
                    ui.painter().galley(pos2(x, r.top() + 26.0), g, c);
                    if over {
                        let sure = self.ending.as_ref().is_some_and(|(n, t)| n == name && t.elapsed() < Duration::from_secs(3));
                        let b = Rect::from_center_size(pos2(r.right() - S8 - 12.0, r.center().y), Vec2::splat(24.0));
                        let (g, tip, c) = if sure { (icon::CHECK, "Click again to end it", BAD) } else { (icon::X, "End session", FAINT) };
                        if icon_at(ui, b, g, tip, c).clicked() {
                            if sure {
                                end = Some(name.to_owned());
                            } else {
                                self.ending = Some((name.to_owned(), Instant::now()));
                            }
                            continue;
                        }
                    }
                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        go = Some(name.to_owned());
                    }
                }
            });
        });
        if let Some(n) = end {
            self.ending = None;
            self.send(&json!({"cmd": "end", "session": n}));
        } else if let Some(n) = go {
            self.adding = false;
            self.choose(&n);
        }
        let r = ui.interact(foot, Id::new("settings"), Sense::click());
        r.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, self.settings, "Settings"));
        let h = ui.ctx().animate_bool_with_time(r.id, r.hovered() || self.settings, FAST);
        ui.painter().rect_filled(foot, CornerRadius::same(ROUND), RAISED.gamma_multiply(h));
        let ink = mix(DIM, INK, h);
        if narrow {
            put(ui, foot.center(), Align2::CENTER_CENTER, icon::GEAR_SIX, 16.0, ink);
        } else {
            put(ui, foot.left_center() + vec2(S16, 0.0), Align2::CENTER_CENTER, icon::GEAR_SIX, 16.0, ink);
            put(ui, foot.left_center() + vec2(S32, 0.0), Align2::LEFT_CENTER, "Settings", 13.0, ink);
        }
        ring(ui, &r, ROUND);
        if r.on_hover_text("Settings (Ctrl+,)").on_hover_cursor(CursorIcon::PointingHand).clicked() {
            self.settings = !self.settings;
        }
    }

    fn own_browser(&mut self, ui: &mut Ui, r: Rect, narrow: bool) {
        let resp = ui.interact(r, Id::new("own browser"), if self.online { Sense::click() } else { Sense::hover() });
        resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, self.online, "Your browser"));
        let h = ui.ctx().animate_bool_with_time(resp.id, resp.hovered() && self.online, FAST);
        let fill = if resp.is_pointer_button_down_on() { RAISED } else { RAISED.gamma_multiply(h * 0.6) };
        ui.painter().rect_filled(r, CornerRadius::same(ROUND), fill);
        ring(ui, &resp, ROUND);
        let n = self.state["yours"].as_u64().unwrap_or(0);
        let sub = match n {
            _ if self.opening() => "Opening…".to_owned(),
            0 => "Closed".into(),
            1 => "1 tab open".into(),
            n => format!("{n} tabs open"),
        };
        let a = if self.online { 1.0 } else { 0.4 };
        let ink = if n > 0 { ACCENT } else { mix(DIM, INK, h) }.gamma_multiply(a);
        put(ui, if narrow { r.center() } else { pos2(r.left() + S16, r.top() + 17.0) }, Align2::CENTER_CENTER, icon::BROWSER, 16.0, ink);
        if !narrow {
            let w = r.width() - S32 - S12;
            let g = fit(ui, "Your browser", 13.0, INK, w, 1);
            ui.painter().galley_with_override_text_color(pos2(r.left() + S32, r.top() + S8), g, INK.gamma_multiply(a));
            let g = fit(ui, &sub, 12.0, FAINT, w, 1);
            ui.painter().galley(pos2(r.left() + S32, r.top() + 26.0), g, FAINT);
        }
        let resp = if narrow { resp.on_hover_text(format!("Your browser: {}", sub.to_lowercase())) } else { resp };
        if self.online && resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            self.browse("");
        }
    }

    fn cards(&mut self, ui: &mut Ui, area: Rect) -> f32 {
        let asks = self.state["asks"].as_array().cloned().unwrap_or_default();
        let held = self.sessions().into_iter().find(|s| text(s, "name") == self.session).filter(|s| s["held"].is_string());
        let pick = asks.iter().find(|a| a["session"] == self.session.as_str()).or_else(|| asks.first()).cloned();
        let open = pick.is_some() || held.is_some();
        let t = ui.ctx().animate_bool_with_time(Id::new("card"), open, 0.18);
        if !open {
            return 0.0;
        }
        let tight = area.width() < 560.0;
        let (title, body) = pick.as_ref().map_or_else(
            || {
                let h = held.as_ref().unwrap();
                (if waiting(h) { "This needs you" } else { "You have control" }.to_owned(), text(h, "held").to_owned())
            },
            |a| {
                let more = if asks.len() > 1 { format!(" (1 of {})", asks.len()) } else { String::new() };
                let q = match text(a, "kind") {
                    "login" => "Let this agent be signed in as you on",
                    "purchase" => "Allow this purchase on",
                    "send" => "Allow sending this on",
                    "delete" => "Allow deleting this on",
                    "password" => "Allow typing a password on",
                    _ => "Allow this upload to",
                };
                let site = text(a, "site");
                let n = site.chars().count();
                let site = if n > 44 { format!("…{}", site.chars().skip(n - 43).collect::<String>()) } else { site.to_owned() };
                (format!("{q} {site}?{more}"), text(a, "text").to_owned())
            },
        );
        let id = pick.as_ref().map_or(Value::Null, |a| a["id"].clone());
        if self.card.0 != id {
            self.card = (id, Instant::now());
        }
        let guard = Duration::from_millis(600).saturating_sub(self.card.1.elapsed());
        let settled = pick.is_none() || guard.is_zero();
        if !settled {
            ui.ctx().request_repaint_after(guard);
        }
        let mut acts: Vec<(&str, Look)> = vec![];
        if let Some(a) = &pick {
            acts.push(("Deny", Look::Bad));
            if a["kind"] != "purchase" {
                acts.push(("Always here", Look::Soft));
            }
            acts.push(("Allow", Look::Main));
        } else {
            acts.push(("Show window", Look::Soft));
            acts.push(("Hand back", Look::Main));
        }
        let bw: f32 = acts.iter().map(|a| button_width(ui, a.0) + S8).sum::<f32>() - S8;
        let tw = area.width() - 2.0 * S16 - if tight { 0.0 } else { bw + S16 };
        let gt = fit(ui, &title, 14.0, INK, tw, 2);
        let gb = fit(ui, &body, 13.0, DIM, tw, 3);
        let words = gt.size().y + S4 + gb.size().y;
        let h = 2.0 * S12 + if tight { words + S12 + BTN } else { words.max(BTN) };
        let r = Rect::from_min_size(area.min, vec2(area.width(), h * t));
        ui.painter().rect_filled(r, CornerRadius::same(ROUND), Color32::from_rgb(45, 38, 26));
        ui.painter().rect_stroke(r, CornerRadius::same(ROUND), Stroke::new(1.0, WARN.gamma_multiply(0.45)), StrokeKind::Inside);
        if t < 0.98 {
            return h.mul_add(t, S12 * t);
        }
        let top = if tight { r.top() + S12 } else { r.center().y - words / 2.0 };
        let (sh, full) = (gt.size().y, gb.elided);
        ui.painter().galley(pos2(r.left() + S16, top), gt, INK);
        let br = Rect::from_min_size(pos2(r.left() + S16, top + sh + S4), gb.size());
        ui.painter().galley(br.min, gb, DIM);
        if full {
            ui.interact(br, Id::new("card text"), Sense::hover()).on_hover_text(&body);
        }
        let mut x = if tight { r.left() + S16 } else { r.right() - S16 - bw };
        let y = if tight { r.bottom() - S12 - BTN } else { r.center().y - BTN / 2.0 };
        for (name, look) in acts {
            let w = button_width(ui, name);
            if button_at(ui, Rect::from_min_size(pos2(x, y), vec2(w, BTN)), name, look, self.online && settled).clicked() {
                let s = held.as_ref().map(|h| h["name"].clone());
                match (name, &pick) {
                    ("Show window", _) => self.take(),
                    ("Hand back", _) => {
                        self.send(&json!({"cmd": "release", "session": s}));
                    }
                    (_, Some(a)) => {
                        self.send(&json!({"cmd": "answer", "ask": a["id"], "yes": name != "Deny", "always": name == "Always here"}));
                    }
                    _ => {}
                }
            }
            x += w + S8;
        }
        h + S12
    }

    fn take(&mut self) {
        #[cfg(windows)]
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(u32::MAX);
        }
        let s = self.session.clone();
        self.send(&json!({"cmd": "take", "session": s}));
    }

    fn opening(&self) -> bool {
        self.busy.is_some_and(|b| b.elapsed() < Duration::from_secs(20))
    }

    fn browse(&mut self, url: &str) {
        if self.opening() {
            return;
        }
        #[cfg(windows)]
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(u32::MAX);
        }
        if self.send(&json!({"cmd": "browse", "id": "browse", "url": url})) {
            self.busy = Some(Instant::now());
            self.typed = !url.is_empty();
        }
    }

    fn center(&mut self, ui: &mut Ui, area: Rect, wide: bool) {
        let mut y = area.top();
        let all = self.sessions();
        let s = all.iter().find(|s| text(s, "name") == self.session).cloned();
        let bar = Rect::from_min_size(area.min, vec2(area.width(), BTN));
        if self.adding || s.is_none() {
            return self.welcome(ui, area, all.is_empty());
        }
        let s = s.unwrap();
        let held = s["held"].is_string();
        let mut right = bar.right();
        let side = Rect::from_min_size(pos2(right - BTN, bar.top()), Vec2::splat(BTN));
        if icon_at(ui, side, icon::SIDEBAR_SIMPLE, if self.side { "Hide activity" } else { "Show activity" }, if self.side && wide { INK } else { DIM }).clicked() {
            self.side = !self.side;
        }
        right -= BTN + S8;
        if !held {
            let w = button_width(ui, "Take control");
            let r = Rect::from_min_size(pos2(right - w, bar.top()), vec2(w, BTN));
            if button_at(ui, r, "Take control", Look::Soft, self.online && !text(&s, "url").is_empty()).clicked() {
                self.take();
            }
            right -= w + S8;
        }
        let title = Some(text(&s, "title")).filter(|t| !t.is_empty()).unwrap_or("No page open");
        let tw = right - bar.left() - S8;
        let g = fit(ui, title, 14.0, INK, tw, 1);
        ui.painter().galley(pos2(bar.left(), bar.top() - 1.0), g, INK);
        let g = fit(ui, text(&s, "url").trim_start_matches("https://"), 12.0, FAINT, tw, 1);
        ui.painter().galley(pos2(bar.left(), bar.top() + 17.0), g, FAINT);
        ui.interact(Rect::from_min_size(bar.min, vec2(tw, BTN)), Id::new("where"), Sense::hover()).on_hover_text(text(&s, "url"));
        y += BTN + S12;
        y += self.cards(ui, Rect::from_min_max(pos2(area.left(), y), area.max));
        let view = Rect::from_min_max(pos2(area.left(), y), area.max);
        if view.height() < 40.0 {
            return;
        }
        if let Some((_, t)) = self.pic.as_ref().filter(|p| p.0 == self.session && s["live"] == true) {
            let sz = t.size_vec2();
            let k = (view.width() / sz.x).min(view.height() / sz.y);
            let r = Rect::from_center_size(pos2(view.center().x, view.top() + (sz.y * k / 2.0)), sz * k);
            egui::Image::new((t.id(), sz)).corner_radius(ROUND).paint_at(ui, r);
        } else {
            ui.painter().rect_filled(view, CornerRadius::same(ROUND), FRAME);
            let (g, t) = if !self.online {
                (icon::PLUGS, "Reconnecting…")
            } else if s["live"] == true {
                (icon::HOURGLASS_SIMPLE, "Waiting for a picture of the page")
            } else {
                (icon::BROWSER, "The page is closed. It opens again when the agent uses it.")
            };
            empty(ui, view, g, t);
        }
    }

    fn welcome(&mut self, ui: &mut Ui, area: Rect, first: bool) {
        let w = area.width().min(480.0);
        let h = if first { 260.0 } else { 150.0 };
        let r = Rect::from_center_size(area.center(), vec2(w, h));
        child(ui, "welcome", r, |ui| {
            ui.spacing_mut().item_spacing = vec2(S8, S8);
            put(ui, r.min, Align2::LEFT_TOP, "Open a site", 20.0, INK);
            let g = fit(ui, "It opens in your own browser. Agents ask before they use a site you use there.", 13.0, DIM, w, 2);
            ui.painter().galley(r.min + vec2(0.0, S32), g, DIM);
            let busy = self.opening();
            let label = if busy { "Opening…" } else { "Open" };
            let bw = button_width(ui, "Opening…");
            let f = Rect::from_min_size(r.min + vec2(0.0, 64.0), vec2(w - bw - S8, BTN));
            let (_, go) = field(ui, f, &mut self.url, "example.com");
            let b = Rect::from_min_size(pos2(f.right() + S8, f.top()), vec2(bw, BTN));
            let on = self.online && !busy && !self.url.trim().is_empty();
            if button_at(ui, b, label, Look::Main, on).clicked() || (go && on) {
                let u = self.url.trim().to_owned();
                self.browse(&u);
            }
            if busy {
                ui.ctx().request_repaint_after(Duration::from_millis(500));
            }
            if first {
                let y = f.bottom() + S32;
                put(ui, pos2(r.left(), y), Align2::LEFT_TOP, "Or connect an agent", 14.0, INK);
                self.command(ui, Rect::from_min_size(pos2(r.left(), y + S24 + S4), vec2(w, 40.0)));
            }
        });
    }

    fn command(&mut self, ui: &mut Ui, r: Rect) {
        let exe = std::env::current_exe().map(|p| p.with_file_name("vela.exe").display().to_string()).unwrap_or_default();
        let cmd = format!("claude mcp add -s user vela -- \"{exe}\" mcp");
        ui.painter().rect_filled(r, CornerRadius::same(ROUND), RAISED);
        let done = self.copied.is_some_and(|t| t.elapsed() < Duration::from_millis(1600));
        let b = Rect::from_center_size(pos2(r.right() - S4 - 16.0, r.center().y), Vec2::splat(BTN));
        let mut j = LayoutJob::simple(cmd.clone(), FontId::monospace(12.0), DIM, r.width() - S12 - BTN - S8);
        j.wrap.max_rows = 1;
        j.wrap.break_anywhere = true;
        let g = ui.painter().layout_job(j);
        ui.painter().galley(pos2(r.left() + S12, r.center().y - g.size().y / 2.0), g, DIM);
        let t = ui.ctx().animate_bool_with_time(Id::new("copied"), done, FAST);
        if icon_at(ui, b, if t > 0.5 { icon::CHECK } else { icon::COPY }, if done { "Copied" } else { "Copy command" }, if t > 0.5 { ACCENT } else { DIM }).clicked() {
            ui.ctx().copy_text(cmd);
            self.copied = Some(Instant::now());
        }
        if done {
            ui.ctx().request_repaint_after(Duration::from_millis(1700));
        }
    }

    fn activity(&mut self, ui: &mut Ui, area: Rect) {
        let mut x = area.left();
        for (name, on) in [("Activity", !self.flows), ("Flows", self.flows)] {
            let w = button_width(ui, name);
            let r = Rect::from_min_size(pos2(x, area.top()), vec2(w, BTN));
            let resp = ui.interact(r, Id::new(("tab", name)), Sense::click());
            resp.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, on, name));
            let t = ui.ctx().animate_bool_with_time(resp.id, on, FAST);
            let h = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), FAST);
            ui.painter().rect_filled(r, CornerRadius::same(ROUND), RAISED.gamma_multiply(t.max(h * 0.6)));
            put(ui, r.center(), Align2::CENTER_CENTER, name, 13.0, mix(DIM, INK, t.max(h)));
            ring(ui, &resp, ROUND);
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.flows = name == "Flows";
            }
            x += w + S4;
        }
        let list = Rect::from_min_max(pos2(area.left(), area.top() + BTN + S8), area.max);
        if self.flows {
            return self.flow_list(ui, list);
        }
        let s = self.sessions().into_iter().find(|s| text(s, "name") == self.session);
        let log = s.as_ref().and_then(|s| s["log"].as_array()).cloned().unwrap_or_default();
        if log.is_empty() {
            return empty(ui, list, icon::LIST_BULLETS, "Steps show up here");
        }
        child(ui, "log", list, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ScrollArea::vertical().id_salt(&self.session).auto_shrink(false).show_rows(ui, 48.0, log.len(), |ui, rows| {
                for i in rows {
                    let e = &log[log.len() - 1 - i];
                    let (r, resp) = ui.allocate_exact_size(vec2(list.width() - S4, 48.0), Sense::hover());
                    let h = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), FAST);
                    ui.painter().rect_filled(r, CornerRadius::same(ROUND), RAISED.gamma_multiply(h * 0.6));
                    let ok = e["ok"] == true;
                    let (g, c) = if ok { (icon::CHECK, FAINT) } else { (icon::WARNING, BAD) };
                    put(ui, pos2(r.left() + S16, r.top() + S16), Align2::CENTER_CENTER, g, 14.0, c);
                    let when = put(ui, pos2(r.right() - S8, r.top() + S16), Align2::RIGHT_CENTER, &clock(e["t"].as_u64().unwrap_or(0)), 12.0, FAINT);
                    let x = r.left() + S32;
                    let line = sentence(&e["step"]);
                    let a = fit(ui, &line, 13.0, INK, when.left() - x - S8, 1);
                    let note = text(e, "note");
                    let sub = if note.is_empty() { host(text(e, "url")) } else { note.to_owned() };
                    let c = if ok { FAINT } else { BAD };
                    let b = fit(ui, &sub, 12.0, c, r.right() - x - S8, 1);
                    let cut = a.elided || b.elided;
                    ui.painter().galley(pos2(x, r.top() + S8), a, INK);
                    ui.painter().galley(pos2(x, r.top() + 26.0), b, c);
                    if cut {
                        resp.on_hover_text(format!("{line}\n{sub}"));
                    }
                }
            });
        });
        ui.ctx().request_repaint_after(Duration::from_secs(60));
    }

    fn flow_list(&mut self, ui: &mut Ui, list: Rect) {
        let f: Vec<String> = self.state["flows"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_owned)).collect();
        if f.is_empty() {
            return empty(ui, list, icon::REPEAT, "Ask an agent to save its steps as a flow, then to run it again");
        }
        let mut gone = None;
        child(ui, "flows", list, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ScrollArea::vertical().id_salt("flows").auto_shrink(false).show_rows(ui, 40.0, f.len(), |ui, rows| {
                for n in &f[rows] {
                    let (r, _) = ui.allocate_exact_size(vec2(list.width() - S4, 40.0), Sense::hover());
                    put(ui, pos2(r.left() + S16, r.center().y), Align2::CENTER_CENTER, icon::REPEAT, 14.0, FAINT);
                    let g = fit(ui, n, 13.0, INK, r.width() - S32 - 40.0, 1);
                    ui.painter().galley(pos2(r.left() + S32, r.center().y - g.size().y / 2.0), g, INK);
                    let key = format!("flow {n}");
                    let sure = self.ending.as_ref().is_some_and(|(k, t)| *k == key && t.elapsed() < Duration::from_secs(3));
                    let b = Rect::from_center_size(pos2(r.right() - S16 - 4.0, r.center().y), Vec2::splat(BTN));
                    let (g, tip, c) = if sure { (icon::CHECK, "Click again to delete it", BAD) } else { (icon::TRASH, "Delete flow", FAINT) };
                    if icon_at(ui, b, g, tip, c).clicked() {
                        if sure {
                            gone = Some(n.clone());
                        } else {
                            self.ending = Some((key, Instant::now()));
                        }
                    }
                }
            });
        });
        if let Some(n) = gone {
            self.ending = None;
            self.send(&json!({"cmd": "forget_flow", "name": n}));
        }
    }

    fn settings_page(&mut self, ui: &mut Ui, area: Rect) {
        let mut set = config::Config::from(&self.state["settings"]);
        let before = set.clone();
        child(ui, "settings", area, |ui| {
            ScrollArea::vertical().id_salt("settings").auto_shrink(false).show(ui, |ui| {
                let w = (area.width() - 2.0 * S12 - S8).min(560.0);
                ui.horizontal_top(|ui| {
                    ui.add_space(((area.width() - w) / 2.0).max(S12));
                    ui.vertical(|ui| {
                        ui.set_width(w);
                        ui.spacing_mut().item_spacing.y = 0.0;
                        head(ui, "Ask me before");
                        for (k, name) in config::KINDS {
                            let on = set.ask.iter().any(|a| a == k);
                            if switch(ui, name, on) {
                                if on { set.ask.retain(|a| a != k) } else { set.ask.push(k.into()) }
                            }
                        }
                        head(ui, "Blocked sites");
                        site_list(ui, &mut set.block, &mut self.block, "Site to block", site_rule);
                        head(ui, "Allowed sites");
                        if set.allow.is_empty() {
                            note(ui, "Every site is allowed. Add one to allow only the sites listed here.");
                        }
                        site_list(ui, &mut set.allow, &mut self.allow, "Site to allow", site_rule);
                        head(ui, "Folders to upload from without asking");
                        site_list(ui, &mut set.files, &mut self.files, "Folder, such as C:\\Users\\me\\resumes", folder_rule);
                        if !set.always.is_empty() {
                            head(ui, "Always allowed without asking");
                            let mut drop_at = None;
                            for (i, (site, kind)) in set.always.iter().enumerate() {
                                let k = config::KINDS.iter().find(|x| x.0 == kind).map_or(kind.as_str(), |x| x.1);
                                if removable(ui, &format!("{site}: {}", k.to_lowercase())) {
                                    drop_at = Some(i);
                                }
                            }
                            if let Some(i) = drop_at {
                                set.always.remove(i);
                            }
                        }
                        head(ui, "Browser");
                        if switch(ui, "Block ads and trackers", set.block_ads) {
                            set.block_ads = !set.block_ads;
                        }
                        if set.block_ads != before.block_ads || ui.data(|d| d.get_temp::<bool>(Id::new("ads"))).unwrap_or(false) {
                            ui.data_mut(|d| d.insert_temp(Id::new("ads"), true));
                            note(ui, "This takes effect when Chrome next starts.");
                        }
                        head(ui, "Connect an agent");
                        let (r, _) = ui.allocate_exact_size(vec2(w, 40.0), Sense::hover());
                        self.command(ui, r);
                        ui.add_space(S32);
                    });
                });
            });
        });
        if set != before && self.send(&json!({"cmd": "settings", "settings": set.json()})) {
            self.state["settings"] = set.json();
        }
    }
}

fn head(ui: &mut Ui, t: &str) {
    ui.add_space(S24);
    ui.label(egui::RichText::new(t).size(15.0).color(INK));
    ui.add_space(S8);
}

fn note(ui: &mut Ui, t: &str) {
    ui.label(egui::RichText::new(t).size(13.0).color(DIM));
    ui.add_space(S8);
}

fn removable(ui: &mut Ui, t: &str) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
    let g = fit(ui, t, 13.0, INK, r.width() - BTN - S8, 1);
    ui.painter().galley(pos2(r.left(), r.center().y - g.size().y / 2.0), g, INK);
    icon_at(ui, Rect::from_center_size(pos2(r.right() - BTN / 2.0, r.center().y), Vec2::splat(BTN)), icon::X, "Remove", FAINT).clicked()
}

fn site_rule(draft: &str) -> Option<String> {
    let rule = safety::clean_rule(draft);
    (rule.contains('.') || rule == "localhost").then_some(rule)
}

fn folder_rule(draft: &str) -> Option<String> {
    let p = draft.trim().trim_matches('"');
    let local = p.as_bytes().get(1) == Some(&b':') && std::path::Path::new(p).is_absolute();
    (local && std::path::Path::new(p).is_dir()).then(|| p.to_owned())
}

fn site_list(ui: &mut Ui, list: &mut Vec<String>, draft: &mut String, hint: &str, rule: fn(&str) -> Option<String>) {
    let mut gone = None;
    for (i, s) in list.iter().enumerate() {
        ui.push_id((hint, i), |ui| {
            if removable(ui, s) {
                gone = Some(i);
            }
        });
    }
    if let Some(i) = gone {
        list.remove(i);
    }
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), BTN), Sense::hover());
    let bw = button_width(ui, "Add");
    let f = Rect::from_min_size(r.min, vec2(r.width() - bw - S8, BTN));
    let (resp, go) = field(ui, f, draft, hint);
    let rule = rule(draft);
    let b = Rect::from_min_size(pos2(f.right() + S8, f.top()), vec2(bw, BTN));
    if button_at(ui, b, "Add", Look::Soft, rule.is_some()).clicked() || go {
        let Some(rule) = rule else { return };
        if !list.contains(&rule) {
            list.push(rule);
        }
        draft.clear();
        resp.request_focus();
    }
}

fn waiting(s: &Value) -> bool {
    s["held"].as_str().is_some_and(|h| !h.starts_with("You "))
}

fn status(ui: &Ui, at: Pos2, s: &Value, asking: bool) {
    let p = ui.painter();
    if asking {
        p.circle_filled(at, 4.5, WARN);
    } else if s["busy"] == true {
        p.circle_filled(at, 4.5, ACCENT);
    } else if s["live"] == true {
        p.circle_stroke(at, 4.0, Stroke::new(1.5, ACCENT.gamma_multiply(0.7)));
    } else {
        p.circle_stroke(at, 4.0, Stroke::new(1.5, FAINT.gamma_multiply(0.6)));
    }
}

fn empty(ui: &Ui, area: Rect, glyph: &str, t: &str) {
    let g = {
        let mut j = LayoutJob::simple(t.into(), font(13.0), FAINT, (area.width() - 2.0 * S16).clamp(40.0, 260.0));
        j.halign = egui::Align::Center;
        ui.painter().layout_job(j)
    };
    let c = area.center() - vec2(0.0, g.size().y / 2.0);
    put(ui, c - vec2(0.0, S16), Align2::CENTER_CENTER, glyph, 24.0, FAINT);
    ui.painter().galley(c + vec2(0.0, S4), g, FAINT);
}

impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        FRAME.to_normalized_gamma_f32()
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.sync(&ctx);
        let (new, set, esc) = ctx.input_mut(|i| {
            (i.consume_key(egui::Modifiers::COMMAND, Key::T), i.consume_key(egui::Modifiers::COMMAND, Key::Comma), i.key_pressed(Key::Escape))
        });
        if new {
            self.adding = true;
            self.settings = false;
        }
        if set {
            self.settings = !self.settings;
        }
        if esc {
            self.settings = false;
            self.adding = false;
        }
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, FRAME);
        let narrow = full.width() < 760.0;
        let wide = full.width() >= 960.0;
        let left = if narrow { 56.0 } else { 232.0 };
        let side = Rect::from_min_size(full.min, vec2(left, full.height()));
        self.sidebar(ui, side, narrow);
        let main = Rect::from_min_max(pos2(side.right(), full.top() + S8), full.max - vec2(S8, S8));
        ui.painter().rect_filled(main, CornerRadius::same(12), PANEL);
        let inner = main.shrink(S16);
        if self.settings {
            self.settings_page(ui, inner);
        } else {
            let has = !self.adding && self.sessions().iter().any(|s| text(s, "name") == self.session);
            let t = ctx.animate_bool_with_time(Id::new("side"), self.side && has, FAST);
            let w = 300.0_f32;
            if wide {
                let c = Rect::from_min_max(inner.min, pos2(inner.right() - (w + S16) * t, inner.bottom()));
                self.center(ui, c, true);
                if t > 0.0 {
                    let a = Rect::from_min_max(pos2(c.right() + S16, inner.top()), inner.max);
                    child(ui, "side", a, |ui| self.activity(ui, Rect::from_min_size(a.min, vec2(w, a.height()))));
                }
            } else {
                let h = ((inner.height() * 0.42).max(120.0) + S16) * t;
                let c = Rect::from_min_max(inner.min, pos2(inner.right(), inner.bottom() - h));
                self.center(ui, c, false);
                if t > 0.98 {
                    self.activity(ui, Rect::from_min_max(pos2(inner.left(), c.bottom() + S16), inner.max));
                }
            }
        }
        if self.ending.as_ref().is_some_and(|e| e.1.elapsed() > Duration::from_secs(3)) {
            self.ending = None;
        } else if self.ending.is_some() {
            ctx.request_repaint_after(Duration::from_secs(3));
        }
        let show = self.error.as_ref().is_some_and(|e| e.1.elapsed() < Duration::from_secs(7));
        let t = ctx.animate_bool_with_time(Id::new("error"), show, FAST);
        if let Some((e, _)) = self.error.clone().filter(|_| t > 0.0) {
            let g = fit(ui, &e, 13.0, INK, (full.width() - 2.0 * S32).min(520.0), 3);
            let sz = g.size() + vec2(2.0 * S16, 2.0 * S12);
            let r = Rect::from_min_size(pos2(full.center().x - sz.x / 2.0, full.bottom() - S24 - sz.y), sz);
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::new("toast")));
            p.rect_filled(r, CornerRadius::same(ROUND), Color32::from_rgb(66, 38, 36).gamma_multiply(t));
            p.galley(r.min + vec2(S16, S12), g, INK);
            ctx.request_repaint_after(Duration::from_millis(500));
        }
        self.remember(&ctx);
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        if let Some(s) = self.link.lock().unwrap().out.take() {
            let _ = s.shutdown(std::net::Shutdown::Both);
        }
    }
}
