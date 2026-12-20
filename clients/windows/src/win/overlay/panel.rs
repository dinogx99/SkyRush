//! The settings window: who plans, the key and the model, and a few
//! switches. Drawn like the rest of the overlay; the two text fields are
//! Windows' own, in small windows of theirs that lie on it.

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{SetFocus, VK_ESCAPE, VK_RETURN, VK_TAB};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, w};

use super::draw::{ACCENT, BAD, Canvas, FAINT, GOOD, INK, ON_ACCENT, PAPER, Painter, Rgba, Text};
use super::{make, make_field};
use crate::overlay::settings::{PROVIDERS, Settings};
use crate::overlay::view::Rect;
use crate::overlay::words::Lang;
use crate::win::vault;

const WIDE: f32 = Panel::WIDE as f32;
const PAD: f32 = 20.0;
/// Room around the panel for its shadow.
const MARGIN: f32 = 12.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    Close,
    Provider(usize),
    Model(usize),
    KeyPage,
    Use,
    Mic,
    AskFirst,
    StartUp,
    SpeechThere,
    ThinkLong,
    Speaks(Speaks),
    ResetBar,
}

/// The language of the user's speech.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speaks {
    Any,
    English,
    Arabic,
}

/// What the window must do after a click.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    None,
    Closed,
    /// Keep the settings; nothing else depends on them now.
    Keep,
    /// The brain must start again with them.
    Restart,
    ResetBar,
    Open(&'static str),
}

pub struct Panel {
    pub hwnd: HWND,
    key: (HWND, HWND),
    model: (HWND, HWND),
    canvas: Option<Canvas>,
    zones: Vec<(Rect, Zone)>,
    /// The provider whose fields are shown, not used yet.
    shown: usize,
    note: Option<(String, bool)>,
    startup: bool,
    /// Windows holds a key for the provider shown.
    saved: bool,
    at: (f64, f64),
    pub open: bool,
}

enum Item {
    Text(Text, f32, f32, f32, Rgba),
    Fill(Rect, f32, Rgba),
    Line(Rect, f32, Rgba),
    Cross(f32, f32),
    Logo(f32, f32),
}

fn speaks(set: &Settings) -> Speaks {
    match (set.any_language, set.arabic) {
        (true, _) => Speaks::Any,
        (_, true) => Speaks::Arabic,
        _ => Speaks::English,
    }
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect {
        x: x as f64,
        y: y as f64,
        w: w as f64,
        h: h as f64,
    }
}

const FIELD: Rgba = (0.090, 0.129, 0.251, 1.0);
const LINE: Rgba = (1.0, 1.0, 1.0, 0.10);

/// Things to choose from, as many to a row as fit.
struct Chips<'a> {
    p: &'a Painter,
    s: f32,
    wide: f32,
    rtl: bool,
    /// The letters' size and how tall a chip is.
    size: f32,
    tall: f32,
}

impl Chips<'_> {
    /// `all`: the name, whether it is the one shown, whether it is in use.
    /// The height they take.
    fn put(
        &self,
        all: &[(String, bool, bool, Zone)],
        mut y: f32,
        items: &mut Vec<Item>,
        zones: &mut Vec<(Rect, Zone)>,
    ) -> Result<f32, String> {
        let (s, top, tall) = (self.s, y, self.tall * self.s);
        let (left, inner) = (PAD * s, self.wide - 2.0 * PAD * s);
        let side = (self.size - 1.5) * s;
        let mut x = left;
        for (name, on, used, zone) in all {
            let label = self.p.text(name, self.size * s, 600, inner, false)?;
            let w = label.w + 2.0 * side;
            if x + w > left + inner + 1.0 {
                x = left;
                y += tall + 6.0 * s;
            }
            let at = if self.rtl { self.wide - x - w } else { x };
            let r = rect(at, y, w, tall);
            items.push(Item::Fill(r, tall / 2.0, if *on { ACCENT } else { FIELD }));
            if *used && !*on {
                items.push(Item::Line(r, tall / 2.0, ACCENT));
            }
            let (lw, down) = (label.w + 1.0, y + (tall - label.h) / 2.0);
            let ink = if *on { ON_ACCENT } else { INK };
            items.push(Item::Text(label, at + side, down, lw, ink));
            zones.push((r, *zone));
            x += w + 6.0 * s;
        }
        Ok(y + tall - top)
    }
}

impl Panel {
    /// Its width, before scaling.
    pub const WIDE: f64 = 440.0;

    pub fn new(scale: f32, in_screenshots: bool) -> Result<Panel, String> {
        let ex = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
        let hwnd = make(ex, w!("SkyRush settings"), 1, 1)?;
        let (w, h) = (((WIDE - 2.0 * PAD - 20.0) * scale) as i32, (20.0 * scale) as i32);
        let key = make_field(scale, w, h, ES_PASSWORD)?;
        let model = make_field(scale, w, h, 0)?;
        // SAFETY: our own windows. They take the focus, unlike the bar.
        unsafe {
            for h in [hwnd, key.0, model.0] {
                SetWindowLongPtrW(h, GWLP_USERDATA, super::TAKES_FOCUS);
                if !in_screenshots {
                    let _ = SetWindowDisplayAffinity(h, WDA_EXCLUDEFROMCAPTURE);
                }
            }
        }
        Ok(Panel {
            hwnd,
            key,
            model,
            canvas: None,
            zones: Vec::new(),
            shown: 0,
            note: None,
            startup: false,
            saved: false,
            at: (0.0, 0.0),
            open: false,
        })
    }

    pub fn windows(&self) -> [HWND; 3] {
        [self.hwnd, self.key.0, self.model.0]
    }

    pub fn show(&mut self, p: &Painter, scale: f32, set: &Settings, lang: Lang, at: (f64, f64)) -> Result<(), String> {
        self.shown = set.chosen();
        self.note = None;
        self.startup = vault::starts_with_windows();
        self.at = at;
        self.open = true;
        self.fill_fields(set);
        self.draw(p, scale, set, lang)?;
        // SAFETY: our own window; the user asked for it.
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = SetForegroundWindow(self.hwnd);
        }
        Ok(())
    }

    pub fn close(&mut self) {
        self.open = false;
        // SAFETY: our own windows. A key that was typed and not used is gone.
        unsafe {
            let _ = SetWindowTextW(self.key.1, w!(""));
            for h in self.windows() {
                let _ = ShowWindow(h, SW_HIDE);
            }
        }
    }

    fn fill_fields(&mut self, set: &Settings) {
        self.saved = self.shown > 0 && vault::key(PROVIDERS[self.shown].id).is_some();
        // SAFETY: our own fields.
        unsafe {
            let _ = SetWindowTextW(self.key.1, w!(""));
            let _ = SetWindowTextW(self.model.1, &HSTRING::from(set.model(self.shown)));
        }
    }

    fn text_of(field: HWND) -> String {
        let mut buf = [0u16; 1024];
        // SAFETY: a valid buffer, our own field.
        let n = unsafe { GetWindowTextW(field, &mut buf) } as usize;
        let text = String::from_utf16_lossy(&buf[..n]).trim().to_string();
        buf.fill(0);
        text
    }

    /// A key pressed in one of the fields: what to do, or None when the field
    /// takes it.
    pub fn field_key(&mut self, on: HWND, vk: u16, set: &mut Settings, lang: Lang) -> Option<Change> {
        if on != self.key.1 && on != self.model.1 {
            return None;
        }
        match vk {
            v if v == VK_ESCAPE.0 => {
                self.close();
                Some(Change::Closed)
            }
            v if v == VK_RETURN.0 => Some(self.act(Zone::Use, set, lang)),
            v if v == VK_TAB.0 => {
                let next = if on == self.key.1 { self.model } else { self.key };
                // SAFETY: our own windows.
                unsafe {
                    let _ = SetForegroundWindow(next.0);
                    let _ = SetFocus(Some(next.1));
                }
                Some(Change::None)
            }
            _ => None,
        }
    }

    pub fn click(&mut self, x: f64, y: f64, set: &mut Settings, lang: Lang) -> Change {
        let hit = self.zones.iter().find(|(r, _)| r.holds(x, y)).map(|(_, z)| *z);
        hit.map_or(Change::None, |z| self.act(z, set, lang))
    }

    fn act(&mut self, zone: Zone, set: &mut Settings, lang: Lang) -> Change {
        self.note = None;
        match zone {
            Zone::Close => {
                self.close();
                Change::Closed
            }
            Zone::Provider(i) => {
                self.shown = i;
                self.fill_fields(set);
                if i == 0 && set.chosen() != 0 {
                    set.provider = PROVIDERS[0].id.into();
                    return Change::Restart;
                }
                Change::None
            }
            Zone::Model(i) => {
                let model = PROVIDERS[self.shown].models.get(i).copied().unwrap_or_default();
                // SAFETY: our own field.
                unsafe {
                    let _ = SetWindowTextW(self.model.1, &HSTRING::from(model));
                }
                // The company in use changes its model at once.
                if set.chosen() == self.shown && self.saved {
                    return self.act(Zone::Use, set, lang);
                }
                Change::None
            }
            Zone::KeyPage => Change::Open(PROVIDERS[self.shown].key_page),
            Zone::Use => {
                let p = &PROVIDERS[self.shown];
                if p.key_env.is_empty() {
                    return Change::None;
                }
                let key = Panel::text_of(self.key.1);
                if key.is_empty() && vault::key(p.id).is_none() {
                    self.note = Some((lang.key_first().into(), false));
                    return Change::None;
                }
                if !key.is_empty()
                    && let Err(e) = vault::keep_key(p.id, &key)
                {
                    self.note = Some((e, false));
                    return Change::None;
                }
                let model = Panel::text_of(self.model.1);
                if model.is_empty() || p.models.first() == Some(&model.as_str()) {
                    set.models.remove(p.id);
                } else {
                    set.models.insert(p.id.into(), model);
                }
                set.provider = p.id.into();
                self.fill_fields(set);
                self.note = Some((lang.in_use().into(), true));
                Change::Restart
            }
            Zone::Mic => {
                set.mic_at_start = !set.mic_at_start;
                Change::Keep
            }
            Zone::AskFirst => {
                set.ask_first = !set.ask_first;
                Change::Restart
            }
            Zone::StartUp => {
                match vault::start_with_windows(!self.startup) {
                    Ok(()) => self.startup = !self.startup,
                    Err(e) => self.note = Some((e, false)),
                }
                Change::None
            }
            Zone::SpeechThere => {
                set.speech_there = !set.speech_there;
                self.again(set)
            }
            Zone::ThinkLong => {
                set.think_long = !set.think_long;
                self.again(set)
            }
            Zone::Speaks(how) => {
                if how == speaks(set) {
                    return Change::None;
                }
                set.any_language = how == Speaks::Any;
                if how != Speaks::Any {
                    set.arabic = how == Speaks::Arabic;
                }
                Change::Restart
            }
            Zone::ResetBar => Change::ResetBar,
        }
    }

    /// The brain starts again only when the company shown is the one in use.
    fn again(&self, set: &Settings) -> Change {
        if set.chosen() == self.shown {
            Change::Restart
        } else {
            Change::Keep
        }
    }

    pub fn draw(&mut self, p: &Painter, s: f32, set: &Settings, lang: Lang) -> Result<(), String> {
        let fields = self.compose(p, s, set, lang)?;
        let m = MARGIN * s;
        let canvas = self.canvas.as_ref().unwrap();
        let (ax, ay) = (self.at.0 - canvas.w as f64 / 2.0, self.at.1 - m as f64);
        canvas.show(self.hwnd, ax.round() as i32, ay.round() as i32, 1.0)?;
        // SAFETY: our own windows, placed on the panel without taking the focus.
        unsafe {
            for h in [self.key.0, self.model.0] {
                match fields.iter().find(|f| f.0 == h) {
                    Some((_, x, y)) => {
                        let (x, y) = ((ax as f32 + m + x) as i32, (ay as f32 + m + y) as i32);
                        let _ = SetWindowPos(
                            h,
                            Some(HWND_TOPMOST),
                            x,
                            y,
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        );
                    }
                    None => {
                        let _ = ShowWindow(h, SW_HIDE);
                    }
                }
            }
        }
        Ok(())
    }

    /// Paint the panel on its canvas; where Windows' text fields lie on it.
    fn compose(&mut self, p: &Painter, s: f32, set: &Settings, lang: Lang) -> Result<Vec<(HWND, f32, f32)>, String> {
        let rtl = lang == Lang::Ar;
        let wide = WIDE * s;
        let (left, inner) = (PAD * s, wide - 2.0 * PAD * s);
        // Everything is placed from the left; Arabic mirrors it.
        let flip = |x: f32, w: f32| if rtl { wide - x - w } else { x };
        let mut items: Vec<Item> = Vec::new();
        let mut zones: Vec<(Rect, Zone)> = Vec::new();
        let mut y = 18.0 * s;
        let title_w = inner - 80.0 * s;
        let title = p.text(lang.settings(), 18.0 * s, 600, title_w, rtl)?;
        let title_h = title.h;
        items.push(Item::Logo(
            flip(left, 0.0) + if rtl { -14.0 * s } else { 14.0 * s },
            y + title_h / 2.0,
        ));
        items.push(Item::Text(title, flip(left + 38.0 * s, title_w), y, title_w, INK));
        let close = rect(flip(wide - left - 22.0 * s, 28.0 * s), y - 2.0 * s, 28.0 * s, 28.0 * s);
        items.push(Item::Cross(
            (close.x + close.w / 2.0) as f32,
            (close.y + close.h / 2.0) as f32,
        ));
        zones.push((close, Zone::Close));
        y += title_h + 16.0 * s;

        let head = p.text(lang.who_thinks(), 12.5 * s, 600, inner, rtl)?;
        let head_h = head.h;
        items.push(Item::Text(head, left, y, inner, FAINT));
        y += head_h + 8.0 * s;
        let mut chips = Chips {
            p,
            s,
            wide,
            rtl,
            size: 13.0,
            tall: 29.0,
        };
        let companies: Vec<_> = (PROVIDERS.iter().enumerate())
            .map(|(i, of)| {
                let name = if i == 0 { lang.this_computer() } else { of.name };
                (name.to_string(), i == self.shown, i == set.chosen(), Zone::Provider(i))
            })
            .collect();
        y += chips.put(&companies, y, &mut items, &mut zones)? + 10.0 * s;

        let hosted = self.shown > 0;
        let company = &PROVIDERS[self.shown];
        let about = if hosted {
            let voice = if set.speech_there && !company.speech.is_empty() {
                lang.voice_there()
            } else {
                lang.voice_here()
            };
            format!("{} {voice}", lang.hosted_note().replace("{name}", company.name))
        } else {
            lang.local_note().to_string()
        };
        let about = p.text(&about, 12.5 * s, 400, inner, rtl)?;
        let about_h = about.h;
        items.push(Item::Text(about, left, y, inner, FAINT));
        y += about_h + 10.0 * s;
        let mut fields = Vec::new();
        if hosted {
            let field_h = 34.0 * s;
            let key_label = format!(
                "{}: {}",
                lang.api_key(),
                if self.saved { lang.key_saved() } else { lang.paste_key() }
            );
            for (label, field) in [(key_label.as_str(), self.key.0), (lang.models_hint(), self.model.0)] {
                let t = p.text(label, 12.0 * s, 600, inner, rtl)?;
                let th = t.h;
                items.push(Item::Text(t, left, y, inner, FAINT));
                if field == self.key.0 {
                    let link = p.text(lang.get_key(), 12.0 * s, 600, inner, false)?;
                    let lx = flip(left + inner - link.w, link.w);
                    zones.push((
                        rect(lx - 4.0 * s, y - 4.0 * s, link.w + 8.0 * s, th + 8.0 * s),
                        Zone::KeyPage,
                    ));
                    let lw = link.w + 1.0;
                    items.push(Item::Text(link, lx, y, lw, ACCENT));
                }
                y += th + 5.0 * s;
                if field == self.model.0 {
                    let now = Panel::text_of(self.model.1);
                    let models: Vec<_> = (company.models.iter().enumerate())
                        .map(|(i, m)| {
                            let name = if i == 0 {
                                format!("{m} · {}", lang.quick_one())
                            } else {
                                m.to_string()
                            };
                            (name, now.eq_ignore_ascii_case(m), false, Zone::Model(i))
                        })
                        .collect();
                    (chips.size, chips.tall) = (12.0, 26.0);
                    y += chips.put(&models, y, &mut items, &mut zones)? + 7.0 * s;
                }
                let r = rect(left, y, inner, field_h);
                items.push(Item::Fill(r, 8.0 * s, FIELD));
                items.push(Item::Line(r, 8.0 * s, LINE));
                fields.push((field, left + 10.0 * s, y + (field_h - 20.0 * s) / 2.0));
                y += field_h + 10.0 * s;
            }
            let t = p.text(lang.use_this(), 13.5 * s, 600, inner, false)?;
            let (w, h) = (t.w + 32.0 * s, 34.0 * s);
            let r = rect(flip(left, w), y, w, h);
            items.push(Item::Fill(r, 8.0 * s, ACCENT));
            let (tw, down) = (t.w + 1.0, y + (h - t.h) / 2.0);
            items.push(Item::Text(t, flip(left, w) + 16.0 * s, down, tw, ON_ACCENT));
            zones.push((r, Zone::Use));
            y += h + 10.0 * s;
        }
        if let Some((note, good)) = &self.note {
            let t = p.text(note, 12.5 * s, 600, inner, rtl)?;
            let th = t.h;
            items.push(Item::Text(t, left, y, inner, if *good { GOOD } else { BAD }));
            y += th + 8.0 * s;
        }
        y += 6.0 * s;
        items.push(Item::Fill(rect(left, y, inner, s.max(1.0)), 0.0, LINE));
        y += 12.0 * s;

        let mut switches = vec![
            (lang.mic_at_start(), set.mic_at_start, Zone::Mic),
            (lang.ask_before(), set.ask_first, Zone::AskFirst),
            (lang.start_up(), self.startup, Zone::StartUp),
        ];
        if !company.speech.is_empty() {
            switches.insert(0, (lang.speech_there(), set.speech_there, Zone::SpeechThere));
        }
        if hosted {
            switches.insert(0, (lang.think_long(), set.think_long, Zone::ThinkLong));
        }
        for (label, on, zone) in switches {
            let (tw, th) = (38.0 * s, 22.0 * s);
            let room = inner - tw - 14.0 * s;
            let t = p.text(label, 14.0 * s, 400, room, rtl)?;
            let row = (t.h + 10.0 * s).max(31.0 * s);
            let down = y + (row - t.h) / 2.0;
            items.push(Item::Text(t, flip(left, room), down, room, INK));
            let r = rect(flip(left + inner - tw, tw), y + (row - th) / 2.0, tw, th);
            items.push(Item::Fill(r, th / 2.0, if on { GOOD } else { (1.0, 1.0, 1.0, 0.18) }));
            let knob = th - 6.0 * s;
            let kx = if on != rtl {
                r.x as f32 + tw - knob - 3.0 * s
            } else {
                r.x as f32 + 3.0 * s
            };
            items.push(Item::Fill(rect(kx, r.y as f32 + 3.0 * s, knob, knob), knob / 2.0, INK));
            zones.push((rect(left, y, inner, row), zone));
            y += row;
        }
        y += 6.0 * s;
        let t = p.text(lang.i_speak(), 14.0 * s, 400, inner, rtl)?;
        let th = t.h;
        items.push(Item::Text(t, flip(left, inner), y + (30.0 * s - th) / 2.0, inner, INK));
        let mut x = left + inner;
        let speaks = speaks(set);
        for (name, how) in [
            ("العربية", Speaks::Arabic),
            ("English", Speaks::English),
            (lang.automatic(), Speaks::Any),
        ] {
            let t = p.text(name, 13.0 * s, 600, inner, false)?;
            let w = t.w + 24.0 * s;
            x -= w;
            let r = rect(flip(x, w), y, w, 30.0 * s);
            let on = speaks == how;
            items.push(Item::Fill(r, 15.0 * s, if on { ACCENT } else { FIELD }));
            let ink = if on { ON_ACCENT } else { INK };
            let (lw, down) = (t.w + 1.0, y + (30.0 * s - t.h) / 2.0);
            items.push(Item::Text(t, flip(x, w) + 12.0 * s, down, lw, ink));
            zones.push((r, Zone::Speaks(how)));
            x -= 8.0 * s;
        }
        y += 30.0 * s + 14.0 * s;
        let t = p.text(lang.bar_back(), 12.5 * s, 600, inner, false)?;
        let (lw, lh) = (t.w, t.h);
        items.push(Item::Text(t, flip(left, lw), y, lw + 1.0, ACCENT));
        zones.push((
            rect(flip(left, lw) - 4.0 * s, y - 4.0 * s, lw + 8.0 * s, lh + 8.0 * s),
            Zone::ResetBar,
        ));
        y += lh + 18.0 * s;

        let m = MARGIN * s;
        let (cw, ch) = ((wide + 2.0 * m).ceil() as i32, (y + 2.0 * m).ceil() as i32);
        if self.canvas.as_ref().is_none_or(|c| (c.w, c.h) != (cw, ch)) {
            self.canvas = Some(Canvas::new(cw, ch)?);
        }
        let canvas = self.canvas.as_ref().unwrap();
        p.paint(canvas, |p| {
            for i in 1..=5 {
                let g = i as f32 * 2.0 * s;
                p.panel(
                    m - g,
                    m - g + 2.0 * s,
                    wide + 2.0 * g,
                    y + 2.0 * g,
                    16.0 * s + g,
                    (0.0, 0.0, 0.0, 0.06),
                );
            }
            p.panel(m, m, wide, y, 16.0 * s, (PAPER.0, PAPER.1, PAPER.2, 1.0));
            p.outline(m + 0.5 * s, m + 0.5 * s, wide - s, y - s, 15.5 * s, s, LINE);
            for item in &items {
                match item {
                    Item::Text(t, x, y, w, c) => p.write(t, m + x, m + y, *w, *c),
                    Item::Fill(r, round, c) => {
                        p.panel(m + r.x as f32, m + r.y as f32, r.w as f32, r.h as f32, *round, *c)
                    }
                    Item::Line(r, round, c) => {
                        p.outline(m + r.x as f32, m + r.y as f32, r.w as f32, r.h as f32, *round, s, *c)
                    }
                    Item::Logo(x, y) => p.logo(m + x, m + y, 30.0 * s, 1.0),
                    Item::Cross(x, y) => {
                        let (x, y, a) = (m + x, m + y, 5.0 * s);
                        p.line((x - a, y - a), (x + a, y + a), 1.8 * s, FAINT);
                        p.line((x + a, y - a), (x - a, y + a), 1.8 * s, FAINT);
                    }
                }
            }
        })?;
        for (r, _) in &mut zones {
            r.x += m as f64;
            r.y += m as f64;
        }
        self.zones = zones;
        Ok(fields.to_vec())
    }

    /// How tall the panel is with everything in it, before scaling.
    pub const TALL: f64 = 720.0;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every company fits a screen of 1080 lines at 125 %, in both languages,
    /// and nothing that can be clicked lies over something else. With
    /// SKYRUSH_LOOK=FOLDER the pictures are kept (raw BGRA).
    #[test]
    fn the_settings_fit_the_screen_for_every_company() {
        let s = 1.25;
        let p = Painter::new(s).unwrap();
        // No windows: only told apart.
        let (none, other) = (HWND::default(), HWND(1 as _));
        let mut panel = Panel {
            hwnd: none,
            key: (none, none),
            model: (other, other),
            canvas: None,
            zones: Vec::new(),
            shown: 0,
            note: None,
            startup: false,
            saved: false,
            at: (0.0, 0.0),
            open: true,
        };
        for (i, company) in PROVIDERS.iter().enumerate() {
            for lang in [Lang::En, Lang::Ar] {
                panel.shown = i;
                panel.compose(&p, s, &Settings::default(), lang).unwrap();
                let canvas = panel.canvas.as_ref().unwrap();
                assert!(canvas.h <= 1032, "{}: {} lines", company.id, canvas.h);
                for (n, (a, za)) in panel.zones.iter().enumerate() {
                    for (b, zb) in &panel.zones[n + 1..] {
                        let apart = a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y;
                        assert!(apart, "{}: {za:?} lies over {zb:?}", company.id);
                    }
                }
                if let Some(folder) = std::env::var_os("SKYRUSH_LOOK") {
                    let name = format!("panel-{}-{lang:?}-{}x{}.bgra", company.id, canvas.w, canvas.h);
                    std::fs::write(std::path::Path::new(&folder).join(name), canvas.pixels()).unwrap();
                }
            }
        }
    }
}
