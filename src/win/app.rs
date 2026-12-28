//! What the app knows and does: which app plays where and how, and what each control changes.

use super::audio::*;
use super::bt::Buds;
use super::engine::*;
use super::updater::UpdateState;
use amplura::buds::{Change, Noise, Side, Switch};
use amplura::dsp::ChainValues;
use amplura::settings::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use windows::Win32::System::SystemInformation::GetTickCount64;

pub const SYSTEM: &str = "system";
/// How loud others stay while a call is on.
const DUCKED: f64 = 0.35;

pub fn now() -> u64 {
    unsafe { GetTickCount64() }
}

/// A source with settings: an app by its key, or everything on an output.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Who {
    App(String),
    Output(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    General,
    Outputs,
    Configs,
    Shortcuts,
    Earbuds,
    Advanced,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    Main,
    Settings(Tab),
    Headphones(Who),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Menu {
    Output,
    Input,
    Route(String),
    Presets(Who),
    Effects(Who),
    MuteFor(String),
    Options(Who),
    List,
    Configs,
    Config(usize),
    More,
    Tray,
    Record,
    Spare,
    Boost,
    Group(String),
    Pairs,
    Gesture(Side, u8),
}

/// What a line of text that's being typed is for.
#[derive(Clone, Debug, PartialEq)]
pub enum Field {
    Rename(String),
    Preset(Who),
    Config,
    Group(String),
    Search,
}

/// Something a click does. Functions rather than a case for each switch.
#[derive(Clone, Debug)]
pub enum Act {
    Menu(Menu),
    Page(Page),
    Big,
    Pin,
    Minimize,
    Expand(Who),
    ShowBands(Option<Who>),
    ShowBuds,
    Output(String),
    Input(String),
    MuteOutput,
    MuteInput,
    Route(String, Option<String>),
    MuteFor(String, u64),
    Set(Who, fn(&mut SourceSettings)),
    SetTo(Who, f64, fn(&mut SourceSettings, f64)),
    Copy(Who, Who),
    Reset(Who),
    Preset(Who, EqChoice),
    DeletePreset(String),
    Settings(fn(&mut Settings)),
    SettingsTo(String, fn(&mut Settings, &str)),
    Startup,
    Type(Field, String),
    Typed,
    NewGroup,
    StartConfig(usize),
    SaveConfig(usize),
    DeleteConfig(usize),
    ConfigWhen(usize, Option<Start>),
    Record(Option<String>),
    StopRecording,
    Shortcut(String),
    Profile(Who, usize),
    ProfileFile(Who),
    Buds(Change),
    Pair(u64),
    Move(u64, bool),
    Reconnect,
    StopGestures(bool),
    Open(&'static str),
    CheckUpdate,
    DownloadUpdate,
    InstallUpdate,
    SkipUpdate,
    ToggleTelemetry,
    ResetAll,
    Quit,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Slide {
    Output,
    Input,
    App(String),
    Band(Who, usize),
    Width(Who),
    Balance(Who),
    Spatial(Who),
    Bass3D(Who),
    BudsBand(usize),
    BudsBass,
    Prompt,
}

pub struct Row {
    pub key: String,
    pub name: String,
    pub path: String,
    pub playing: bool,
    pub peak: f32,
    /// Something about it the user should know.
    pub note: Option<String>,
}

/// What Windows would keep if the app crashed, so it can be put right.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Journal {
    /// Outputs that were muted to be the spare.
    muted: BTreeSet<String>,
    /// Programs whose output Windows has as the spare, or that go back to the PC's when seen.
    parked: BTreeSet<String>,
}

pub struct App {
    pub audio: Option<Box<dyn Sound>>,
    target: Target,
    pub settings: Settings,
    saved: Settings,
    save_at: Option<u64>,
    journal: Journal,
    pub devices: Vec<Device>,
    pub inputs: Vec<Device>,
    pub output: Option<String>,
    pub input: Option<String>,
    pub rows: Vec<Row>,
    pub recording_apps: Vec<String>,
    sessions: Vec<Session>,
    /// The volume each session was last given, to notice when Windows' own mixer changes it.
    given: HashMap<(u32, String), (f32, bool)>,
    names: HashMap<String, (String, String)>,
    engine: Engine,
    wants: Vec<Want>,
    pub spare: Option<String>,
    /// Outputs that turned out not to work as the spare.
    bad: BTreeSet<String>,
    unheard: HashMap<u32, u32>,
    /// Since when a parked process still plays somewhere else, and those that don't move at all.
    astray: HashMap<u32, u64>,
    stuck: BTreeSet<u32>,
    /// Which process started which, as long as the same ones play.
    tree: (Vec<u32>, HashMap<u32, u32>),
    retry_at: Option<u64>,
    release_at: Option<u64>,
    guard: Option<std::process::Child>,
    pub mutes: HashMap<String, u64>,
    slow: BTreeSet<String>,
    call_since: Option<u64>,
    call_over: Option<u64>,
    ducked: bool,
    pub recorder: Option<Recorder>,
    /// The process that's recorded, if it's only one.
    recorded: Option<u32>,
    pub output_peak: f32,
    pub buds: Buds,
    warned: BTreeMap<u64, u8>,
    started: Option<String>,
    pub page: Page,
    pub open: Option<Who>,
    pub bands: Option<Who>,
    pub bands_buds: bool,
    pub pinned: bool,
    pub typing: Option<(Field, String)>,
    /// The shortcut that waits for its keys.
    pub learning: Option<String>,
    pub shortcuts_changed: bool,
    pub taken: Vec<String>,
    pub profiles: Vec<(String, String, String)>,
    pub finding: bool,
    pub update_state: UpdateState,
    pub message: Option<String>,
    pub balloon: Option<(String, String)>,
    pub demo: bool,
}

pub fn folder() -> PathBuf {
    #[cfg(test)]
    return std::env::temp_dir().join(format!("amplura-test-{:?}", std::thread::current().id()));
    #[cfg(not(test))]
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("Amplura")
}
/// Written next to it first, so a crash or a full disk never leaves half a file.
fn write<T: Serialize>(name: &str, value: &T) {
    let (dir, Ok(text)) = (folder(), serde_json::to_string_pretty(value)) else { return };
    let temp = dir.join(format!("{name}.new"));
    std::fs::create_dir_all(&dir).ok();
    if std::fs::write(&temp, text).is_ok() {
        std::fs::rename(&temp, dir.join(name)).ok();
    }
}
fn read<T: Default + for<'a> Deserialize<'a>>(name: &str) -> T {
    let path = folder().join(name);
    let Ok(text) = std::fs::read_to_string(&path) else { return T::default() };
    serde_json::from_str(&text).unwrap_or_else(|_| {
        std::fs::copy(&path, path.with_extension("broken.json")).ok(); // kept, to be put right by hand
        T::default()
    })
}

/// Puts back what a crashed Amplura left behind. The guard process does this right away.
pub fn recover(audio: &dyn Sound) {
    let (mut j, settings): (Journal, Settings) = (read("journal.json"), read("settings.json"));
    if j == Journal::default() {
        return;
    }
    for s in audio.sessions(&audio.devices(false), false) {
        if j.parked.remove(&s.key) {
            // A group can't play without Amplura.
            let route = settings.app(&s.key).route.filter(|r| !settings.groups.iter().any(|g| g.id == *r));
            audio.set_route(s.pid, route.as_deref());
        }
    }
    for id in std::mem::take(&mut j.muted) {
        audio.set_mute(&id, false);
    }
    write("journal.json", &j);
}

impl App {
    pub fn new(target: Target, demo: bool) -> Self {
        let audio = if demo { None } else { Audio::new(target).ok().map(|a| Box::new(a) as Box<dyn Sound>) };
        if let Some(a) = &audio {
            recover(a.as_ref());
        }
        Self::with(target, audio, demo)
    }

    fn with(target: Target, audio: Option<Box<dyn Sound>>, demo: bool) -> Self {
        let settings: Settings = if demo { Settings::default() } else { read("settings.json") };
        let mut app = Self {
            audio, target, saved: settings.clone(), settings, save_at: None, journal: if demo { Journal::default() } else { read("journal.json") }, devices: vec![],
            inputs: vec![], output: None, input: None, rows: vec![], recording_apps: vec![], sessions: vec![], given: HashMap::new(), names: HashMap::new(),
            engine: Engine::default(), wants: vec![], spare: None, bad: BTreeSet::new(), unheard: HashMap::new(), astray: HashMap::new(), stuck: BTreeSet::new(), tree: Default::default(),
            retry_at: None, release_at: None, guard: None, mutes: HashMap::new(), slow: BTreeSet::new(), call_since: None, call_over: None, ducked: false, recorder: None, recorded: None,
            output_peak: 0.0, buds: Buds::new(target), warned: BTreeMap::new(), started: None, page: Page::Main, open: None, bands: None, bands_buds: false,
            pinned: false, typing: None, learning: None, shortcuts_changed: true, taken: vec![], profiles: vec![], finding: false, update_state: UpdateState::Idle, message: None, balloon: None, demo,
        };
        if demo {
            app.show_demo();
        } else {
            app.sync();
            app.buds.scan();
        }
        app
    }

    // MARK: Reading

    pub fn device(&self, id: &str) -> Option<&Device> {
        self.devices.iter().chain(&self.inputs).find(|d| d.id == id)
    }
    /// An output's or a group's name.
    pub fn title(&self, id: &str) -> String {
        if let Some(n) = self.settings.names.get(id) {
            return n.clone();
        }
        if let Some(g) = self.settings.groups.iter().find(|g| g.id == id) {
            return g.name.clone();
        }
        // "Headphones (OnePlus Buds 4)" is only the latter to its owner.
        let Some(name) = self.device(id).map(|d| d.name.as_str()) else {
            return self.settings.known.get(id).cloned().unwrap_or("Unplugged output".into());
        };
        if let Some(inner) = name.split_once(" (").and_then(|(_, rest)| rest.strip_suffix(')')).filter(|_| self.device(id).is_some_and(|d| d.bluetooth)) {
            return inner.trim_end_matches(" Stereo").to_string();
        }
        // "Speakers (Realtek(R) Audio)" is just the speakers, unless there are others.
        let list = if self.devices.iter().any(|d| d.id == id) { &self.devices } else { &self.inputs };
        let short = |n: &str| n.split(" (").next().unwrap_or(n).to_string();
        if list.iter().filter(|d| short(&d.name) == short(name)).count() < 2 { short(name) } else { name.replace("(R)", "").replace("(TM)", "") }
    }
    /// The Bluetooth device behind an output, which can be disconnected.
    pub fn pair_of(&self, id: &str) -> Option<u64> {
        let d = self.device(id).filter(|d| d.bluetooth)?;
        self.buds.pairs.iter().find(|p| p.connected && !p.name.is_empty() && d.name.contains(&p.name)).map(|p| p.address)
    }
    pub fn is_there(&self, id: &str) -> bool {
        self.devices.iter().any(|d| d.id == id) || self.members(id).next().is_some()
    }
    pub fn icon(&self, id: &str) -> &'static str {
        if self.settings.groups.iter().any(|g| g.id == id) {
            return "group";
        }
        match self.device(id) {
            Some(d) if d.bluetooth && d.look != Look::Microphone => "earbuds",
            Some(d) => match d.look {
                Look::Speakers => "speakers",
                Look::Headphones => "headphones",
                Look::Monitor => "monitor",
                Look::Virtual => "virtual",
                Look::Microphone => "mic",
            },
            None => "speakers",
        }
    }
    pub fn name_of(&self, who: &Who) -> String {
        match who {
            Who::App(k) => self.rows.iter().find(|r| r.key == *k).map_or_else(|| program_name(k), |r| r.name.clone()),
            Who::Output(id) => self.title(id),
        }
    }
    /// What the PC plays on: a group, or one output.
    pub fn playing_on(&self) -> Option<String> {
        self.settings.group.clone().filter(|g| self.members(g).next().is_some()).or(self.output.clone())
    }
    fn members<'a>(&'a self, id: &'a str) -> impl Iterator<Item = String> + 'a {
        let group = self.settings.groups.iter().find(|g| g.id == id);
        group.into_iter().flat_map(|g| &g.members).filter(|m| self.devices.iter().any(|d| d.id == **m)).cloned()
    }
    /// The outputs to choose from.
    pub fn choices(&self) -> Vec<String> {
        let shown = |d: &&Device| !(self.settings.hide_virtual && d.look == Look::Virtual) || Some(&d.id) == self.output.as_ref();
        self.devices.iter().filter(shown).map(|d| d.id.clone()).chain(self.settings.groups.iter().map(|g| g.id.clone())).collect()
    }
    pub fn get(&self, who: &Who) -> SourceSettings {
        match who {
            Who::App(k) => self.settings.app(k),
            Who::Output(id) => self.settings.output(id),
        }
    }
    pub fn volume(&self) -> (f32, bool) {
        let id = self.output_targets().into_iter().next();
        id.and_then(|i| self.device(&i)).map_or((0.0, false), |d| (d.volume, d.muted))
    }
    pub fn input_volume(&self) -> (f32, bool) {
        self.input.as_deref().and_then(|i| self.device(i)).map_or((0.0, false), |d| (d.volume, d.muted))
    }
    /// Why effects can't work right now.
    pub fn problem(&self) -> Option<&'static str> {
        if self.demo {
            None
        } else if self.audio.is_none() {
            Some("Windows Audio isn't running.")
        } else if !self.audio.as_ref().is_some_and(|a| a.can_route()) {
            Some("This version of Windows can't send apps to another output, which effects need.")
        } else if self.spare.is_none() && !self.bad.is_empty() {
            Some("Windows doesn't let Amplura hear apps on a spare output here. Try another one in Settings, Outputs.")
        } else if self.spare.is_none() {
            Some("Effects need a second output that nothing plays on. A free virtual one, such as VB-CABLE, will do.")
        } else {
            None
        }
    }
    pub fn needs_engine(&self) -> bool {
        self.settings.group.is_some()
            || self.playing_on().is_some_and(|p| self.settings.output(&p).has_effects())
            || self.rows.iter().any(|r| self.settings.app(&r.key).has_effects())
    }

    // MARK: Changing

    pub fn touch(&mut self) {
        self.save_at.get_or_insert(now() + 600);
    }
    pub fn save(&mut self) {
        self.save_at = None;
        if self.settings != self.saved && !self.demo {
            write("settings.json", &self.settings);
            self.saved = self.settings.clone();
        }
    }
    fn set_journal(&mut self, f: impl FnOnce(&mut Journal)) {
        let mut j = self.journal.clone();
        f(&mut j);
        if j != self.journal {
            self.journal = j;
            if !self.demo {
                write("journal.json", &self.journal);
            }
        }
    }
    pub fn edit(&mut self, who: &Who, f: impl FnOnce(&mut SourceSettings)) {
        let (all, key) = match who {
            Who::App(k) => (&mut self.settings.apps, k),
            Who::Output(k) => (&mut self.settings.outputs, k),
        };
        let s = all.entry(key.clone()).or_default();
        let on = |s: &SourceSettings| s.spatial.as_ref().is_some_and(|x| x.on);
        let before = on(s);
        f(s);
        // The earbuds' own 3D audio on top of it would spoil both.
        if !before && on(s) && self.switch(Switch::SpatialAudio) == Some(true) {
            self.buds.change(Change::Switch(Switch::SpatialAudio, false), now());
        }
        self.touch();
        self.plan();
    }

    /// Reads everything about the sound again, after Windows said that something changed.
    pub fn sync(&mut self) {
        let Some(a) = &self.audio else {
            self.plan();
            return;
        };
        let before: Vec<String> = self.devices.iter().map(|d| d.id.clone()).collect();
        self.devices = a.devices(false);
        self.inputs = a.devices(true);
        self.output = a.default(false);
        self.input = a.default(true);
        self.sessions = a.sessions(&self.devices, false);
        let own = std::env::current_exe().map(|p| p.to_string_lossy().to_lowercase()).unwrap_or_default();
        self.sessions.retain(|s| s.key != own);
        let mics = a.sessions(&self.inputs, true);
        self.recording_apps = mics.iter().filter(|s| s.active && s.key != own && s.key != SYSTEM).map(|s| s.key.clone()).collect();
        self.recording_apps.dedup();
        // A device ID that's new is a reason to look for the preferred output, and a spare may work now.
        if before.len() != self.devices.len() || self.devices.iter().any(|d| !before.contains(&d.id)) {
            self.bad.clear();
            self.follow_order(&before);
        }
        self.read_sessions();
        self.list_rows();
        self.plan();
        let playing = self.output.as_deref().and_then(|o| self.device(o)).map(|d| d.name.clone());
        self.buds.choose(playing.as_deref(), now());
        self.start_configs();
    }

    fn follow_order(&mut self, before: &[String]) {
        if !self.settings.follow_order || before.is_empty() {
            return;
        }
        let best = self.settings.order.iter().find(|o| self.devices.iter().any(|d| d.id == **o)).cloned();
        let came = |id: &String| !before.contains(id);
        let gone = before.iter().any(|b| !self.devices.iter().any(|d| d.id == *b));
        if let Some(b) = best.filter(|b| (came(b) || gone) && self.output.as_ref() != Some(b)) {
            self.set_output(&b);
        }
    }

    /// Volumes and outputs changed in Windows' own mixer count here too.
    fn read_sessions(&mut self) {
        let Some(a) = &self.audio else { return };
        let mut given = HashMap::new();
        for s in &self.sessions {
            let id = (s.pid, s.device.clone());
            let known = self.given.get(&id);
            let changed = match known {
                Some((v, m)) => (s.volume - v).abs() > 0.004 || s.muted != *m,
                None => !self.settings.apps.contains_key(&s.key) && (s.volume < 0.996 || s.muted),
            };
            if changed && (known.is_none() || !self.ducked) && !self.mutes.contains_key(&s.key) {
                let e = self.settings.apps.entry(s.key.clone()).or_default();
                (e.volume, e.muted) = (s.volume as f64, s.muted);
                self.save_at.get_or_insert(now() + 600);
            }
            if known.is_none() && s.key != SYSTEM {
                let set = a.route(s.pid).filter(|r| Some(r) != self.spare.as_ref());
                let e = self.settings.app(&s.key);
                if e.route.is_none() && set.is_some() && !self.journal.parked.contains(&s.key) {
                    self.settings.apps.entry(s.key.clone()).or_default().route = set;
                }
            }
            given.insert(id, (s.volume, s.muted));
        }
        self.given = given;
    }

    fn list_rows(&mut self) {
        let Some(a) = &self.audio else { return };
        let mut keys: Vec<String> = self.sessions.iter().map(|s| s.key.clone()).chain(self.settings.favorites.iter().cloned()).collect();
        keys.sort();
        keys.dedup();
        let mut rows = vec![];
        for key in keys.into_iter().filter(|k| k != SYSTEM && !k.is_empty()) {
            let (name, path) = self
                .names
                .entry(key.clone())
                .or_insert_with(|| {
                    let path = a.program(&key).unwrap_or(key.clone());
                    (program_name(&path), path)
                })
                .clone();
            let mine = || self.sessions.iter().filter(|s| s.key == key);
            let stuck = mine().any(|s| self.stuck.contains(&s.pid));
            let peak = self.rows.iter().find(|r| r.key == key).map_or(0.0, |r| r.peak);
            let note = (stuck && self.settings.app(&key).has_effects()).then(|| "Restart it to hear its effects".to_string());
            rows.push(Row { name, path, playing: mine().any(|s| s.active), peak, note, key: key.clone() });
        }
        rows.sort_by_key(|r| r.name.to_lowercase());
        self.rows = rows;
    }

    /// Where an app's sound should end up.
    fn outputs_of(&self, s: &SourceSettings) -> Vec<String> {
        let place = |id: &String| -> Vec<String> {
            let m: Vec<String> = self.members(id).collect();
            if m.is_empty() && self.devices.iter().any(|d| d.id == *id) { vec![id.clone()] } else { m }
        };
        let own = s.route.as_ref().map(place).unwrap_or_default();
        if !own.is_empty() {
            return own;
        }
        self.playing_on().as_ref().map(place).unwrap_or_default()
    }

    fn choose_spare(&self, used: &BTreeSet<String>) -> Option<String> {
        let ok = |id: &str| !used.contains(id) && !self.bad.contains(id) && Some(id) != self.output.as_deref();
        if let Some(s) = self.settings.spare.as_ref().filter(|s| ok(s) && self.devices.iter().any(|d| d.id == **s)) {
            return Some(s.clone());
        }
        let rank = |d: &&Device| match d.look {
            Look::Virtual => 0,
            // Muted, a monitor is missed least.
            Look::Monitor => 1,
            _ if d.bluetooth => 3,
            _ => 2,
        };
        self.devices.iter().filter(|d| ok(&d.id)).min_by_key(rank).map(|d| d.id.clone())
    }

    /// Makes the sound match the settings: everything goes through here.
    pub fn plan(&mut self) {
        if self.audio.is_none() {
            return;
        }
        let duck = |app: &Self, key: &str, s: &SourceSettings| if app.ducked && s.steps_back && !app.recording_apps.iter().any(|k| k == key) { DUCKED } else { 1.0 };
        // First which processes Amplura has to play itself.
        let mut pids: BTreeMap<u32, (String, SourceSettings, Vec<String>)> = BTreeMap::new();
        for s in self.sessions.iter().filter(|s| s.key != SYSTEM && s.pid != 0 && !s.key.ends_with("\\explorer.exe")) {
            let set = self.settings.app(&s.key);
            let outputs = self.outputs_of(&set);
            let wanted = !set.leave_alone && (set.has_effects() || outputs.len() > 1 || self.output_has_effects(&outputs));
            if wanted && !outputs.is_empty() && !self.stuck.contains(&s.pid) {
                pids.insert(s.pid, (s.key.clone(), set, outputs));
            }
        }
        let used: BTreeSet<String> = pids.values().flat_map(|p| p.2.iter().cloned()).chain(self.sessions.iter().filter(|s| !pids.contains_key(&s.pid)).flat_map(|s| self.outputs_of(&self.settings.app(&s.key)))).collect();
        let can = self.audio.as_ref().is_some_and(|a| a.can_route());
        self.spare = can.then(|| self.choose_spare(&used)).flatten();
        if self.spare.is_none() {
            pids.clear();
        }
        // Listening to a process hears those it started too, so they come along instead of playing twice.
        let playing: Vec<u32> = self.sessions.iter().map(|s| s.pid).collect();
        self.stuck.retain(|p| playing.contains(p));
        if !pids.is_empty() && self.tree.0 != playing {
            self.tree = (playing, parents());
        }
        let parents = &self.tree.1;
        let covered = |pid: u32| {
            let (mut p, mut steps) = (pid, 0);
            while let Some(up) = parents.get(&p).filter(|_| steps < 32) {
                if pids.contains_key(up) {
                    return true;
                }
                (p, steps) = (*up, steps + 1);
            }
            false
        };
        let along: BTreeSet<u32> = self.sessions.iter().map(|s| s.pid).filter(|p| *p != 0 && covered(*p)).collect();
        let boost = self.settings.boost_gain();
        let down = |id: &str| self.device(id).map_or(0.0, |d| d.down as f64);
        let outputs: HashMap<String, ChainValues> = used.iter().map(|id| (id.clone(), self.output_settings(id).values(boost, down(id), true))).collect();
        let wants: Vec<Want> = pids
            .iter()
            .filter(|(pid, _)| !along.contains(pid))
            .map(|(pid, (key, set, outs))| {
                let twice = outs.iter().any(|o| outputs.get(o).is_some_and(|v| v.spatial != 0));
                let mut values = set.values(boost, 0.0, !twice);
                values.gain *= duck(self, key, set) as f32;
                if self.mutes.contains_key(key) {
                    values.gain = 0.0;
                }
                values.slow = self.slow.contains(key);
                Want { pid: *pid, values, outputs: outs.clone() }
            })
            .collect();

        // The spare is muted before anything goes there, and has its sound back when nothing does.
        let spare = if wants.is_empty() { None } else { self.spare.clone() };
        let to_mute = spare.clone().filter(|s| self.device(s).is_some_and(|d| d.look != Look::Virtual));
        if let Some(n) = to_mute.filter(|n| !self.journal.muted.contains(n) && !self.device(n).is_some_and(|d| d.muted)) {
            self.set_journal(|j| _ = j.muted.insert(n.clone()));
            self.audio.as_ref().unwrap().set_mute(&n, true);
        }
        self.release_spares(|id| used.contains(id));
        let parked: BTreeSet<u32> = wants.iter().map(|w| w.pid).chain(along).collect();
        let keys: Vec<String> = self.sessions.iter().filter(|s| parked.contains(&s.pid)).map(|s| s.key.clone()).collect();
        self.set_journal(|j| j.parked.extend(keys));
        if !wants.is_empty() && self.guard.is_none() && !cfg!(test) {
            self.guard = std::env::current_exe().ok().and_then(|e| std::process::Command::new(e).arg("--guard").arg(std::process::id().to_string()).spawn().ok());
        }

        let a = self.audio.as_ref().unwrap();
        // Coming back, an app moves before Amplura stops playing it; going, Amplura listens first.
        let leaving: Vec<&Session> = self.sessions.iter().filter(|s| s.key != SYSTEM && s.pid != 0 && !parked.contains(&s.pid)).collect();
        let mut back = vec![];
        for s in &leaving {
            let set = self.settings.app(&s.key);
            // An app that's left alone keeps what Windows has for it, unless it was parked.
            let was = self.journal.parked.contains(&s.key);
            if was || (!set.leave_alone && set.route.is_some()) {
                let route = set.route.as_ref().and_then(|r| if self.devices.iter().any(|d| d.id == *r) { Some(r.clone()) } else { self.members(r).next() });
                a.set_route(s.pid, route.as_deref());
                back.push(s.key.clone());
            }
        }
        self.engine.apply(&wants, &outputs);
        if let Some(spare) = &spare {
            parked.iter().for_each(|p| a.set_route(*p, Some(spare)));
        }
        for s in &self.sessions {
            let set = self.settings.app(&s.key);
            let (v, m) = if parked.contains(&s.pid) && Some(&s.device) == spare.as_ref() {
                (1.0, false)
            } else if set.leave_alone {
                continue;
            } else {
                ((set.volume.min(1.0) * duck(self, &s.key, &set)) as f32, set.muted || self.mutes.contains_key(&s.key))
            };
            s.set_volume(v);
            s.set_mute(m);
            self.given.insert((s.pid, s.device.clone()), (v, m));
        }
        // `Session` says how it was when it was read, so it's compared with that next time as well.
        for s in &mut self.sessions {
            if let Some((v, m)) = self.given.get(&(s.pid, s.device.clone())) {
                (s.volume, s.muted) = (*v, *m);
            }
        }
        let still: BTreeSet<String> = self.sessions.iter().filter(|s| parked.contains(&s.pid)).map(|s| s.key.clone()).collect();
        self.set_journal(|j| back.iter().filter(|k| !still.contains(*k)).for_each(|k| _ = j.parked.remove(k)));
        if self.journal.muted.iter().any(|m| Some(m) != spare.as_ref()) {
            self.release_at.get_or_insert(now() + 700); // an app takes a moment to leave
        }
        self.unheard.retain(|p, _| wants.iter().any(|w| w.pid == *p));
        for w in &wants {
            self.unheard.entry(w.pid).or_insert(0);
        }
        self.wants = wants;
    }

    /// Gives former spares their sound back, except the one in use.
    fn release_spares(&mut self, which: impl Fn(&str) -> bool) {
        let used = if self.wants.is_empty() { None } else { self.spare.clone() };
        let over: Vec<String> = self.journal.muted.iter().filter(|m| Some(*m) != used.as_ref() && which(m)).cloned().collect();
        for id in &over {
            self.audio.as_ref().inspect(|a| a.set_mute(id, false));
            self.devices.iter_mut().filter(|d| d.id == *id).for_each(|d| d.muted = false);
        }
        self.set_journal(|j| j.muted.retain(|m| !over.contains(m)));
    }

    fn output_settings(&self, id: &str) -> SourceSettings {
        // On a group, the group's effects count for each of its outputs.
        match self.playing_on() {
            Some(g) if g != id && self.members(&g).any(|m| m == id) => self.settings.output(&g),
            _ => self.settings.output(id),
        }
    }
    fn output_has_effects(&self, ids: &[String]) -> bool {
        ids.iter().any(|o| self.output_settings(o).has_effects())
    }

    /// Notices when parked sound isn't heard, or an app stayed where it was.
    fn check_engine(&mut self) {
        let t = now();
        let mut again = self.engine.drop_broken();
        for pid in self.engine.failed() {
            // The program closed, or Windows doesn't allow it, as for protected sound.
            again |= self.stuck.insert(pid);
        }
        let spare = self.spare.clone().unwrap_or_default();
        for w in &self.wants {
            let mine = || self.sessions.iter().filter(|s| s.pid == w.pid && s.active);
            if self.engine.heard(w.pid) {
                self.unheard.remove(&w.pid);
            } else if let Some(n) = self.unheard.get_mut(&w.pid) {
                *n = if mine().any(|s| s.device == spare && s.peak() > 0.001) { *n + 1 } else { 0 };
                if *n > 8 {
                    self.bad.insert(spare.clone());
                    again = true;
                }
            }
            if mine().any(|s| s.device != spare) && !mine().any(|s| s.device == spare) {
                let since = *self.astray.entry(w.pid).or_insert(t);
                if t > since + 2500 {
                    again |= self.stuck.insert(w.pid);
                }
            } else {
                self.astray.remove(&w.pid);
            }
        }
        if again {
            self.retry_at.get_or_insert(t + 500);
        } else {
            self.engine.connect(&self.wants);
        }
    }

    // MARK: Time

    /// How long until `tick` has something to do; None if nothing is waiting.
    pub fn wait(&self) -> Option<u64> {
        let t = now();
        let engine = (!self.engine.is_idle()).then_some(t + if self.unheard.is_empty() { 1000 } else { 250 });
        let call = self.call_since.filter(|_| !self.ducked).map(|c| c + 1000).or(self.call_over.map(|c| c + 2000));
        let recorder = self.recorder.as_ref().map(|_| t + 1000);
        let next = [engine, call, recorder, self.save_at, self.retry_at, self.release_at, self.buds.due(), self.mutes.values().min().copied()].into_iter().flatten().min()?;
        Some(next.saturating_sub(t).clamp(15, 60_000))
    }

    /// Returns whether the panel has to be drawn again.
    pub fn tick(&mut self) -> bool {
        let t = now();
        let mut draw = false;
        if self.save_at.is_some_and(|s| s <= t) {
            self.save();
        }
        if !self.demo && !self.engine.is_idle() {
            self.check_engine();
        }
        if self.retry_at.is_some_and(|r| r <= t) {
            self.retry_at = None;
            self.sync();
            draw = true;
        }
        if self.release_at.is_some_and(|r| r <= t) {
            self.release_at = None;
            self.release_spares(|_| true);
        }
        let over: Vec<String> = self.mutes.iter().filter(|(_, u)| **u <= t).map(|(k, _)| k.clone()).collect();
        if !over.is_empty() {
            for k in over {
                self.mutes.remove(&k);
                self.slow.insert(k);
            }
            self.plan();
            draw = true;
        }
        // Nothing is left to put right after a crash, so nobody has to watch for one.
        if self.wants.is_empty() && self.journal.muted.is_empty() {
            if let Some(mut g) = self.guard.take() {
                g.kill().ok();
                g.wait().ok();
            }
        }
        draw |= self.watch_call(t);
        let quit = self.recorded.is_some_and(|p| !self.sessions.iter().any(|s| s.pid == p));
        if self.recorder.as_ref().is_some_and(|r| r.is_over() || quit) {
            self.stop_recording();
        }
        draw |= self.recorder.is_some();
        self.buds.tick(t);
        draw
    }

    fn watch_call(&mut self, t: u64) -> bool {
        let on = self.settings.duck && !self.recording_apps.is_empty() && !self.demo;
        if on {
            self.call_over = None;
            let since = *self.call_since.get_or_insert(t);
            if !self.ducked && t >= since + 1000 {
                // What the volume was is saved first, in case the app is gone before the call is over.
                for s in &self.sessions {
                    let v = s.volume as f64;
                    self.settings.apps.entry(s.key.clone()).or_insert_with(|| SourceSettings { volume: v, muted: s.muted, ..Default::default() });
                }
                write("settings.json", &self.settings);
                self.ducked = true;
                self.plan();
                return true;
            }
        } else if self.call_since.is_some() {
            let since = *self.call_over.get_or_insert(t);
            if !self.ducked || t >= since + 2000 {
                (self.call_since, self.call_over) = (None, None);
                self.ducked = false;
                self.plan();
                return true;
            }
        }
        false
    }

    /// The bars next to the apps, while the panel is open.
    pub fn meters(&mut self) -> bool {
        if self.demo {
            return false;
        }
        let Some(a) = &self.audio else { return false };
        let mut moved = false;
        let mut fall = |old: &mut f32, new: f32| {
            let v = if new > *old { new } else if *old < 0.003 { 0.0 } else { (*old * 0.8).max(new) };
            moved |= (v - *old).abs() > 0.002;
            *old = v;
        };
        for r in &mut self.rows {
            let mine = self.sessions.iter().filter(|s| s.key == r.key && s.active);
            let peak = mine.map(|s| self.engine.peak(s.pid).unwrap_or_else(|| s.peak())).fold(0.0, f32::max);
            fall(&mut r.peak, peak);
        }
        fall(&mut self.output_peak, self.output.as_deref().map_or(0.0, |o| a.peak(o)));
        moved
    }

    // MARK: Doing

    pub fn say(&mut self, text: impl Into<String>) {
        self.message = Some(text.into());
    }

    fn set_output(&mut self, id: &str) {
        if self.settings.groups.iter().any(|g| g.id == id) {
            self.settings.group = Some(id.into());
            let first = self.members(id).next();
            if let (Some(a), Some(m)) = (&self.audio, first) {
                a.set_default(&m);
                self.output = Some(m);
            }
        } else {
            self.settings.group = None;
            if let Some(a) = &self.audio {
                a.set_default(id);
            }
            self.output = Some(id.into());
        }
        self.touch();
        self.plan();
    }

    fn output_targets(&self) -> Vec<String> {
        let Some(p) = self.playing_on() else { return vec![] };
        let m: Vec<String> = self.members(&p).collect();
        if m.is_empty() { vec![p] } else { m }
    }
    pub fn set_volume(&mut self, v: f32) {
        for id in self.output_targets() {
            if let Some(a) = &self.audio {
                a.set_volume(&id, v);
            }
            // Turning it up says that something should be heard; turning it down doesn't.
            if let Some(d) = self.devices.iter_mut().find(|d| d.id == id) {
                if d.muted && v > d.volume {
                    d.muted = false;
                    self.audio.as_ref().inspect(|a| a.set_mute(&id, false));
                }
                d.volume = v.clamp(0.0, 1.0);
            }
        }
        if self.playing_on().is_some_and(|p| self.settings.output(&p).full_sound) {
            self.sync(); // how much bass depends on the volume
        }
    }
    fn mute_output(&mut self) {
        let m = !self.volume().1;
        for id in self.output_targets() {
            self.audio.as_ref().inspect(|a| a.set_mute(&id, m));
            self.devices.iter_mut().filter(|d| d.id == id).for_each(|d| d.muted = m);
        }
        self.say(if m { "Muted" } else { "Sound on" });
    }
    fn mute_input(&mut self) {
        let Some(id) = self.input.clone() else { return };
        let m = !self.input_volume().1;
        self.audio.as_ref().inspect(|a| a.set_mute(&id, m));
        self.inputs.iter_mut().filter(|d| d.id == id).for_each(|d| d.muted = m);
        self.say(if m { "Microphone muted" } else { "Microphone on" });
    }

    pub fn slide(&mut self, s: &Slide, v: f32) {
        let x = v as f64;
        match s {
            Slide::Output => self.set_volume(v),
            Slide::Input => {
                if let Some(id) = self.input.clone() {
                    self.audio.as_ref().inspect(|a| a.set_volume(&id, v));
                    self.inputs.iter_mut().filter(|d| d.id == id).for_each(|d| d.volume = v);
                }
            }
            Slide::App(k) => {
                self.mutes.remove(k);
                self.slow.remove(k);
                self.edit(&Who::App(k.clone()), |s| (s.volume, s.muted) = (x, s.muted && x == 0.0))
            }
            Slide::Band(w, i) => self.edit(w, |s| {
                s.equalizer.gains[*i] = ((x * 24.0 - 12.0) * 2.0).round() / 2.0;
                (s.equalizer.on, s.equalizer.preset) = (true, None);
            }),
            Slide::Width(w) => self.edit(w, |s| s.width = Some((x * 40.0).round() / 20.0)),
            Slide::Balance(w) => self.edit(w, |s| {
                let b = x * 2.0 - 1.0;
                s.balance = Some(if b.abs() < 0.04 { 0.0 } else { b });
            }),
            Slide::Spatial(w) => self.edit(w, |s| s.spatial.get_or_insert_with(Default::default).amount = x),
            Slide::Bass3D(w) => self.edit(w, |s| s.spatial.get_or_insert_with(Default::default).bass = ((x * 24.0 - 12.0) * 2.0).round() / 2.0),
            Slide::BudsBand(i) => {
                let Some(c) = self.buds.state().and_then(|s| s.custom.iter().find(|c| Some(c.id) == s.eq)) else { return };
                let mut gains: Vec<i32> = c.bands.iter().map(|b| b.1).collect();
                gains[*i] = (c.min as f32 + v * (c.max - c.min) as f32).round() as i32;
                self.buds.change(Change::CustomEq(gains), now());
            }
            Slide::BudsBass => {
                let (low, high) = self.buds.driver.as_ref().map_or((-5, 5), |d| d.bass_range());
                self.buds.change(Change::Bass((low as f32 + v * (high - low) as f32).round() as i32), now());
            }
            Slide::Prompt => self.buds.change(Change::Prompt((1.0 + v * 9.0).round() as u8), now()),
        }
    }

    /// Everything a click, a menu, a shortcut or a link can do. What needs the window is left to it.
    pub fn act(&mut self, act: Act) {
        match act {
            Act::Page(p) => {
                self.typing = None;
                self.learning = None;
                self.page = p;
            }
            Act::Big => {
                self.settings.big = !self.settings.big;
                self.touch();
            }
            Act::Pin => self.pinned = !self.pinned,
            Act::Expand(w) => {
                self.bands = None;
                self.open = if self.open.as_ref() == Some(&w) { None } else { Some(w) };
            }
            Act::ShowBands(w) => self.bands = if self.bands == w { None } else { w },
            Act::ShowBuds => self.bands_buds = !self.bands_buds,
            Act::Output(id) => self.set_output(&id),
            Act::Input(id) => {
                self.audio.as_ref().inspect(|a| a.set_default(&id));
                self.input = Some(id);
            }
            Act::MuteOutput => self.mute_output(),
            Act::MuteInput => self.mute_input(),
            Act::Route(key, to) => {
                if to.is_none() {
                    // Also when it isn't running: it goes back as soon as it's seen.
                    self.set_journal(|j| _ = j.parked.insert(key.clone()));
                }
                if let Some(id) = &to {
                    let name = self.title(id);
                    self.settings.known.insert(id.clone(), name);
                }
                self.edit(&Who::App(key), |s| s.route = to)
            }
            Act::MuteFor(key, seconds) => {
                if seconds == 0 {
                    self.mutes.remove(&key);
                } else {
                    self.mutes.insert(key, now() + seconds * 1000);
                }
                self.plan();
            }
            Act::Set(w, f) => {
                if let Who::App(k) = &w {
                    self.slow.remove(k);
                }
                self.edit(&w, f)
            }
            Act::SetTo(w, v, f) => self.edit(&w, |s| f(s, v)),
            Act::Copy(from, to) => {
                let f = self.get(&from);
                self.edit(&to, |s| {
                    *s = SourceSettings { volume: s.volume, muted: s.muted, route: s.route.clone(), steps_back: s.steps_back, leave_alone: s.leave_alone, ..f }
                })
            }
            Act::Reset(w) => {
                if let Who::App(k) = &w {
                    self.set_journal(|j| _ = j.parked.insert(k.clone()));
                }
                self.edit(&w, |s| *s = Default::default())
            }
            Act::Preset(w, p) => self.edit(&w, |s| s.equalizer.load(&p)),
            Act::DeletePreset(n) => {
                self.settings.presets.retain(|p| p.name != n);
                self.touch();
            }
            Act::Settings(f) => {
                f(&mut self.settings);
                self.after_settings();
            }
            Act::SettingsTo(v, f) => {
                f(&mut self.settings, &v);
                self.after_settings();
            }
            Act::Type(f, text) => self.typing = Some((f, text)),
            Act::Typed => self.typed(),
            Act::NewGroup => {
                let members: Vec<String> = self.devices.iter().filter(|d| d.look != Look::Virtual).take(2).map(|d| d.id.clone()).collect();
                let id = format!("group-{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis()));
                self.settings.groups.push(OutputGroup { id, name: "New group".into(), members });
                self.touch();
            }
            Act::StartConfig(i) => self.start_config(i),
            Act::SaveConfig(i) => {
                if let Some(c) = self.settings.configs.get(i).cloned() {
                    self.settings.configs[i] = QuickConfig { start: c.start, ..self.capture(c.name) };
                    self.touch();
                }
            }
            Act::DeleteConfig(i) => {
                if i < self.settings.configs.len() {
                    let c = self.settings.configs.remove(i);
                    self.settings.shortcuts.remove(&format!("config:{}", c.name));
                    (self.shortcuts_changed, self.save_at) = (true, Some(now()));
                }
            }
            Act::ConfigWhen(i, s) => {
                if let Some(c) = self.settings.configs.get_mut(i) {
                    c.start = s;
                    self.touch();
                }
            }
            Act::Record(key) => self.record(key),
            Act::StopRecording => self.stop_recording(),
            Act::Shortcut(id) => {
                self.learning = if self.learning.as_ref() == Some(&id) { None } else { Some(id) };
                self.shortcuts_changed = true;
            }
            Act::Buds(c) => self.buds.change(c, now()),
            Act::Pair(address) => {
                let p = self.buds.pairs.iter().find(|p| p.address == address).cloned();
                self.buds.pick(p, now());
            }
            Act::Move(address, here) => self.buds.move_sound(address, here, now()),
            Act::Reconnect => self.buds.reconnect(now()),
            Act::StopGestures(stop) => self.stop_gestures(stop),
            Act::ResetAll => {
                let keep = std::mem::take(&mut self.settings);
                self.settings = Settings { presets: keep.presets, configs: keep.configs, names: keep.names, known: keep.known, groups: keep.groups, shortcuts: keep.shortcuts, order: keep.order, spare: keep.spare, ..Default::default() };
                self.mutes.clear();
                self.plan();
                self.audio.as_ref().inspect(|a| a.clear_routes());
                self.set_journal(|j| j.parked.clear());
                self.touch();
                self.say("Everything is as Windows plays it");
            }
            _ => {} // the window's
        }
    }

    fn after_settings(&mut self) {
        self.bad.clear();
        self.stuck.clear();
        self.shortcuts_changed = true;
        self.touch();
        self.plan();
    }

    fn typed(&mut self) {
        let Some((field, text)) = self.typing.take() else { return };
        let text = text.trim().to_string();
        match field {
            Field::Search => self.typing = Some((Field::Search, text)),
            Field::Rename(id) => {
                if text.is_empty() {
                    self.settings.names.remove(&id);
                } else {
                    self.settings.names.insert(id, text);
                }
            }
            Field::Group(id) if !text.is_empty() => self.settings.groups.iter_mut().filter(|g| g.id == id).for_each(|g| g.name = text.clone()),
            Field::Preset(w) => {
                let name = self.settings.free_preset_name(&text);
                let gains = self.get(&w).equalizer.gains;
                self.settings.presets.push(EqChoice { name: name.clone(), gains });
                self.edit(&w, |s| s.equalizer.preset = Some(name));
            }
            Field::Config => {
                let base = if text.is_empty() { "My setup".to_string() } else { text };
                let taken = |n: &str| self.settings.configs.iter().any(|c| c.name.eq_ignore_ascii_case(n));
                let name = std::iter::once(base.clone()).chain((2..).map(|i| format!("{base} {i}"))).find(|n| !taken(n)).unwrap();
                let c = self.capture(name.clone());
                self.settings.configs.push(c);
                self.say(format!("Saved \u{201C}{name}\u{201D}"));
            }
            _ => {}
        }
        self.touch();
    }

    // MARK: Quick configs

    fn capture(&self, name: String) -> QuickConfig {
        QuickConfig {
            name, output: self.playing_on(), output_volume: Some(self.volume().0 as f64), input: self.input.clone(), input_volume: Some(self.input_volume().0 as f64),
            apps: self.settings.apps.clone(), outputs: self.settings.outputs.clone(), start: None,
        }
    }

    pub fn start_config(&mut self, i: usize) {
        let Some(c) = self.settings.configs.get(i).cloned() else { return };
        // Apps that had an output and don't in this config go back to the PC's.
        let back: Vec<String> = self.settings.apps.iter().filter(|(k, s)| s.route.is_some() && c.apps.get(*k).is_none_or(|n| n.route.is_none())).map(|(k, _)| k.clone()).collect();
        self.set_journal(|j| j.parked.extend(back));
        (self.settings.apps, self.settings.outputs) = (c.apps, c.outputs);
        self.mutes.clear();
        if let Some(o) = c.output.filter(|o| self.is_there(o)) {
            self.set_output(&o);
            if let Some(v) = c.output_volume {
                self.set_volume(v as f32);
            }
        }
        if let Some(id) = c.input.filter(|id| self.inputs.iter().any(|d| d.id == *id)) {
            self.act(Act::Input(id));
            if let Some(v) = c.input_volume {
                self.slide(&Slide::Input, v as f32);
            }
        }
        self.touch();
        self.plan();
        self.say(c.name);
    }

    /// Starts the config that waits for an output or an app, once each time that comes.
    fn start_configs(&mut self) {
        let met = |s: &Start| match s {
            Start::Output(id) => self.output.as_ref() == Some(id),
            Start::App(k) => self.sessions.iter().any(|s| s.key == *k),
        };
        let due = self.settings.configs.iter().position(|c| c.start.as_ref().is_some_and(met));
        let name = due.map(|i| self.settings.configs[i].name.clone());
        if name != self.started {
            self.started = name;
            if let Some(i) = due {
                self.start_config(i);
            }
        }
    }

    // MARK: Recording

    fn record(&mut self, key: Option<String>) {
        if self.recorder.is_some() {
            return self.stop_recording();
        }
        let dir = PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join("Music").join("Amplura");
        std::fs::create_dir_all(&dir).ok();
        let (what, name) = match &key {
            Some(k) => {
                let pid = self.sessions.iter().filter(|s| s.key == *k).max_by_key(|s| s.active).map(|s| s.pid);
                let Some(pid) = pid else { return self.say("It has to play something first") };
                self.recorded = Some(pid);
                (What::App(pid), self.name_of(&Who::App(k.clone())))
            }
            None => {
                let Some(o) = self.output.clone() else { return };
                self.recorded = None;
                (What::Output(o.clone()), self.title(&o))
            }
        };
        let safe: String = name.chars().map(|c| if "\\/:*?\"<>|".contains(c) || c.is_control() { '-' } else { c }).collect();
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        let path = dir.join(format!("{safe} {:04}-{:02}-{:02} {:02}.{:02}.{:02}.wav", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond));
        match Recorder::start(what, path) {
            Ok(r) => self.recorder = Some(r),
            Err(_) => self.say("Windows doesn't allow this recording"),
        }
    }

    pub fn stop_recording(&mut self) {
        let Some(r) = self.recorder.take() else { return };
        let path = r.path.clone();
        if r.finish() {
            self.say(format!("Saved {} in Music", path.file_name().unwrap_or_default().to_string_lossy()));
        } else {
            std::fs::remove_file(path).ok();
            self.say("The recording didn't work");
        }
    }

    // MARK: Earbuds

    pub fn on_buds(&mut self) {
        if self.buds.read_news(now()) {
            let playing = self.output.as_deref().and_then(|o| self.device(o)).map(|d| d.name.clone());
            self.buds.choose(playing.as_deref(), now());
        }
        if let Some(m) = self.buds.driver.as_mut().and_then(|d| d.state_mut().message.take()) {
            self.say(m);
        }
        // Once at 20% and once at 10%, and again only after they were charged.
        let Some(p) = &self.buds.current else { return };
        let (address, name) = (p.address, p.name.clone());
        let Some(level) = self.buds.state().and_then(|s| s.lowest()) else { return };
        let step = if level <= 10 { 2 } else if level <= 20 { 1 } else { 0 };
        let old = self.warned.get(&address).copied().unwrap_or(0);
        if step > old && self.settings.low_battery {
            self.balloon = Some((name, format!("{level}% battery left")));
        }
        if step > old || level > 25 {
            self.warned.insert(address, step);
        }
    }

    fn stop_gestures(&mut self, stop: bool) {
        let Some(key) = self.buds.current.as_ref().map(|p| p.key()) else { return };
        let Some(d) = &self.buds.driver else { return };
        let mut change = vec![];
        if stop {
            let g = &d.state().gestures;
            self.settings.paused_gestures.insert(key, g.iter().map(|((s, n), v)| (format!("{}{n}", *s as u8), *v)).collect());
            for (side, n) in g.keys() {
                if let Some(none) = d.actions(*n).first() {
                    change.push((*side, *n, none.0));
                }
            }
        } else if let Some(old) = self.settings.paused_gestures.remove(&key) {
            for (k, v) in old {
                let b = k.as_bytes();
                if b.len() == 2 {
                    change.push((if b[0] == b'1' { Side::Left } else { Side::Right }, b[1] - b'0', v));
                }
            }
        }
        self.touch();
        self.buds.change(Change::Gestures(change), now());
    }
    pub fn gestures_stopped(&self) -> bool {
        self.buds.current.as_ref().is_some_and(|p| self.settings.paused_gestures.contains_key(&p.key()))
    }

    /// Off, transparency, ANC, and round again.
    fn next_noise(&mut self) {
        let Some(d) = &self.buds.driver else { return };
        let modes = d.noise_modes();
        let Some(i) = d.state().mode.and_then(|m| modes.iter().position(|x| *x == m)) else { return };
        let next = modes[(i + 1) % modes.len()];
        self.buds.change(Change::Noise(next, None), now());
        self.say(if next == Noise::Off { "Noise control off" } else { next.title() });
    }

    // MARK: Shortcuts and links

    pub const SHORTCUTS: [(&'static str, &'static str); 10] = [
        ("panel", "Open the panel"),
        ("mute", "Mute the PC"),
        ("mic", "Mute the microphone"),
        ("next", "Next output"),
        ("boost", "Boost the output"),
        ("front_up", "Front app louder"),
        ("front_down", "Front app quieter"),
        ("front_mute", "Mute the front app"),
        ("noise", "Earbuds' noise control"),
        ("record", "Start or stop recording"),
    ];

    pub fn shortcut(&mut self, id: &str, front: Option<u32>) {
        let front = front.map(|p| process_path(p).to_lowercase()).filter(|k| self.rows.iter().any(|r| r.key == *k));
        match (id, front) {
            ("mute", _) => self.mute_output(),
            ("mic", _) => self.mute_input(),
            ("next", _) => {
                let all: Vec<String> = self.choices().into_iter().filter(|c| !self.journal.muted.contains(c)).collect();
                let i = self.playing_on().and_then(|p| all.iter().position(|c| *c == p)).map_or(0, |i| i + 1);
                if let Some(n) = all.get(i % all.len().max(1)).cloned() {
                    self.set_output(&n);
                    self.say(self.title(&n));
                }
            }
            ("boost", _) => {
                if let Some(o) = self.playing_on() {
                    self.edit(&Who::Output(o.clone()), |s| s.boost = !s.boost);
                    self.say(if self.settings.output(&o).boost { "Boost on" } else { "Boost off" });
                }
            }
            ("front_up" | "front_down", Some(k)) => {
                let s = self.settings.app(&k);
                let v = (s.volume + if id == "front_up" { 0.05 } else { -0.05 }).clamp(0.0, 1.0);
                self.slide(&Slide::App(k.clone()), v as f32);
                self.say(format!("{}  {:.0}%", self.name_of(&Who::App(k.clone())), self.settings.app(&k).level() * 100.0));
            }
            ("front_mute", Some(k)) => {
                self.edit(&Who::App(k.clone()), |s| s.muted = !s.muted);
                let m = self.settings.app(&k).muted;
                self.say(format!("{} {}", self.name_of(&Who::App(k)), if m { "muted" } else { "on" }));
            }
            ("noise", _) => self.next_noise(),
            ("record", _) => {
                self.record(None);
                if self.recorder.is_some() {
                    self.say("Recording\u{2026}");
                }
            }
            (id, _) => {
                if let Some(i) = id.strip_prefix("config:").and_then(|n| self.settings.configs.iter().position(|c| c.name == n)) {
                    self.start_config(i);
                } else if id.starts_with("front") {
                    self.say("The app in front doesn't play anything");
                }
            }
        }
    }

    /// Returns whether the panel should open.
    pub fn link(&mut self, link: Link) -> bool {
        let app = |a: &Self, n: &str| a.rows.iter().find(|r| r.name.eq_ignore_ascii_case(n) || r.key.ends_with(&format!("\\{}.exe", n.to_lowercase()))).map(|r| r.key.clone());
        match link {
            Link::Panel => return true,
            Link::Mute(None) => self.mute_output(),
            Link::Volume(None, v) => self.set_volume(v as f32),
            Link::Mute(Some(n)) => {
                if let Some(k) = app(self, &n) {
                    self.edit(&Who::App(k), |s| s.muted = !s.muted);
                }
            }
            Link::Volume(Some(n), v) => {
                if let Some(k) = app(self, &n) {
                    self.slide(&Slide::App(k), v as f32);
                }
            }
            Link::Config(n) => {
                if let Some(i) = self.settings.configs.iter().position(|c| c.name.eq_ignore_ascii_case(&n)) {
                    self.start_config(i);
                }
            }
            Link::Output(n) => {
                if let Some(id) = self.choices().into_iter().find(|c| self.title(c).eq_ignore_ascii_case(&n)) {
                    self.set_output(&id);
                }
            }
        }
        false
    }

    // MARK: The end

    /// Programs that aren't running but that Windows would still play on the spare output.
    pub fn left_behind(&self) -> Vec<String> {
        self.journal.parked.iter().filter(|k| !self.sessions.iter().any(|s| s.key == **k)).map(|k| program_name(k)).collect()
    }

    /// Gives all sound back to Windows. `clear`: also for programs that aren't running.
    pub fn finish(&mut self, clear: bool) {
        self.stop_recording();
        self.save();
        if self.demo {
            return;
        }
        if clear {
            self.audio.as_ref().inspect(|a| a.clear_routes());
        }
        // Without effects or groups, the plan puts everything where Windows can play it alone.
        self.settings.apps.values_mut().for_each(|s| s.bypass = true);
        self.settings.outputs.clear();
        self.settings.group = None;
        let groups: Vec<String> = self.settings.groups.drain(..).map(|g| g.id).collect();
        self.settings.apps.values_mut().filter(|s| s.route.as_ref().is_some_and(|r| groups.contains(r))).for_each(|s| s.route = None);
        self.ducked = false;
        self.mutes.clear();
        self.plan();
        if !self.journal.muted.is_empty() {
            std::thread::sleep(std::time::Duration::from_millis(if cfg!(test) { 0 } else { 500 }));
            self.release_spares(|_| true);
        }
        if let Some(mut g) = self.guard.take() {
            g.kill().ok();
        }
        if clear {
            self.set_journal(|j| j.parked.clear());
        }
        self.audio = None;
    }

    // MARK: Demo

    fn show_demo(&mut self) {
        let d = |id: &str, name: &str, look, bluetooth, volume| Device { id: id.into(), name: name.into(), look, bluetooth, volume, muted: false, down: 0.0 };
        self.devices = vec![
            d("buds", "Headphones (OnePlus Buds 4)", Look::Headphones, true, 0.62),
            d("speakers", "Speakers (Realtek Audio)", Look::Speakers, false, 0.4),
            d("monitor", "Studio Monitor", Look::Monitor, false, 0.5),
        ];
        self.inputs = vec![d("mic", "Microphone Array", Look::Microphone, false, 0.7)];
        (self.output, self.input) = (Some("buds".into()), Some("mic".into()));
        self.settings.groups = vec![OutputGroup { id: "g".into(), name: "Speakers + Monitor".into(), members: vec!["speakers".into(), "monitor".into()] }];
        let row = |name: &str, playing, peak| Row { key: name.to_lowercase(), name: name.into(), path: String::new(), playing, peak, note: None };
        self.rows = vec![row("Discord", true, 0.05), row("Firefox", true, 0.12), row("Game", false, 0.0), row("Spotify", true, 0.7)];
        self.recording_apps = vec!["discord".into()];
        self.output_peak = 0.5;
        let mut eq = Equalizer::default();
        eq.load(&EqChoice { name: PRESETS[2].0.into(), gains: PRESETS[2].1 });
        self.settings.apps = [
            ("spotify".to_string(), SourceSettings { volume: 0.8, times: 2, boost: true, equalizer: eq, even: Some(2), width: Some(1.3), ..Default::default() }),
            ("firefox".to_string(), SourceSettings { volume: 0.45, route: Some("speakers".into()), ..Default::default() }),
        ]
        .into();
        self.settings.outputs = [("buds".to_string(), SourceSettings { spatial: Some(Default::default()), ..Default::default() })].into();
        self.settings.configs = vec![QuickConfig { name: "Movie night".into(), ..Default::default() }];
        self.settings.big = true;
        self.spare = Some("monitor".into());
        self.buds.demo();
    }

    pub fn target(&self) -> Target {
        self.target
    }
    pub fn switch(&self, s: Switch) -> Option<bool> {
        self.buds.state()?.switches.get(&s).copied()
    }
}

/// Which process started which.
fn parents() -> HashMap<u32, u32> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    let mut out = HashMap::new();
    unsafe {
        let Ok(h) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(h, &mut e).is_ok();
        while more {
            if e.th32ProcessID != e.th32ParentProcessID && e.th32ParentProcessID != 0 {
                out.insert(e.th32ProcessID, e.th32ParentProcessID);
            }
            more = Process32NextW(h, &mut e).is_ok();
        }
        CloseHandle(h).ok();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    /// A PC with programs that play. A program that's sent elsewhere moves there at once.
    #[derive(Default)]
    struct Pc {
        devices: Vec<Device>,
        default: String,
        apps: Vec<(u32, String)>,
        volumes: HashMap<(u32, String), Rc<Cell<(f32, bool)>>>,
        routes: HashMap<u32, String>,
        mics: Vec<(u32, String)>,
        stubborn: bool,
        log: Vec<String>,
    }
    #[derive(Clone)]
    struct Fake(Rc<RefCell<Pc>>);
    impl Sound for Fake {
        fn can_route(&self) -> bool {
            true
        }
        fn devices(&self, input: bool) -> Vec<Device> {
            if input { vec![] } else { self.0.borrow().devices.clone() }
        }
        fn default(&self, input: bool) -> Option<String> {
            (!input).then(|| self.0.borrow().default.clone())
        }
        fn set_default(&self, id: &str) {
            self.0.borrow_mut().default = id.into();
        }
        fn set_volume(&self, id: &str, v: f32) {
            self.0.borrow_mut().devices.iter_mut().filter(|d| d.id == id).for_each(|d| d.volume = v);
        }
        fn set_mute(&self, id: &str, m: bool) {
            let mut p = self.0.borrow_mut();
            p.log.push(format!("mute {id} {m}"));
            p.devices.iter_mut().filter(|d| d.id == id).for_each(|d| d.muted = m);
        }
        fn peak(&self, _: &str) -> f32 {
            0.0
        }
        fn sessions(&self, _: &[Device], input: bool) -> Vec<Session> {
            let mut p = self.0.borrow_mut();
            if input {
                return p.mics.iter().map(|(pid, k)| Session::fake(*pid, k, "mic", Default::default())).collect();
            }
            let apps = p.apps.clone();
            apps.iter()
                .map(|(pid, k)| {
                    let at = p.routes.get(pid).filter(|_| !p.stubborn).cloned().unwrap_or(p.default.clone());
                    let v = p.volumes.entry((*pid, at.clone())).or_insert_with(|| Rc::new(Cell::new((1.0, false)))).clone();
                    Session::fake(*pid, k, &at, v)
                })
                .collect()
        }
        fn program(&self, key: &str) -> Option<String> {
            Some(key.into())
        }
        fn route(&self, pid: u32) -> Option<String> {
            self.0.borrow().routes.get(&pid).cloned()
        }
        fn set_route(&self, pid: u32, to: Option<&str>) {
            let mut p = self.0.borrow_mut();
            if p.routes.get(&pid).map(String::as_str) != to {
                p.log.push(format!("route {pid} {}", to.unwrap_or("-")));
            }
            match to {
                Some(t) => drop(p.routes.insert(pid, t.into())),
                None => drop(p.routes.remove(&pid)),
            }
        }
        fn clear_routes(&self) {
            self.0.borrow_mut().routes.clear();
        }
    }

    const A: &str = "c:\\a.exe";
    const B: &str = "c:\\b.exe";

    fn pc(outputs: &[(&str, Look)]) -> (Rc<RefCell<Pc>>, App) {
        std::fs::remove_dir_all(folder()).ok();
        let devices = outputs.iter().map(|(id, look)| Device { id: id.to_string(), name: id.to_string(), look: *look, bluetooth: false, volume: 0.5, muted: false, down: 10.0 }).collect();
        let p = Rc::new(RefCell::new(Pc { devices, default: outputs[0].0.into(), apps: vec![(1001, A.into()), (1002, B.into())], ..Default::default() }));
        let app = again(&p);
        (p, app)
    }
    fn again(p: &Rc<RefCell<Pc>>) -> App {
        let fake = Fake(p.clone());
        recover(&fake);
        let mut a = App::with(Target(0), Some(Box::new(fake)), false);
        a.sync();
        a
    }
    fn set(a: &mut App, key: &str, f: fn(&mut SourceSettings)) {
        a.act(Act::Set(Who::App(key.into()), f));
        a.sync();
    }
    fn volume(p: &Rc<RefCell<Pc>>, pid: u32, at: &str) -> (f32, bool) {
        p.borrow().volumes[&(pid, at.to_string())].get()
    }
    const TWO: [(&str, Look); 2] = [("buds", Look::Headphones), ("speakers", Look::Speakers)];

    #[test]
    fn plain_volume_is_left_to_windows() {
        let (p, mut a) = pc(&TWO);
        a.slide(&Slide::App(A.into()), 0.3);
        assert_eq!(volume(&p, 1001, "buds"), (0.3, false));
        assert_eq!(volume(&p, 1002, "buds"), (1.0, false));
        a.act(Act::Route(A.into(), Some("speakers".into())));
        a.sync();
        assert_eq!(p.borrow().routes.get(&1001).unwrap(), "speakers");
        assert_eq!(volume(&p, 1001, "speakers"), (0.3, false));
        assert!(a.engine.is_idle() && a.journal == Journal::default());
        a.act(Act::Route(A.into(), None));
        assert!(p.borrow().routes.is_empty());
    }

    #[test]
    fn windows_mixer_counts_too() {
        let (p, mut a) = pc(&TWO);
        p.borrow().volumes[&(1001, "buds".to_string())].set((0.4, true));
        a.sync();
        assert_eq!((a.settings.app(A).volume as f32, a.settings.app(A).muted), (0.4, true));
        assert_eq!(volume(&p, 1001, "buds"), (0.4, true));
    }

    #[test]
    fn effects_go_over_the_spare_and_back() {
        let (p, mut a) = pc(&TWO);
        a.slide(&Slide::App(A.into()), 0.3);
        p.borrow_mut().log.clear();
        set(&mut a, A, |s| s.times = 2);
        // Muted first, so nothing is ever heard there.
        assert_eq!(p.borrow().log[..2], ["mute speakers true", "route 1001 speakers"]);
        assert_eq!(volume(&p, 1001, "speakers"), (1.0, false));
        assert_eq!(volume(&p, 1001, "buds"), (0.3, false), "no blip on the way");
        assert_eq!((a.wants.len(), a.wants[0].outputs.clone()), (1, vec!["buds".to_string()]));
        assert!((a.wants[0].values.gain - 0.6).abs() < 1e-6);
        p.borrow_mut().log.clear();
        set(&mut a, A, |s| s.times = 1);
        a.release_at = Some(0);
        a.tick();
        assert_eq!(p.borrow().log, ["route 1001 -", "mute speakers false"], "not before the app is gone");
        assert!(a.engine.is_idle() && a.journal == Journal::default());
        assert_eq!(volume(&p, 1001, "buds"), (0.3, false));
    }

    #[test]
    fn one_output_means_no_effects_but_still_volume() {
        let (p, mut a) = pc(&TWO[..1]);
        set(&mut a, A, |s| (s.times, s.volume) = (3, 0.5));
        assert!(a.problem().is_some() && a.needs_engine() && a.engine.is_idle());
        assert_eq!(volume(&p, 1001, "buds"), (0.5, false));
        assert!(p.borrow().routes.is_empty());
    }

    #[test]
    fn a_virtual_output_is_the_best_spare() {
        let (p, mut a) = pc(&[TWO[0], TWO[1], ("cable", Look::Virtual)]);
        set(&mut a, A, |s| s.times = 2);
        assert_eq!(p.borrow().routes[&1001], "cable");
        assert!(!p.borrow().log.iter().any(|l| l.starts_with("mute")), "nobody hears it anyway");
    }

    #[test]
    fn an_output_someone_uses_is_no_spare() {
        let (p, mut a) = pc(&TWO);
        a.act(Act::Route(B.into(), Some("speakers".into())));
        set(&mut a, A, |s| s.times = 2);
        assert_eq!(a.spare, None);
        assert_eq!(p.borrow().routes.get(&1001), None);
        assert!(!p.borrow().devices[1].muted);
    }

    #[test]
    fn effects_on_the_output_take_every_app_along() {
        let (p, mut a) = pc(&TWO);
        a.act(Act::Set(Who::Output("buds".into()), |s| s.boost = true));
        a.sync();
        assert_eq!((a.wants.len(), p.borrow().routes.len()), (2, 2));
        set(&mut a, B, |s| s.leave_alone = true);
        assert_eq!((a.wants.len(), p.borrow().routes.len()), (1, 1));
    }

    #[test]
    fn a_group_plays_on_all_its_outputs() {
        let (p, mut a) = pc(&[TWO[0], TWO[1], ("monitor", Look::Monitor)]);
        a.settings.groups.push(OutputGroup { id: "g".into(), name: "Both".into(), members: vec!["buds".into(), "speakers".into()] });
        a.act(Act::Output("g".into()));
        a.sync();
        assert_eq!(a.spare.as_deref(), Some("monitor"));
        assert!(a.wants.iter().all(|w| w.outputs == ["buds", "speakers"]) && a.wants.len() == 2);
        a.act(Act::Output("buds".into()));
        a.release_spares(|_| true);
        assert!(p.borrow().routes.is_empty() && !p.borrow().devices[2].muted);
    }

    #[test]
    fn a_crash_leaves_nothing_behind() {
        let (p, mut a) = pc(&TWO);
        set(&mut a, A, |s| s.times = 2);
        a.save();
        assert!(p.borrow().devices[1].muted);
        std::mem::forget(a); // gone without a word
        p.borrow_mut().apps.remove(0); // and so is the player, which Windows will send to the spare next time
        recover(&Fake(p.clone()));
        assert!(!p.borrow().devices[1].muted);
        assert_eq!(read::<Journal>("journal.json").parked.len(), 1);
        p.borrow_mut().apps.push((1001, A.into()));
        recover(&Fake(p.clone()));
        assert!(p.borrow().routes.is_empty());
        assert!(read::<Journal>("journal.json") == Journal::default());
    }

    #[test]
    fn quitting_gives_everything_back_and_keeps_the_settings() {
        let (p, mut a) = pc(&TWO);
        set(&mut a, A, |s| (s.times, s.volume) = (2, 0.4));
        a.finish(false);
        assert!(p.borrow().routes.is_empty() && !p.borrow().devices[1].muted);
        assert_eq!(volume(&p, 1001, "buds"), (0.4, false));
        let b = again(&p);
        assert_eq!(b.settings.app(A).times, 2);
        assert_eq!(p.borrow().routes.len(), 1);
    }

    #[test]
    fn an_app_that_stays_put_is_played_once() {
        let (p, mut a) = pc(&TWO);
        p.borrow_mut().stubborn = true;
        set(&mut a, A, |s| s.times = 2);
        a.astray.insert(1001, 0);
        a.unheard.clear();
        a.check_engine();
        a.sync();
        assert!(a.stuck.contains(&1001) && a.wants.is_empty());
        assert!(a.rows.iter().any(|r| r.key == A && r.note.is_some()));
        a.release_spares(|_| true);
        assert!(!p.borrow().devices[1].muted);
    }

    #[test]
    fn choosing_the_spare_to_listen_to_unmutes_it() {
        let (p, mut a) = pc(&[TWO[0], TWO[1], ("monitor", Look::Monitor)]);
        set(&mut a, A, |s| s.times = 2);
        assert!(p.borrow().devices[2].muted);
        a.act(Act::Output("monitor".into()));
        a.sync();
        assert!(!p.borrow().devices[2].muted);
        assert_eq!(p.borrow().routes[&1001], "buds");
        assert_eq!(a.wants[0].outputs, ["monitor"]);
    }

    #[test]
    fn calls_turn_others_down_and_up_again() {
        let (p, mut a) = pc(&TWO);
        p.borrow().volumes[&(1001, "buds".to_string())].set((0.8, false));
        a.sync();
        a.settings.duck = true;
        p.borrow_mut().mics = vec![(1002, B.into())];
        a.sync();
        let t = now();
        a.watch_call(t);
        a.watch_call(t + 1100);
        assert!((volume(&p, 1001, "buds").0 - 0.28).abs() < 1e-3);
        assert_eq!(volume(&p, 1002, "buds").0, 1.0, "the call itself stays as loud");
        a.sync();
        assert!((a.settings.app(A).volume - 0.8).abs() < 1e-6);
        p.borrow_mut().mics.clear();
        a.sync();
        a.watch_call(t + 2000);
        a.watch_call(t + 4100);
        assert!((volume(&p, 1001, "buds").0 - 0.8).abs() < 1e-3);
    }

    #[test]
    fn mutes_for_a_while() {
        let (p, mut a) = pc(&TWO);
        a.act(Act::MuteFor(A.into(), 30));
        assert!(volume(&p, 1001, "buds").1 && !a.settings.app(A).muted);
        a.mutes.insert(A.into(), 0);
        a.tick();
        assert!(!volume(&p, 1001, "buds").1);
    }

    #[test]
    fn configs_bring_the_whole_setup_back() {
        let (p, mut a) = pc(&TWO);
        a.act(Act::Route(A.into(), Some("speakers".into())));
        a.slide(&Slide::App(A.into()), 0.2);
        a.typing = Some((Field::Config, "Evening".into()));
        a.act(Act::Typed);
        a.act(Act::ResetAll);
        a.sync();
        assert!(p.borrow().routes.is_empty() && volume(&p, 1001, "buds").0 == 1.0);
        a.act(Act::StartConfig(0));
        a.sync();
        assert_eq!(p.borrow().routes[&1001], "speakers");
        assert_eq!(volume(&p, 1001, "speakers").0, 0.2);
    }

    #[test]
    fn the_preferred_output_takes_over_when_it_comes() {
        let (p, mut a) = pc(&TWO[1..]);
        a.settings.order = vec!["buds".into(), "speakers".into()];
        a.settings.follow_order = true;
        p.borrow_mut().devices.push(Device { id: "buds".into(), ..a.devices[0].clone() });
        a.sync();
        assert_eq!(p.borrow().default, "buds");
    }
}
