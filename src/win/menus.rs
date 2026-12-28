//! What's in each menu.

use super::app::*;
use super::audio::Look;
use super::updater::UpdateState;
use amplura::buds::Change;
use amplura::settings::*;

pub struct Item {
    pub title: String,
    pub on: bool,
    pub act: Option<Act>,
    pub sub: Vec<Item>,
}
fn item(t: impl Into<String>, on: bool, act: Act) -> Item {
    Item { title: t.into(), on, act: Some(act), sub: vec![] }
}
fn sub(t: impl Into<String>, sub: Vec<Item>) -> Item {
    Item { title: t.into(), on: false, act: None, sub }
}
/// Grey text.
fn note(t: impl Into<String>) -> Item {
    Item { title: t.into(), on: false, act: None, sub: vec![] }
}
fn line() -> Item {
    note("")
}

fn outputs(a: &App) -> Vec<Item> {
    let now = a.playing_on();
    a.choices().into_iter().map(|id| item(a.title(&id), Some(&id) == now.as_ref(), Act::Output(id))).collect()
}

pub fn items(a: &App, menu: &Menu) -> Vec<Item> {
    let s = &a.settings;
    match menu {
        Menu::Output => {
            let mut v = outputs(a);
            v.extend(disconnects(a));
            v
        }
        Menu::Input => a.inputs.iter().map(|d| item(a.title(&d.id), a.input.as_ref() == Some(&d.id), Act::Input(d.id.clone()))).collect(),
        Menu::Route(k) => {
            let route = s.app(k).route;
            let mut v = vec![item("Same as the PC", route.is_none(), Act::Route(k.clone(), None)), line()];
            v.extend(a.choices().into_iter().map(|id| item(a.title(&id), route.as_ref() == Some(&id), Act::Route(k.clone(), Some(id)))));
            v
        }
        Menu::Presets(w) => {
            let e = a.get(w).equalizer;
            let mut v: Vec<Item> = vec![];
            for p in &s.presets {
                v.push(item(&p.name, e.preset.as_ref() == Some(&p.name), Act::Preset(w.clone(), p.clone())));
            }
            if !s.presets.is_empty() {
                v.push(sub("Delete", s.presets.iter().map(|p| item(&p.name, false, Act::DeletePreset(p.name.clone()))).collect()));
                v.push(line());
            }
            v.extend(PRESETS.iter().map(|(n, g)| item(*n, e.preset.as_deref() == Some(n), Act::Preset(w.clone(), EqChoice { name: n.to_string(), gains: *g }))));
            v.push(line());
            v.push(if e.preset.is_none() { item("Save as Preset\u{2026}", false, Act::Type(Field::Preset(w.clone()), String::new())) } else { note("Save as Preset\u{2026}") });
            v
        }
        Menu::Effects(w) => {
            let x = a.get(w);
            let mut v = vec![];
            let mut add = |t: &str, there: bool, act: Act| if !there { v.push(item(t, false, act)) };
            let set = |f: fn(&mut SourceSettings)| Act::Set(w.clone(), f);
            add("Even Volume", x.even.is_some(), set(|s| s.even = Some(1)));
            add("Stereo Width", x.width.is_some(), set(|s| s.width = Some(1.0)));
            add("Mono", x.width.is_some(), set(|s| s.width = Some(0.0)));
            add("Balance", x.balance.is_some(), set(|s| s.balance = Some(0.0)));
            add("Crossfeed", x.crossfeed.is_some(), set(|s| s.crossfeed = Some(2)));
            add("Headphone EQ\u{2026}", x.headphones.is_some(), Act::Page(Page::Headphones(w.clone())));
            if matches!(w, Who::Output(_)) {
                add("Full Sound at Low Volume", x.full_sound, set(|s| s.full_sound = true));
            }
            if v.is_empty() {
                v.push(note("It has them all"));
            }
            v
        }
        Menu::MuteFor(k) => {
            let times = [("30 Seconds", 30), ("1 Minute", 60), ("2 Minutes", 120), ("5 Minutes", 300), ("10 Minutes", 600)];
            let mut v: Vec<Item> = times.iter().map(|(t, n)| item(*t, false, Act::MuteFor(k.clone(), *n))).collect();
            if a.mutes.contains_key(k) {
                v.extend([line(), item("Sound On Now", false, Act::MuteFor(k.clone(), 0))]);
            }
            v
        }
        Menu::Options(w) => {
            let x = a.get(w);
            let mut v = vec![item("Pause Effects", x.bypass, Act::Set(w.clone(), |s| s.bypass = !s.bypass))];
            if let Who::App(k) = w {
                v.push(item("Quieter During Calls", x.steps_back, Act::Set(w.clone(), |s| s.steps_back = !s.steps_back)));
                v.push(item("Leave This App Alone", x.leave_alone, Act::Set(w.clone(), |s| s.leave_alone = !s.leave_alone)));
                v.push(item("Always in the List", s.favorites.contains(k), favorite(k)));
                v.push(item("Hide From the List", s.hidden.contains(k), hide(k)));
                v.push(line());
                v.push(item("Record This App", false, Act::Record(Some(k.clone()))));
                let others: Vec<Item> = a.rows.iter().filter(|r| r.key != *k).map(|r| item(&r.name, false, Act::Copy(Who::App(r.key.clone()), w.clone()))).collect();
                if !others.is_empty() {
                    v.push(sub("Copy Effects From", others));
                }
            }
            v.extend([line(), item("Reset", false, Act::Reset(w.clone()))]);
            v
        }
        Menu::List => {
            let mut v = vec![note("Show these apps")];
            v.extend(a.rows.iter().map(|r| item(&r.name, !s.hidden.contains(&r.key), hide(&r.key))));
            for k in s.hidden.iter().filter(|k| !a.rows.iter().any(|r| r.key == **k)) {
                v.push(item(a.name_of(&Who::App(k.clone())), false, hide(k)));
            }
            if v.len() == 1 {
                v = vec![note("No app has played anything yet")];
            }
            v
        }
        Menu::Configs => {
            let mut v: Vec<Item> = s.configs.iter().enumerate().map(|(i, c)| item(&c.name, false, Act::StartConfig(i))).collect();
            if !v.is_empty() {
                v.push(line());
            }
            v.push(item("Save or Change\u{2026}", false, Act::Page(Page::Settings(Tab::Configs))));
            v
        }
        Menu::Config(i) => {
            let i = *i;
            let Some(c) = s.configs.get(i) else { return vec![] };
            let mut when = vec![item("By Hand", c.start.is_none(), Act::ConfigWhen(i, None)), line()];
            when.extend(a.devices.iter().map(|d| Start::Output(d.id.clone())).map(|o| item(a.title(start_id(&o)), c.start.as_ref() == Some(&o), Act::ConfigWhen(i, Some(o)))));
            when.push(line());
            when.extend(a.rows.iter().map(|r| (r, Start::App(r.key.clone()))).map(|(r, o)| item(&r.name, c.start.as_ref() == Some(&o), Act::ConfigWhen(i, Some(o)))));
            vec![item("Save How Everything Is Now", false, Act::SaveConfig(i)), sub("Start It", when), line(), sub("Delete", vec![item(format!("Delete \u{201C}{}\u{201D}", c.name), false, Act::DeleteConfig(i))])]
        }
        Menu::More => {
            let mut v = vec![
                item("Settings\u{2026}", false, Act::Page(Page::Settings(Tab::General))),
                item("Earbuds\u{2026}", false, Act::Page(Page::Settings(Tab::Earbuds))),
            ];
            match &a.update_state {
                UpdateState::Ready { info, .. } => v.push(item(format!("Install Update ({})\u{2026}", info.tag), false, Act::Page(Page::Settings(Tab::Advanced)))),
                UpdateState::Available(info) => v.push(item(format!("Update Available ({})\u{2026}", info.tag), false, Act::Page(Page::Settings(Tab::Advanced)))),
                _ => {}
            }
            v.extend([line(), item("Quit Amplura", false, Act::Quit)]);
            v
        }
        Menu::Tray => {
            let mut v = vec![item("Mute", a.volume().1, Act::MuteOutput), item("Mute the Microphone", a.input_volume().1, Act::MuteInput), line()];
            v.extend(outputs(a));
            v.extend(disconnects(a));
            v.push(line());
            if !s.configs.is_empty() {
                v.push(sub("Quick Configs", s.configs.iter().enumerate().map(|(i, c)| item(&c.name, false, Act::StartConfig(i))).collect()));
            }
            v.push(match a.recorder {
                Some(_) => item("Stop Recording", false, Act::StopRecording),
                None => item("Record", false, Act::Record(None)),
            });
            v.push(item("Settings\u{2026}", false, Act::Page(Page::Settings(Tab::General))));
            match &a.update_state {
                UpdateState::Ready { info, .. } => v.push(item(format!("Install Update ({})\u{2026}", info.tag), false, Act::Page(Page::Settings(Tab::Advanced)))),
                UpdateState::Available(info) => v.push(item(format!("Update Available ({})\u{2026}", info.tag), false, Act::Page(Page::Settings(Tab::Advanced)))),
                _ => {}
            }
            v.extend([line(), item("Quit Amplura", false, Act::Quit)]);
            v
        }
        Menu::Record => {
            let mut v = vec![item("Everything on This Output", false, Act::Record(None)), line()];
            v.extend(a.rows.iter().map(|r| item(&r.name, false, Act::Record(Some(r.key.clone())))));
            v
        }
        Menu::Spare => {
            let mut v = vec![item("Automatic", s.spare.is_none(), Act::Settings(|s| s.spare = None)), line()];
            for virt in [true, false] {
                v.extend(a.devices.iter().filter(|d| (d.look == Look::Virtual) == virt).map(|d| item(a.title(&d.id), s.spare.as_ref() == Some(&d.id), Act::SettingsTo(d.id.clone(), |s, v| s.spare = Some(v.into())))));
            }
            v
        }
        Menu::Boost => Settings::BOOSTS.iter().enumerate().map(|(i, b)| item(b.0, s.boost == i, Act::SettingsTo(i.to_string(), |s, v| s.boost = v.parse().unwrap_or(1)))).collect(),
        Menu::Group(id) => {
            let Some(g) = s.groups.iter().find(|g| g.id == *id) else { return vec![] };
            let toggle = |d: &str| Act::SettingsTo(format!("{id}\n{d}"), |s, v| {
                let Some((id, d)) = v.split_once('\n') else { return };
                if let Some(g) = s.groups.iter_mut().find(|g| g.id == id) {
                    match g.members.iter().position(|m| m == d) {
                        Some(i) => drop(g.members.remove(i)),
                        None => g.members.push(d.into()),
                    }
                }
            });
            a.devices.iter().map(|d| item(a.title(&d.id), g.members.contains(&d.id), toggle(&d.id))).collect()
        }
        Menu::Pairs => a.buds.pairs.iter().filter(|p| p.connected && p.ears).map(|p| item(&p.name, a.buds.current.as_ref() == Some(p), Act::Pair(p.address))).collect(),
        Menu::Gesture(side, n) => {
            let (Some(d), Some(st)) = (&a.buds.driver, a.buds.state()) else { return vec![] };
            d.actions(*n).into_iter().map(|(c, t)| item(t, st.gestures.get(&(*side, *n)) == Some(&c), Act::Buds(Change::Gestures(vec![(*side, *n, c)])))).collect()
        }
    }
}

fn disconnects(a: &App) -> Vec<Item> {
    let mut v: Vec<Item> = a.devices.iter().filter_map(|d| Some(item(format!("Disconnect {}", a.title(&d.id)), false, Act::Move(a.pair_of(&d.id)?, false)))).collect();
    if !v.is_empty() {
        v.insert(0, line());
    }
    v
}

fn start_id(s: &Start) -> &str {
    match s {
        Start::Output(i) | Start::App(i) => i,
    }
}
fn flip(list: &mut Vec<String>, k: &str) {
    match list.iter().position(|x| x == k) {
        Some(i) => drop(list.remove(i)),
        None => list.push(k.into()),
    }
}
fn hide(k: &str) -> Act {
    Act::SettingsTo(k.into(), |s, k| flip(&mut s.hidden, k))
}
fn favorite(k: &str) -> Act {
    Act::SettingsTo(k.into(), |s, k| flip(&mut s.favorites, k))
}
