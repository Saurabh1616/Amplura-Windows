//! What the panel shows. Laid out from top to bottom on every draw; returns how tall it came out.

use super::app::*;
use super::gfx::*;
use super::updater::UpdateState;
use amplura::buds::{Battery, Change, Level, Noise, Side, State, Switch};
use amplura::settings::*;

pub const SMALL: f32 = 256.0;
pub const BIG: f32 = 660.0;
const PAD: f32 = 14.0;
const ROW: f32 = 36.0;

pub fn draw(p: &mut Painter, a: &App) -> f32 {
    match &a.page {
        Page::Settings(tab) => settings(p, a, *tab),
        Page::Headphones(who) => headphones(p, a, who),
        Page::Main if a.settings.big => big(p, a),
        Page::Main => small(p, a),
    }
}
pub fn width(a: &App) -> f32 {
    if a.settings.big || a.page != Page::Main { BIG } else { SMALL }
}

fn who_out(a: &App) -> Option<Who> {
    a.playing_on().map(Who::Output)
}

// MARK: Parts both panels have

fn header(p: &mut Painter, a: &App, w: f32) -> f32 {
    let s = a.buds.state();
    let level = s.and_then(|s| s.lowest());
    let (x, y) = (PAD + 15.0, 29.0);
    match level {
        Some(l) => p.ring(x, y, 13.5, l as f32 / 100.0, if l <= 20 { rgba(0xFF5A5F, 1.0) } else { p.t.accent }, 3.0),
        None => p.round(rect(x - 15.0, y - 15.0, 30.0, 30.0), 15.0, Color { a: 0.28, ..p.t.accent }),
    }
    let (title, below, icon) = match (&a.buds.current, a.playing_on()) {
        (Some(b), _) => {
            let mut parts: Vec<String> = level.map(|l| format!("{l}%")).into_iter().collect();
            if let Some(m) = s.and_then(|s| s.mode) {
                parts.push(m.title().into());
                if let Some(l) = s.and_then(|s| s.level).filter(|_| m == Noise::Anc) {
                    parts.push(l.title().into());
                }
            }
            let state = a.buds.busy.map(String::from).unwrap_or_else(|| if parts.is_empty() { "Connected".into() } else { parts.join(" \u{B7} ") });
            (b.name.clone(), state, "earbuds")
        }
        (None, Some(o)) => {
            let (v, m) = a.volume();
            (a.title(&o), if m { "Muted".into() } else { format!("{:.0}%", v * 100.0) }, a.icon(&o))
        }
        _ => ("Amplura".into(), "No output".into(), "mute"),
    };
    p.icon(icon, x, y, 15.0, p.t.text);
    let mut end = w - PAD - 12.0;
    let step = if a.settings.big { 30.0 } else { 28.0 };
    p.round_button("min", end, y, false, Act::Minimize, "Minimize");
    end -= step;
    p.round_button(if a.settings.big { "shrink" } else { "grow" }, end, y, false, Act::Big, if a.settings.big { "Smaller" } else { "Bigger" });
    if a.settings.big {
        end -= step;
        p.round_button("pin", end, y, a.pinned, Act::Pin, "Keep it open");
    }
    end -= step;
    p.round_button("more", end, y, false, Act::Menu(Menu::More), "More");
    if a.buds.pairs.iter().filter(|p| p.connected && p.ears).count() > 1 {
        p.hit(rect(PAD, 14.0, 30.0, 30.0), Act::Menu(Menu::Pairs), "Other earbuds");
    }
    p.text(&title, rect(PAD + 40.0, 13.0, end - 15.0 - PAD - 40.0, 18.0), Font::Head, p.t.text, Align::Left);
    p.text(&below, rect(PAD + 40.0, 30.0, end - 15.0 - PAD - 40.0, 15.0), Font::Small, p.t.dim, Align::Left);
    54.0
}

fn noise(p: &mut Painter, s: &State, a: &App, x: f32, y: &mut f32, w: f32, small: bool) {
    let Some(d) = &a.buds.driver else { return };
    let modes = d.noise_modes();
    if let Some(mode) = s.mode.filter(|_| !modes.is_empty()) {
        let items: Vec<_> = modes
            .iter()
            .map(|m| {
                let icon = match m {
                    Noise::Off => "off",
                    Noise::Transparency => "ear",
                    Noise::Anc => "anc",
                };
                (m.title(), Some(icon), *m == mode, Act::Buds(Change::Noise(*m, None)))
            })
            .collect();
        p.choices(&items, rect(x, *y, w, 28.0), Font::Text);
        *y += ROW;
        let levels = d.levels();
        if mode == Noise::Anc && levels.len() > 1 {
            let items: Vec<_> = levels.iter().map(|l: &Level| (l.title(), None, s.level == Some(*l), Act::Buds(Change::Noise(Noise::Anc, Some(*l))))).collect();
            p.choices(&items, rect(x, *y, w, 28.0), if small { Font::Small } else { Font::Text });
            *y += ROW;
        }
    }
    let parts: Vec<(&'static str, Battery)> = if let Some(b) = s.single {
        [("headphones", Some(b)), ("case", s.case)].into_iter().filter_map(|(i, b)| Some((i, b?))).collect()
    } else {
        [("bud", s.left), ("case", s.case), ("bud", s.right)].into_iter().filter_map(|(i, b)| Some((i, b?))).collect()
    };
    if !parts.is_empty() {
        let each = (w - 8.0 * (parts.len() - 1) as f32) / parts.len() as f32;
        for (i, (icon, b)) in parts.into_iter().enumerate() {
            let r = rect(x + i as f32 * (each + 8.0), *y, each, 25.0);
            p.round(r, 12.5, p.t.fill);
            let text = format!("{}%{}", b.level, if b.charging { " +" } else { "" });
            let tw = p.g.width(&text, Font::Text);
            let start = r.x + (each - tw - 18.0) / 2.0;
            p.icon(icon, start + 6.0, r.y + 12.5, 14.0, p.t.dim);
            p.text(&text, rect(start + 18.0, r.y, tw + 4.0, 25.0), Font::Text, if b.level <= 20 && !b.charging { p.t.warm } else { p.t.text }, Align::Left);
        }
        *y += 33.0;
    }
}

// MARK: The small panel

fn small(p: &mut Painter, a: &App) -> f32 {
    let w = SMALL;
    let y = header(p, a, w);
    let mut y = p.card(w, y, |p, y| outputs(p, a, y)) + 8.0;
    if let Some(s) = a.buds.state() {
        y = p.card(w, y, |p, mut y| {
            y += 4.0;
            noise(p, s, a, PAD, &mut y, w - PAD * 2.0, true);
            y - 4.0
        }) + 8.0;
    }
    if a.recorder.is_some() {
        record_button(p, a, rect(PAD, y, w - PAD * 2.0, 26.0));
        y += 34.0;
    }
    y
}

fn outputs(p: &mut Painter, a: &App, mut y: f32) -> f32 {
    let w = SMALL;
    let (v, muted) = a.volume();
    let speaker = rect(PAD + 2.0, y, 28.0, 28.0);
    p.icon(if muted { "mute" } else { "speaker" }, PAD + 15.0, y + 14.0, 17.0, p.t.dim);
    p.hit(speaker, Act::MuteOutput, "Mute");
    let playing = a.playing_on();
    p.slider(PAD + 40.0, y + 14.0, 150.0, v, Slide::Output, !muted);
    if let Some(o) = who_out(a) {
        p.round_button("boost", w - PAD - 12.0, y + 14.0, a.get(&o).boost, Act::Set(o, |s| s.boost = !s.boost), "Boost");
    }
    y += 32.0;
    for id in a.choices() {
        let on = playing.as_ref() == Some(&id);
        let r = rect(PAD, y, w - PAD * 2.0, 31.0);
        if r.has(p.mouse) {
            p.round(r, 10.0, p.t.fill);
        }
        p.round(rect(PAD + 3.0, y + 3.5, 24.0, 24.0), 12.0, if on { p.t.accent } else { p.t.fill });
        p.icon(a.icon(&id), PAD + 15.0, y + 15.5, 14.0, if on { p.t.knob } else { p.t.dim });
        let pair = a.pair_of(&id);
        let busy = a.buds.busy.filter(|_| pair.is_some() && a.buds.released == pair);
        p.text(busy.unwrap_or(&a.title(&id)), rect(PAD + 40.0, y, r.w - 70.0, 31.0), Font::Text, p.t.text, Align::Left);
        p.hit(r, Act::Output(id), "");
        if let Some(address) = pair.filter(|_| r.has(p.mouse)) {
            p.round_button("x", r.x + r.w - 15.0, y + 15.5, false, Act::Move(address, false), "Disconnect");
        }
        y += 32.0;
    }
    y
}

// MARK: The big panel

const X: f32 = PAD;
const SLIDER: f32 = X + 190.0;
const DEVICE: f32 = X + 412.0;
const END: f32 = BIG - PAD;

fn heading(p: &mut Painter, title: &str, y: f32) {
    p.text(title, rect(X, y, 180.0, 28.0), Font::Head, p.t.text, Align::Left);
}

fn percent(p: &mut Painter, level: f64, y: f32) {
    p.text(&format!("{:.0}%", level * 100.0), rect(X + 320.0, y, 47.0, ROW), Font::Text, if level > 1.004 { p.t.warm } else { p.t.dim }, Align::Right);
}

fn big(p: &mut Painter, a: &App) -> f32 {
    let mut y = header(p, a, BIG);
    heading(p, "System", y);
    for (t, x, w, al) in [("Volume", SLIDER, 100.0, Align::Left), ("Boost", X + 360.0, 60.0, Align::Mid), ("Plays on", DEVICE + 2.0, 120.0, Align::Left), ("Effects", END - 60.0, 60.0, Align::Right)] {
        p.text(t, rect(x, y, w, 28.0), Font::Small, p.t.dim, al);
    }
    y = p.card(BIG, y + 29.0, |p, y| system(p, a, y)) + 8.0;

    heading(p, "Applications", y);
    let list = p.picker_width("Edit List");
    p.picker("Edit List", Some("list"), rect(END - list, y + 1.0, list, 26.0), false, Act::Menu(Menu::List));
    y = p.card(BIG, y + 32.0, |p, y| applications(p, a, y)) + 8.0;
    if a.buds.state().is_some() {
        y = p.card(BIG, y, |p, y| earbuds(p, a, y)) + 8.0;
    }
    let configs = p.picker_width("Quick Configs");
    p.picker("Quick Configs", Some("config"), rect(X, y, configs, 26.0), false, Act::Menu(Menu::Configs));
    record_button(p, a, rect(END - 110.0, y, 110.0, 26.0));
    y + 26.0 + 10.0
}

fn system(p: &mut Painter, a: &App, mut y: f32) -> f32 {
    if let Some(w) = who_out(a) {
        let Who::Output(id) = &w else { unreachable!() };
        let (v, muted) = a.volume();
        let s = a.get(&w);
        p.meter(X, y + 18.0, 20.0, if muted { 0.0 } else { a.output_peak });
        p.icon(a.icon(id), X + 15.0, y + 18.0, 17.0, p.t.dim);
        p.text("Output", rect(X + 40.0, y, 120.0, ROW), Font::Text, p.t.text, Align::Left);
        p.icon(if muted { "mute" } else { "speaker" }, X + 174.0, y + 18.0, 16.0, p.t.dim);
        p.hit(rect(X + 162.0, y + 5.0, 25.0, 26.0), Act::MuteOutput, "Mute");
        p.slider(SLIDER, y + 18.0, 130.0, v, Slide::Output, !muted);
        percent(p, v as f64, y);
        p.round_button("boost", X + 390.0, y + 18.0, s.boost, Act::Set(w.clone(), |s| s.boost = !s.boost), "Boost");
        p.picker(&a.title(id), Some(a.icon(id)), rect(DEVICE, y + 5.0, 186.0, 26.0), false, Act::Menu(Menu::Output));
        let open = a.open.as_ref() == Some(&w);
        p.round_button(if open { "down" } else { "right" }, END - 12.0, y + 18.0, open || s.has_effects(), Act::Expand(w.clone()), "Effects on everything");
        y += ROW;
        if open {
            y = effects(p, a, &w, y);
        }
    } else {
        p.text("No output is connected", rect(X + 40.0, y, 300.0, ROW), Font::Text, p.t.dim, Align::Left);
        y += ROW;
    }
    if let Some(id) = &a.input {
        let (v, muted) = a.input_volume();
        let used = a.recording_apps.first().map(|k| format!("Used by {}", a.name_of(&Who::App(k.clone())))).unwrap_or_default();
        p.icon("mic", X + 15.0, y + 18.0, 17.0, if used.is_empty() { p.t.dim } else { p.t.warm });
        p.label("Microphone", &used, rect(X + 40.0, y, 122.0, ROW), p.t.text);
        p.icon(if muted { "off" } else { "mic" }, X + 174.0, y + 18.0, 15.0, p.t.dim);
        p.hit(rect(X + 162.0, y + 5.0, 25.0, 26.0), Act::MuteInput, "Mute the microphone");
        p.slider(SLIDER, y + 18.0, 130.0, v, Slide::Input, !muted);
        percent(p, v as f64, y);
        p.picker(&a.title(id), Some("mic"), rect(DEVICE, y + 5.0, 186.0, 26.0), false, Act::Menu(Menu::Input));
        y += ROW;
    }
    {
        let s = a.settings.app(SYSTEM);
        p.icon("bell", X + 15.0, y + 18.0, 17.0, p.t.dim);
        p.label("Alerts", "", rect(X + 40.0, y, 122.0, ROW), p.t.text);
        p.icon(if s.muted { "mute" } else { "speaker" }, X + 174.0, y + 18.0, 16.0, p.t.dim);
        p.hit(rect(X + 162.0, y + 5.0, 25.0, 26.0), Act::Set(Who::App(SYSTEM.into()), |s| s.muted = !s.muted), "Mute");
        p.slider(SLIDER, y + 18.0, 130.0, s.volume as f32, Slide::App(SYSTEM.into()), !s.muted);
        percent(p, s.volume, y);
        p.text("Windows\u{2019} own sounds", rect(DEVICE + 2.0, y, 186.0, ROW), Font::Text, p.t.faint, Align::Left);
        y += ROW;
    }
    if let Some(w) = who_out(a) {
        y = room_row(p, a, &w, y);
    }
    y
}

fn applications(p: &mut Painter, a: &App, mut y: f32) -> f32 {
    let shown: Vec<&Row> = a.rows.iter().filter(|r| !a.settings.hidden.contains(&r.key)).collect();
    if shown.is_empty() {
        p.text("Apps show up here when they play something", rect(X + 40.0, y, 400.0, ROW), Font::Text, p.t.dim, Align::Left);
        y += ROW;
    }
    for r in shown {
        y = app_row(p, a, r, y);
    }
    if let Some(problem) = a.problem().filter(|_| a.needs_engine()) {
        p.icon("warn", X + 15.0, y + 14.0, 16.0, p.t.warm);
        p.text(problem, rect(X + 40.0, y, END - X - 40.0, 28.0), Font::Small, p.t.warm, Align::Left);
        p.hit(rect(X, y, END - X, 28.0), Act::Page(Page::Settings(Tab::Outputs)), "");
        y += 30.0;
    }
    y
}

fn record_button(p: &mut Painter, a: &App, r: Rect) {
    match &a.recorder {
        Some(rec) => {
            let t = rec.started.elapsed().as_secs();
            p.button(&format!("Stop  {}:{:02}", t / 60, t % 60), Some("stop"), r, Act::StopRecording);
        }
        None => p.button("Record", Some("record"), r, Act::Menu(Menu::Record)),
    }
}

fn app_row(p: &mut Painter, a: &App, r: &Row, mut y: f32) -> f32 {
    let w = Who::App(r.key.clone());
    let s = a.get(&w);
    let timed = a.mutes.get(&r.key).map(|u| u.saturating_sub(now()).div_ceil(60_000));
    let muted = s.muted || timed.is_some();
    p.meter(X, y + 18.0, 20.0, if muted { 0.0 } else { r.peak });
    let opacity = if r.playing { 1.0 } else { 0.5 };
    if !p.picture(&r.path, rect(X + 5.0, y + 8.0, 20.0, 20.0), opacity) {
        p.icon("app", X + 15.0, y + 18.0, 17.0, p.t.dim);
    }
    let below = match (&r.note, timed) {
        (Some(n), _) => n.clone(),
        (_, Some(m)) => format!("Muted, {m} min left"),
        _ if s.route.as_ref().is_some_and(|r| !a.is_there(r)) => "On the PC\u{2019}s output".into(),
        _ if s.leave_alone => "Left alone".into(),
        _ if s.bypass => "Effects paused".into(),
        _ => String::new(),
    };
    p.label(&r.name, &below, rect(X + 40.0, y, 122.0, ROW), if r.playing { p.t.text } else { p.t.dim });
    p.icon(if muted { "mute" } else { "speaker" }, X + 174.0, y + 18.0, 16.0, p.t.dim);
    let unmute = if timed.is_some() { Act::MuteFor(r.key.clone(), 0) } else { Act::Set(w.clone(), |s| s.muted = !s.muted) };
    p.hit(rect(X + 162.0, y + 5.0, 25.0, 26.0), unmute, "Mute");
    p.slider(SLIDER, y + 18.0, 130.0, s.volume as f32, Slide::App(r.key.clone()), !muted);
    percent(p, s.level(), y);
    p.hit(rect(X + 326.0, y + 5.0, 42.0, 26.0), Act::Set(w.clone(), |_| {}), "Double-click for 100%");
    p.double(Act::Set(w.clone(), |s| (s.volume, s.times) = (1.0, 1)));
    p.round_button("boost", X + 390.0, y + 18.0, s.boost, Act::Set(w.clone(), |s| s.boost = !s.boost), "Boost");
    let (name, icon) = match &s.route {
        Some(id) => (a.title(id), a.icon(id)),
        None => ("Same as the PC".into(), "follow"),
    };
    let gone = s.route.as_ref().is_some_and(|r| !a.is_there(r));
    p.picker(&name, Some(icon), rect(DEVICE, y + 5.0, 186.0, 26.0), gone, Act::Menu(Menu::Route(r.key.clone())));
    let open = a.open.as_ref() == Some(&w);
    p.round_button(if open { "down" } else { "right" }, END - 12.0, y + 18.0, open || s.has_effects(), Act::Expand(w.clone()), "Effects");
    y += ROW;
    if open { effects(p, a, &w, y) } else { y }
}

fn room_row(p: &mut Painter, a: &App, w: &Who, y: f32) -> f32 {
    let s = a.get(w).spatial.unwrap_or(Spatial { on: false, ..Default::default() });
    p.icon("cube", X + 15.0, y + 18.0, 17.0, p.t.dim);
    let below = format!("{} \u{B7} {}", ["Natural", "Light"][s.mode.min(1)], ["No room", "Room", "Hall"][s.room.min(2)]);
    p.label("3D Sound", &below, rect(X + 40.0, y, 122.0, ROW), p.t.text);
    p.icon("person", X + 174.0, y + 18.0, 16.0, p.t.dim);
    p.slider(SLIDER, y + 18.0, 130.0, s.amount as f32, Slide::Spatial(w.clone()), s.on);
    percent(p, s.amount, y);
    p.round_button("cube", X + 390.0, y + 18.0, s.on, toggle_room(w), "3D Sound");
    p.text("Speakers around you", rect(DEVICE, y, 186.0, ROW), Font::Text, p.t.dim, Align::Left);
    y + ROW
}
/// Choosing something in 3D Sound switches it on.
fn room_on(s: &mut SourceSettings) -> &mut Spatial {
    let r = s.spatial.get_or_insert_with(Default::default);
    r.on = true;
    r
}
fn toggle_room(w: &Who) -> Act {
    Act::Set(w.clone(), |s| match &mut s.spatial {
        Some(r) => r.on = !r.on,
        None => s.spatial = Some(Default::default()),
    })
}

fn effects(p: &mut Painter, a: &App, w: &Who, y: f32) -> f32 {
    let s = a.get(w);
    // The card goes behind what's drawn later, so its height is worked out first.
    let extra = [s.even.is_some(), s.width.is_some(), s.balance.is_some(), s.crossfeed.is_some(), s.headphones.is_some(), s.full_sound];
    let bands = a.bands.as_ref() == Some(w);
    let room = s.spatial.as_ref().is_some_and(|r| r.on);
    let h = 16.0 + 34.0 * (3 + extra.iter().filter(|e| **e).count() + room as usize) as f32 + if bands { 158.0 } else { 0.0 } + 34.0;
    p.round(rect(X - 4.0, y, END - X + 8.0, h), 10.0, p.t.fill);
    let mut y = y + 8.0;
    let lit = !s.bypass;
    let ink = if lit { p.t.text } else { p.t.dim };
    let label = |p: &mut Painter, t: &str, b: &str, y: f32| p.label(t, b, rect(X + 40.0, y, 330.0, 34.0), ink);

    p.toggle(X, y + 17.0, s.times > 1, Act::Set(w.clone(), |s| s.times = if s.times > 1 { 1 } else { 2 }), "Extra loud");
    label(p, "Extra loud", if matches!(w, Who::App(_)) { "For an app that plays too quietly" } else { "For an output that plays too quietly" }, y);
    let times: Vec<_> = ["1\u{D7}", "2\u{D7}", "3\u{D7}", "4\u{D7}"]
        .iter()
        .enumerate()
        .map(|(i, t)| (*t, None, s.times as usize == i + 1, Act::SetTo(w.clone(), (i + 1) as f64, |s, v| s.times = v as u8)))
        .collect();
    p.choices(&times, rect(END - 200.0, y + 4.0, 200.0, 26.0), Font::Text);
    y += 34.0;

    p.toggle(X, y + 17.0, s.equalizer.on, Act::Set(w.clone(), |s| s.equalizer.on = !s.equalizer.on), "Equalizer");
    label(p, "Equalizer", "", y);
    p.picker(s.equalizer.preset.as_deref().unwrap_or("Custom"), Some("sliders"), rect(END - 200.0, y + 4.0, 168.0, 26.0), !s.equalizer.on, Act::Menu(Menu::Presets(w.clone())));
    p.round_button("pencil", END - 12.0, y + 17.0, bands, Act::ShowBands(Some(w.clone())), "Bands");
    y += 34.0;
    if bands {
        let step = (END - X - 60.0) / 10.0;
        for (i, g) in s.equalizer.gains.iter().enumerate() {
            let x = X + 40.0 + step * (i as f32 + 0.5);
            p.text(&if *g == 0.0 { "0".into() } else { format!("{g:+}") }, rect(x - 25.0, y, 50.0, 16.0), Font::Small, p.t.dim, Align::Mid);
            p.band(x, y + 18.0, 112.0, ((g + 12.0) / 24.0) as f32, Slide::Band(w.clone(), i), s.equalizer.on);
            p.double(Act::SetTo(w.clone(), i as f64, |s, i| {
                s.equalizer.gains[i as usize] = 0.0;
                s.equalizer.preset = None;
            }));
            let hz = BANDS[i];
            p.text(&if hz >= 1000.0 { format!("{}k", hz / 1000.0) } else { format!("{hz}") }, rect(x - 25.0, y + 132.0, 50.0, 16.0), Font::Small, p.t.dim, Align::Mid);
        }
        y += 158.0;
    }

    p.toggle(X, y + 17.0, room, toggle_room(w), "3D Sound");
    label(p, "3D Sound", "Speakers around you, in your headphones", y);
    let r = s.spatial.clone().unwrap_or_default();
    let rooms: Vec<_> = ["No Room", "Room", "Hall"]
        .iter()
        .enumerate()
        .map(|(i, t)| (*t, None, r.room == i, Act::SetTo(w.clone(), i as f64, |s, v| room_on(s).room = v as usize)))
        .collect();
    p.choices(&rooms, rect(END - 200.0, y + 4.0, 200.0, 26.0), Font::Text);
    y += 34.0;
    if room {
        let kinds: Vec<_> = ["Natural", "Light"]
            .iter()
            .enumerate()
            .map(|(i, t)| (*t, None, r.mode == i, Act::SetTo(w.clone(), i as f64, |s, v| room_on(s).mode = v as usize)))
            .collect();
        p.choices(&kinds, rect(X + 40.0, y + 4.0, 140.0, 26.0), Font::Text);
        p.text(&format!("Bass {:+} dB", r.bass), rect(END - 290.0, y, 84.0, 34.0), Font::Small, p.t.dim, Align::Right);
        p.slider(END - 196.0, y + 17.0, 196.0, ((r.bass + 12.0) / 24.0) as f32, Slide::Bass3D(w.clone()), true);
        y += 34.0;
    }

    let remove = |p: &mut Painter, icon, t: &str, b: &str, y: f32, f: fn(&mut SourceSettings)| {
        p.icon(icon, X + 17.0, y + 17.0, 16.0, p.t.dim);
        p.label(t, b, rect(X + 40.0, y, 330.0, 34.0), ink);
        p.round_button("x", END - 12.0, y + 17.0, false, Act::Set(w.clone(), f), "Remove");
    };
    if let Some(e) = s.even {
        remove(p, "bass", "Even volume", "Softens loud parts, lifts quiet ones", y, |s| s.even = None);
        let items: Vec<_> = ["Gentle", "Strong"].iter().enumerate().map(|(i, t)| (*t, None, e as usize == i + 1, Act::SetTo(w.clone(), (i + 1) as f64, |s, v| s.even = Some(v as u8)))).collect();
        p.choices(&items, rect(END - 200.0, y + 4.0, 168.0, 26.0), Font::Text);
        y += 34.0;
    }
    if let Some(v) = s.width {
        remove(p, "grow", "Stereo width", &if v < 0.01 { "Mono".into() } else { format!("{:.0}%", v * 100.0) }, y, |s| s.width = None);
        p.slider(END - 200.0, y + 17.0, 168.0, (v / 2.0) as f32, Slide::Width(w.clone()), lit);
        y += 34.0;
    }
    if let Some(b) = s.balance {
        let t = if b == 0.0 { "Both sides the same".into() } else { format!("{:.0}% to the {}", b.abs() * 100.0, if b < 0.0 { "left" } else { "right" }) };
        remove(p, "speakers", "Balance", &t, y, |s| s.balance = None);
        p.slider(END - 200.0, y + 17.0, 168.0, ((b + 1.0) / 2.0) as f32, Slide::Balance(w.clone()), lit);
        y += 34.0;
    }
    if let Some(c) = s.crossfeed {
        remove(p, "headphones", "Crossfeed", "Each ear hears a little of the other side", y, |s| s.crossfeed = None);
        let items: Vec<_> = ["Low", "Medium", "High"].iter().enumerate().map(|(i, t)| (*t, None, c as usize == i + 1, Act::SetTo(w.clone(), (i + 1) as f64, |s, v| s.crossfeed = Some(v as u8)))).collect();
        p.choices(&items, rect(END - 200.0, y + 4.0, 168.0, 26.0), Font::Text);
        y += 34.0;
    }
    if let Some(h) = &s.headphones {
        remove(p, "headphones", "Headphone EQ", "Evens out how your headphones sound", y, |s| s.headphones = None);
        p.picker(&h.name, None, rect(END - 200.0, y + 4.0, 168.0, 26.0), false, Act::Page(Page::Headphones(w.clone())));
        y += 34.0;
    }
    if s.full_sound {
        remove(p, "bass", "Full sound", "More bass the lower the volume", y, |s| s.full_sound = false);
        y += 34.0;
    }

    let (add, options, mute) = (p.picker_width("Add Effect"), p.picker_width("Options"), p.picker_width("Mute For"));
    p.picker("Add Effect", Some("plus"), rect(X + 40.0, y + 4.0, add, 26.0), false, Act::Menu(Menu::Effects(w.clone())));
    p.picker("Options", Some("gear"), rect(END - options, y + 4.0, options, 26.0), false, Act::Menu(Menu::Options(w.clone())));
    if let Who::App(k) = w {
        p.picker("Mute For", Some("timer"), rect(END - options - mute - 8.0, y + 4.0, mute, 26.0), false, Act::Menu(Menu::MuteFor(k.clone())));
    }
    if let Some((Field::Preset(f), text)) = &a.typing {
        if f == w {
            field(p, text, "Name of the preset", rect(X + 180.0, y + 4.0, 190.0, 26.0));
        }
    }
    y + 34.0 + 8.0
}

fn field(p: &mut Painter, text: &str, hint: &str, r: Rect) {
    p.round(r, 8.0, p.t.fill);
    p.outline(r, 8.0, p.t.accent, 1.5);
    let (t, c) = if text.is_empty() { (hint.to_string(), p.t.faint) } else { (text.to_string(), p.t.text) };
    // A long text shows its end, where it's typed.
    let w = p.g.width(&t, Font::Text);
    let inside = rect(r.x + 10.0, r.y, r.w - 20.0, r.h);
    p.text(&t, inside, Font::Text, c, if w > inside.w { Align::Right } else { Align::Left });
    let at = if text.is_empty() { 0.0 } else { w.min(inside.w) };
    p.round(rect(inside.x + at + 1.0, r.y + 6.0, 1.5, r.h - 12.0), 0.5, p.t.accent);
}

fn earbuds(p: &mut Painter, a: &App, y: f32) -> f32 {
    let (Some(s), Some(d), Some(pair)) = (a.buds.state(), &a.buds.driver, &a.buds.current) else { return y };
    let half = (END - X - 28.0) / 2.0;
    let right = X + half + 28.0;
    p.icon("earbuds", X + 15.0, y + 15.0, 17.0, p.t.dim);
    p.text("Earbuds", rect(X + 40.0, y, 200.0, 30.0), Font::Head, p.t.text, Align::Left);
    let (mut l, mut r) = (y + 34.0, y);
    noise(p, s, a, X, &mut l, half, false);

    let presets = d.presets();
    let custom = s.custom.iter().find(|c| Some(c.id) == s.eq);
    if !presets.is_empty() && s.eq.is_some() {
        p.icon("sliders", right + 15.0, r + 15.0, 16.0, p.t.dim);
        p.text("Equalizer", rect(right + 40.0, r, 200.0, 30.0), Font::Head, p.t.text, Align::Left);
        if custom.is_some() {
            p.round_button("pencil", END - 12.0, r + 15.0, a.bands_buds, Act::ShowBuds, "Bands");
        }
        r += 34.0;
        // As many in a row as there's room for.
        let mut i = 0;
        while i < presets.len() {
            let (mut n, mut used) = (0, 4.0);
            while i + n < presets.len() && used + p.g.width(&presets[i + n].1, Font::Text) + 18.0 <= half {
                used += p.g.width(&presets[i + n].1, Font::Text) + 18.0;
                n += 1;
            }
            let n = n.max(1);
            let items: Vec<_> = presets[i..i + n].iter().map(|(id, t)| (t.as_str(), None, s.eq == Some(*id), Act::Buds(Change::Eq(*id)))).collect();
            p.choices(&items, rect(right, r, half, 28.0), Font::Text);
            r += ROW;
            i += n;
        }
        if let Some(c) = custom.filter(|_| a.bands_buds) {
            let step = half / c.bands.len().max(1) as f32;
            for (i, (hz, g)) in c.bands.iter().enumerate() {
                let x = right + step * (i as f32 + 0.5);
                p.text(&if *g == 0 { "0".into() } else { format!("{g:+}") }, rect(x - 20.0, r, 40.0, 16.0), Font::Small, p.t.dim, Align::Mid);
                p.band(x, r + 18.0, 92.0, (*g - c.min) as f32 / (c.max - c.min).max(1) as f32, Slide::BudsBand(i), true);
                let gains = c.bands.iter().enumerate().map(|(j, b)| if i == j { 0.max(c.min) } else { b.1 }).collect();
                p.double(Act::Buds(Change::CustomEq(gains)));
                p.text(&if *hz >= 1000 { format!("{}k", *hz as f32 / 1000.0) } else { hz.to_string() }, rect(x - 20.0, r + 112.0, 40.0, 16.0), Font::Small, p.t.dim, Align::Mid);
            }
            r += 136.0;
        }
    }
    let line = |p: &mut Painter, icon, t: &str, b: &str, x: f32, y: f32| {
        p.icon(icon, x + 15.0, y + 17.0, 17.0, p.t.dim);
        p.label(t, b, rect(x + 40.0, y, half - 110.0, 34.0), p.t.text);
    };
    // Switches fill whichever side is shorter.
    for sw in Switch::ALL {
        let Some(on) = a.switch(sw) else { continue };
        let icon = match sw {
            Switch::LowLatency => "game",
            Switch::SpatialAudio => "cube",
            Switch::BassBoost => "bass",
            Switch::WearDetection => "pause",
            Switch::SmartVolume => "speaker",
            Switch::ClearVoices => "voice",
            Switch::GoldenSound => "star",
            Switch::DualConnection => "two",
        };
        let (t, b) = sw.text();
        let (x, y) = if l <= r { (X, &mut l) } else { (right, &mut r) };
        line(p, icon, t, b, x, *y);
        p.toggle(x + half - 34.0, *y + 17.0, on, Act::Buds(Change::Switch(sw, !on)), t);
        *y += ROW;
    }
    let (low, high) = d.bass_range();
    if let Some(b) = s.bass {
        let (x, y) = if l <= r { (X, &mut l) } else { (right, &mut r) };
        line(p, "bass", "Bass", &format!("{b:+}"), x, *y);
        p.slider(x + half - 130.0, *y + 17.0, 130.0, (b - low) as f32 / (high - low).max(1) as f32, Slide::BudsBass, true);
        *y += ROW;
    }
    let mut buttons: Vec<(&'static str, &str, String, &str, Act)> = vec![];
    if d.can_find() {
        buttons.push(("find", "Find earbuds", "Plays a loud sound".into(), if s.finding { "Stop" } else { "Play" }, Act::Buds(Change::Find(!s.finding))));
    }
    if !s.gestures.is_empty() || a.gestures_stopped() {
        let off = a.gestures_stopped();
        buttons.push(("hand", "Gestures", if off { "Stopped".into() } else { "Taps and holds".into() }, if off { "Start" } else { "Stop" }, Act::StopGestures(!off)));
    }
    let phone = s.hosts.first().cloned().unwrap_or("Or another device".into());
    buttons.push(("phone", "Release to phone", phone, "Release", Act::Move(pair.address, false)));
    buttons.push(("gear", "More settings", "Alerts, gestures and more".into(), "Open", Act::Page(Page::Settings(Tab::Earbuds))));
    for (icon, t, b, action, act) in buttons {
        let (x, y) = if l < r { (X, &mut l) } else { (right, &mut r) };
        line(p, icon, t, &b, x, *y);
        p.button(action, None, rect(x + half - 66.0, *y + 5.0, 66.0, 25.0), act);
        *y += ROW;
    }
    l.max(r) + 8.0
}

// MARK: Settings

struct Lines<'a, 'b> {
    p: &'a mut Painter<'b>,
    y: f32,
}
impl Lines<'_, '_> {
    fn row(&mut self, icon: &'static str, t: &str, b: &str) -> f32 {
        self.p.icon(icon, X + 15.0, self.y + 19.0, 17.0, self.p.t.dim);
        self.p.label(t, b, rect(X + 40.0, self.y, 370.0, 38.0), self.p.t.text);
        self.y += 38.0;
        self.y - 19.0
    }
    fn switch(&mut self, icon: &'static str, t: &str, b: &str, on: bool, act: Act) {
        let y = self.row(icon, t, b);
        self.p.toggle(END - 34.0, y, on, act, t);
    }
    fn button(&mut self, icon: &'static str, t: &str, b: &str, name: &str, act: Act) {
        let y = self.row(icon, t, b);
        let w = self.p.g.width(name, Font::Text) + 28.0;
        self.p.button(name, None, rect(END - w, y - 13.0, w, 26.0), act);
    }
    fn head(&mut self, t: &str) {
        self.y += 6.0;
        self.p.text(t, rect(X + 4.0, self.y, 400.0, 26.0), Font::Head, self.p.t.text, Align::Left);
        self.y += 28.0;
    }
    fn note(&mut self, t: &str) {
        for part in t.lines() {
            self.p.text(part, rect(X + 4.0, self.y, END - X - 8.0, 17.0), Font::Small, self.p.t.dim, Align::Left);
            self.y += 17.0;
        }
        self.y += 6.0;
    }
}

fn settings(p: &mut Painter, a: &App, tab: Tab) -> f32 {
    p.round_button("back", X + 13.0, 29.0, false, Act::Page(Page::Main), "Back");
    p.text("Settings", rect(X + 40.0, 15.0, 200.0, 28.0), Font::Title, p.t.text, Align::Left);
    p.round_button("min", END - 12.0, 29.0, false, Act::Minimize, "Minimize");
    p.round_button("pin", END - 42.0, 29.0, a.pinned, Act::Pin, "Keep it open");
    let tabs = [("General", Tab::General), ("Outputs", Tab::Outputs), ("Quick Configs", Tab::Configs), ("Shortcuts", Tab::Shortcuts), ("Earbuds", Tab::Earbuds), ("Advanced", Tab::Advanced)];
    let items: Vec<_> = tabs.iter().map(|(t, x)| (*t, None, *x == tab, Act::Page(Page::Settings(*x)))).collect();
    p.choices(&items, rect(X, 54.0, END - X, 30.0), Font::Text);
    p.card(BIG, 94.0, |p, y| tab_page(p, a, tab, y)) + 8.0
}

fn tab_page(p: &mut Painter, a: &App, tab: Tab, y: f32) -> f32 {
    let s = &a.settings;
    let mut l = Lines { p, y };
    match tab {
        Tab::General => {
            l.switch("monitor", "Open at startup", "Your volumes and outputs then apply from the start", super::window::starts_up(), Act::Startup);
            l.switch("speaker", "Scroll on the icon", "Changes the volume with the mouse wheel over Amplura\u{2019}s icon", s.scroll, Act::Settings(|s| s.scroll = !s.scroll));
            l.switch("bell", "Messages", "A short word on the screen when a shortcut did something", s.messages, Act::Settings(|s| s.messages = !s.messages));
            l.switch("voice", "Quieter during calls", "Other apps step back while one uses the microphone", s.duck, Act::Settings(|s| s.duck = !s.duck));
            let y = l.row("boost", "How loud the boost is", "A limiter keeps it from clipping");
            l.p.picker(Settings::BOOSTS[s.boost.min(3)].0, None, rect(END - 90.0, y - 13.0, 90.0, 26.0), false, Act::Menu(Menu::Boost));
        }
        Tab::Outputs => {
            l.head("Outputs");
            l.note("With \u{201C}Follow this order\u{201D} on, the PC switches to the highest one that\u{2019}s connected when one comes or goes.");
            let mut ids: Vec<String> = s.order.clone();
            ids.extend(a.devices.iter().map(|d| d.id.clone()).filter(|d| !s.order.contains(d)));
            for id in ids.iter().filter(|i| a.device(i).is_some()) {
                let y = l.row(a.icon(id), "", "");
                match &a.typing {
                    Some((Field::Rename(f), text)) if f == id => field(l.p, text, "Its name", rect(X + 40.0, y - 13.0, 300.0, 26.0)),
                    _ => {
                        l.p.text(&a.title(id), rect(X + 40.0, y - 19.0, 380.0, 38.0), Font::Text, l.p.t.text, Align::Left);
                        l.p.round_button("pencil", END - 42.0, y, false, Act::Type(Field::Rename(id.clone()), a.title(id)), "Rename");
                    }
                }
                l.p.round_button("up", END - 12.0, y, false, Act::SettingsTo(ids_text(&ids, id), |s, v| s.order = v.split('\n').map(Into::into).collect()), "Move up");
            }
            l.switch("list", "Follow this order", "", s.follow_order, Act::Settings(|s| s.follow_order = !s.follow_order));
            l.switch("virtual", "Hide virtual outputs", "Such as those of recording apps", s.hide_virtual, Act::Settings(|s| s.hide_virtual = !s.hide_virtual));
            l.head("Spare output");
            l.note("To change an app\u{2019}s sound, Amplura sends it to an output nobody listens to, picks it up there and plays the result.\nThat output is muted meanwhile. Volume, mute and choosing outputs don\u{2019}t need this.");
            let y = l.row("virtual", "Play apps silently on", a.problem().unwrap_or("Only while an app has effects"));
            let name = match (&s.spare, &a.spare) {
                (Some(id), _) => a.title(id),
                (None, Some(id)) => format!("Automatic: {}", a.title(id)),
                _ => "Automatic: none free".into(),
            };
            l.p.picker(&name, None, rect(END - 220.0, y - 13.0, 220.0, 26.0), false, Act::Menu(Menu::Spare));
            l.head("Groups");
            l.note("Outputs that play together. The quicker ones wait for the slowest.");
            for g in &s.groups {
                let y = l.row("group", "", "");
                match &a.typing {
                    Some((Field::Group(f), text)) if *f == g.id => field(l.p, text, "Its name", rect(X + 40.0, y - 13.0, 200.0, 26.0)),
                    _ => {
                        l.p.text(&g.name, rect(X + 40.0, y - 19.0, 200.0, 38.0), Font::Text, l.p.t.text, Align::Left);
                        l.p.round_button("pencil", X + 262.0, y, false, Act::Type(Field::Group(g.id.clone()), g.name.clone()), "Rename");
                    }
                }
                l.p.picker(&format!("{} outputs", g.members.len()), None, rect(END - 154.0, y - 13.0, 122.0, 26.0), false, Act::Menu(Menu::Group(g.id.clone())));
                l.p.round_button("x", END - 12.0, y, false, delete_group(&g.id), "Delete");
            }
            l.button("plus", "New group", "", "Add", Act::NewGroup);
        }
        Tab::Configs => {
            l.note("A quick config remembers outputs, volumes and all effects under one name.");
            for (i, c) in s.configs.iter().enumerate() {
                let when = match &c.start {
                    None => String::new(),
                    Some(Start::Output(o)) => format!("Starts with {}", a.title(o)),
                    Some(Start::App(k)) => format!("Starts with {}", a.name_of(&Who::App(k.clone()))),
                };
                let y = l.row("config", &c.name, &when);
                l.p.button("Start", None, rect(END - 100.0, y - 13.0, 62.0, 26.0), Act::StartConfig(i));
                l.p.round_button("more", END - 12.0, y, false, Act::Menu(Menu::Config(i)), "More");
            }
            if let Some((Field::Config, text)) = &a.typing {
                field(l.p, text, "Its name", rect(X + 40.0, l.y + 6.0, 260.0, 26.0));
                l.p.button("Save", None, rect(END - 70.0, l.y + 6.0, 70.0, 26.0), Act::Typed);
                l.y += 38.0;
            } else {
                l.button("plus", "Save how everything is now", "", "Save\u{2026}", Act::Type(Field::Config, String::new()));
            }
        }
        Tab::Shortcuts => {
            l.note("They work in every app. Click one, then press the keys; Backspace removes it.");
            let configs = s.configs.iter().map(|c| (format!("config:{}", c.name), c.name.clone()));
            for (id, t) in App::SHORTCUTS.iter().map(|(i, t)| (i.to_string(), t.to_string())).chain(configs) {
                let learning = a.learning.as_ref() == Some(&id);
                let y = l.row(if id.starts_with("config:") { "config" } else { "apps" }, &t, if a.taken.contains(&id) { "Another app already has these keys" } else { "" });
                let name = if learning { "Press keys\u{2026}".into() } else { s.shortcuts.get(&id).map_or("None".into(), super::window::keys_text) };
                l.p.button(&name, None, rect(END - 170.0, y - 13.0, 170.0, 26.0), Act::Shortcut(id));
            }
        }
        Tab::Earbuds => {
            for pair in a.buds.pairs.iter() {
                let here = a.buds.current.as_ref().is_some_and(|c| c.address == pair.address);
                let state = if here { a.buds.busy.unwrap_or("Connected") } else if pair.connected { "Connected" } else { "Not connected" };
                let (name, act) = if pair.connected { ("Disconnect", Act::Move(pair.address, false)) } else { ("Connect", Act::Move(pair.address, true)) };
                l.button(if pair.ears { "earbuds" } else { "speakers" }, &pair.name, state, name, act);
            }
            if a.buds.pairs.is_empty() {
                l.note("No earbuds or speakers are paired with this PC. Pair them in Windows\u{2019} Bluetooth settings.");
            }
            l.switch("bell", "Low battery", "Says so at 20% and at 10%", s.low_battery, Act::Settings(|s| s.low_battery = !s.low_battery));
            if let (Some(st), Some(d)) = (a.buds.state(), &a.buds.driver) {
                if !st.gestures.is_empty() && !a.gestures_stopped() {
                    l.head("Gestures");
                    l.p.text("Left", rect(END - 350.0, l.y - 26.0, 160.0, 22.0), Font::Small, l.p.t.dim, Align::Left);
                    l.p.text("Right", rect(END - 170.0, l.y - 26.0, 160.0, 22.0), Font::Small, l.p.t.dim, Align::Left);
                    for n in 1..=4u8 {
                        if !st.gestures.keys().any(|k| k.1 == n) {
                            continue;
                        }
                        let y = l.row("hand", ["Tap", "Double tap", "Triple tap", "Hold"][n as usize - 1], "");
                        for (side, x) in [(Side::Left, END - 350.0), (Side::Right, END - 170.0)] {
                            let Some(v) = st.gestures.get(&(side, n)) else { continue };
                            let actions = d.actions(n);
                            let name = actions.iter().find(|x| x.0 == *v).map_or("Something else", |x| x.1);
                            l.p.picker(name, None, rect(x, y - 13.0, 170.0, 26.0), false, Act::Menu(Menu::Gesture(side, n)));
                        }
                    }
                }
                if let Some(v) = st.prompt {
                    let y = l.row("speaker", "The earbuds\u{2019} own sounds", &format!("{} of 10", v));
                    l.p.slider(END - 170.0, y, 170.0, (v as f32 - 1.0) / 9.0, Slide::Prompt, true);
                }
                if d.can_fit() {
                    let fit = |s: Side| st.fit.get(&s).map_or("not checked", |f| ["good", "average", "poor", "not measured"][*f as usize]);
                    let text = if st.fitting { "Listening\u{2026} keep both in your ears".to_string() } else { format!("Left {}, right {}", fit(Side::Left), fit(Side::Right)) };
                    l.button("ear", "Fit", &text, if st.fitting { "Stop" } else { "Check" }, Act::Buds(Change::Fit(!st.fitting)));
                }
                l.head("About them");
                let model = d.model().or(st.product.clone()).unwrap_or("Unknown model".into());
                let firmware = st.firmware.as_ref().map(|f| format!("Firmware {f}")).unwrap_or_default();
                l.button("earbuds", &model, if a.buds.is_linked() || a.demo { &firmware } else { "No link for controls right now" }, "Reconnect", Act::Reconnect);
            }
        }
        Tab::Advanced => {
            l.head("Updates");
            let (update_sub, btn_label, btn_act) = match &a.update_state {
                UpdateState::Idle => (format!("Version {} installed", env!("CARGO_PKG_VERSION")), "Check".into(), Act::CheckUpdate),
                UpdateState::Checking => ("Checking GitHub Releases\u{2026}".into(), "Checking\u{2026}".into(), Act::CheckUpdate),
                UpdateState::UpToDate => (format!("Version {} is up to date", env!("CARGO_PKG_VERSION")), "Check".into(), Act::CheckUpdate),
                UpdateState::Available(info) => (format!("{} is available (SHA-256 verified before install)", info.tag), format!("Download {}", info.tag), Act::DownloadUpdate),
                UpdateState::Downloading(info) => (format!("Downloading and verifying {}\u{2026}", info.tag), "Downloading\u{2026}".into(), Act::CheckUpdate),
                UpdateState::Ready { info, .. } => (format!("{} verified and ready. Click to restart and install.", info.tag), "Install & Restart".into(), Act::InstallUpdate),
                UpdateState::Error(msg) => (msg.clone(), "Retry".into(), Act::CheckUpdate),
            };
            l.button("up", "Software update", &update_sub, &btn_label, btn_act);
            if matches!(a.update_state, UpdateState::Available(_)) {
                l.button("x", "Skip this version", "Hide notification for this release", "Skip", Act::SkipUpdate);
            }
            l.switch("follow", "Check for updates automatically", "Uses GitHub Releases API even when telemetry is off", s.update_check, Act::Settings(|s| s.update_check = !s.update_check));
            l.switch("down", "Download updates automatically", "Verifies SHA-256 first, then asks before restarting", s.update_auto_download, Act::Settings(|s| s.update_auto_download = !s.update_auto_download));
            l.button("list", "Release notes on GitHub", "", "Open", Act::Open("releases"));
            l.head("Privacy");
            let tel_note = match (s.telemetry, amplura::update::TELEMETRY_ENDPOINT.is_some(), &s.install_id) {
                (false, _, _) => "Off. Sends nothing unless you turn this on.",
                (true, false, _) => "Endpoint not configured in this build yet.",
                (true, true, Some(_)) => "Sends only a random ID, version, CPU type and Windows version.",
                (true, true, None) => "Starting anonymous opt-in stats.",
            };
            l.switch("person", "Share anonymous usage stats", tel_note, s.telemetry, Act::ToggleTelemetry);
            if let (true, Some(id)) = (s.telemetry, &s.install_id) {
                l.note(&format!("Anonymous install ID: {}\u{2026} (cleared immediately if turned off)", &id[..id.len().min(8)]));
            }
            l.head("Tools");
            l.button("list", "Settings file", "In Amplura\u{2019}s folder under AppData", "Show", Act::Open("folder"));
            l.button("speaker", "Windows\u{2019} sound settings", "", "Open", Act::Open("ms-settings:sound"));
            l.button("cube", "Check effects on this PC", "Plays a test sound nobody hears and listens for it", "Check", Act::Open("check"));
            l.button("off", "Reset every app and output", "Volumes, outputs and effects go back to normal. Presets and quick configs stay.", "Reset", Act::ResetAll);
            l.note(&format!("Amplura for Windows {}", env!("CARGO_PKG_VERSION")));
        }
    }
    l.y + 10.0
}

/// The order with one output a place higher.
fn ids_text(ids: &[String], id: &str) -> String {
    let mut v = ids.to_vec();
    if let Some(i) = v.iter().position(|x| x == id).filter(|i| *i > 0) {
        v.swap(i, i - 1);
    }
    v.join("\n")
}
fn delete_group(id: &str) -> Act {
    Act::SettingsTo(id.into(), |s, id| {
        s.groups.retain(|g| g.id != id);
        if s.group.as_deref() == Some(id) {
            s.group = None;
        }
        s.apps.values_mut().filter(|a| a.route.as_deref() == Some(id)).for_each(|a| a.route = None);
    })
}

fn headphones(p: &mut Painter, a: &App, who: &Who) -> f32 {
    p.round_button("back", X + 13.0, 29.0, false, Act::Page(Page::Main), "Back");
    p.text("Headphone EQ", rect(X + 40.0, 15.0, 200.0, 28.0), Font::Title, p.t.text, Align::Left);
    p.button("From a File\u{2026}", None, rect(END - 152.0, 16.0, 120.0, 26.0), Act::ProfileFile(who.clone()));
    p.round_button("min", END - 12.0, 29.0, false, Act::Minimize, "Minimize");
    let text = match &a.typing {
        Some((Field::Search, t)) => t.as_str(),
        _ => "",
    };
    field(p, text, "Your headphones, such as WH-1000XM4", rect(X, 56.0, END - X, 30.0));
    let mut y = 94.0;
    if a.finding {
        p.text("Loading the list\u{2026}", rect(X + 10.0, y, 400.0, 30.0), Font::Text, p.t.dim, Align::Left);
        return 480.0;
    }
    let words: Vec<String> = text.to_lowercase().split_whitespace().map(Into::into).collect();
    let found: Vec<usize> = if words.is_empty() { vec![] } else { (0..a.profiles.len()).filter(|i| words.iter().all(|w| a.profiles[*i].0.to_lowercase().contains(w))).take(11).collect() };
    for i in &found {
        let (name, source, _) = &a.profiles[*i];
        let r = rect(X, y, END - X, 32.0);
        if r.has(p.mouse) {
            p.round(r, 10.0, p.t.fill);
        }
        p.text(name, rect(X + 10.0, y, 360.0, 32.0), Font::Text, p.t.text, Align::Left);
        p.text(source, rect(X + 380.0, y, END - X - 390.0, 32.0), Font::Small, p.t.dim, Align::Right);
        p.hit(r, Act::Profile(who.clone(), *i), "");
        y += 32.0;
    }
    if found.is_empty() {
        let t = if a.profiles.is_empty() {
            "The list couldn\u{2019}t be loaded. A file with a parametric equalizer works too."
        } else if words.is_empty() {
            "Measured corrections for thousands of headphones, by the AutoEq project"
        } else {
            "Nothing with that name"
        };
        p.text(t, rect(X + 10.0, y, END - X - 20.0, 30.0), Font::Text, p.t.dim, Align::Left);
    }
    480.0
}
