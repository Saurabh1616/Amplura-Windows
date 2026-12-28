//! What's saved, and how a source's settings become numbers for the sound. Ported from
//! MixSettings.swift and HeadphoneEQ.swift. What an older version didn't know gets its normal value.

use crate::dsp::{ChainValues, EqFilter, Kind};
use crate::spatial::Spatializer;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const BANDS: [f64; 10] = [32.0, 64.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Equalizer {
    pub on: bool,
    pub gains: [f64; 10],
    /// The preset these came from, until a band is moved.
    pub preset: Option<String>,
}
impl Default for Equalizer {
    fn default() -> Self {
        Self { on: false, gains: [0.0; 10], preset: Some("Flat".into()) }
    }
}
impl Equalizer {
    pub fn is_flat(&self) -> bool {
        self.gains.iter().all(|g| *g == 0.0)
    }
    fn filters(&self) -> impl Iterator<Item = EqFilter> + '_ {
        // Flat bands too: each keeps its place in the chain, so moving one through 0 dB is smooth.
        BANDS.iter().zip(self.gains).map(|(hz, g)| EqFilter::new(Kind::Peak, *hz, g, 1.41))
    }
    pub fn load(&mut self, p: &EqChoice) {
        *self = Self { on: true, gains: p.gains, preset: Some(p.name.clone()) };
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EqChoice {
    pub name: String,
    pub gains: [f64; 10],
}

pub const PRESETS: [(&str, [f64; 10]); 23] = [
    ("Flat", [0., 0., 0., 0., 0., 0., 0., 0., 0., 0.]),
    ("Acoustic", [5., 5., 4., 1., 1.5, 1.5, 3.5, 4., 3.5, 2.]),
    ("Bass Booster", [5.5, 4.5, 3.5, 2.5, 1., 0., 0., 0., 0., 0.]),
    ("Bass Reducer", [-5.5, -4.5, -3.5, -2.5, -1., 0., 0., 0., 0., 0.]),
    ("Classical", [5., 4., 3., 2.5, -1.5, -1.5, 0., 2.5, 3.5, 4.]),
    ("Dance", [3.5, 6.5, 5., 0., 2., 3.5, 5., 4.5, 3.5, 0.]),
    ("Deep", [5., 3.5, 1.5, 1., 3., 2.5, 1.5, -2., -3.5, -4.5]),
    ("Electronic", [4.5, 4., 1., 0., -2., 2., 1., 1.5, 4., 5.]),
    ("Hip-Hop", [5., 4., 1.5, 3., -1., -1., 1.5, -0.5, 2., 3.]),
    ("Jazz", [4., 3., 1.5, 2., -1.5, -1.5, 0., 1.5, 3., 4.]),
    ("Late Night", [-4., -3., -1., 1.5, 3., 4., 4., 3., 1.5, 0.]),
    ("Latin", [4.5, 3., 0., 0., -1.5, -1.5, -1.5, 0., 3., 4.5]),
    ("Loudness", [6., 4., 0., 0., -2., 0., -1., -5., 5., 1.]),
    ("Lounge", [-3., -1.5, -0.5, 1.5, 4., 2.5, 0., -1.5, 2., 1.]),
    ("Piano", [3., 2., 0., 2.5, 3., 1.5, 3.5, 4.5, 3., 3.5]),
    ("Pop", [-1.5, -1., 0., 2., 4., 4., 2., 0., -1., -1.5]),
    ("R&B", [2.5, 7., 5.5, 1.5, -2., -1.5, 2.5, 2.5, 3., 4.]),
    ("Rock", [5., 4., 3., 1.5, -0.5, -1., 0.5, 2.5, 3.5, 4.5]),
    ("Small Speakers", [5.5, 4.5, 3.5, 2.5, 1., 0., -1.5, -2.5, -3.5, -4.]),
    ("Spoken Word", [-3.5, -0.5, 0., 0.5, 3.5, 4.5, 5., 4., 2.5, 0.]),
    ("Treble Booster", [0., 0., 0., 0., 0., 1., 2.5, 3.5, 4.5, 5.5]),
    ("Treble Reducer", [0., 0., 0., 0., 0., -1., -2.5, -3.5, -4.5, -5.5]),
    ("Vocal Booster", [-1.5, -3., -3., 1.5, 3.5, 3.5, 3., 1.5, 0., -1.5]),
];

/// Speakers around you, heard through headphones. Takes the place of crossfeed while it's on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Spatial {
    pub on: bool,
    /// 0 no room, 1 a room, 2 a hall.
    pub room: usize,
    /// 0 natural, 1 light.
    pub mode: usize,
    pub amount: f64,
    /// The bass, which stays out of the 3D, in dB.
    pub bass: f64,
}
impl Default for Spatial {
    fn default() -> Self {
        Self { on: true, room: 1, mode: 0, amount: 1.0, bass: 0.0 }
    }
}

/// A correction that makes one model of headphones sound even, as the AutoEq project publishes them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HeadphoneProfile {
    pub name: String,
    pub on: bool,
    pub preamp: f64,
    pub filters: Vec<EqFilter>,
}
impl HeadphoneProfile {
    /// Reads a "ParametricEQ.txt", the format AutoEq and Equalizer APO share.
    pub fn parse(name: &str, text: &str) -> Option<Self> {
        let (mut preamp, mut filters) = (0.0, vec![]);
        for line in text.trim_start_matches('\u{FEFF}').lines() {
            let words: Vec<&str> = line.split_whitespace().collect();
            let after = |w: &str| {
                let i = words.iter().position(|x| *x == w)?;
                words.get(i + 1)?.parse::<f64>().ok().filter(|v| v.is_finite())
            };
            match words.first() {
                Some(&"Preamp:") => preamp = after("Preamp:").unwrap_or(0.0),
                Some(&"Filter") | Some(&"Filter:") => {
                    let Some(on) = words.iter().position(|w| *w == "ON") else { continue };
                    let kind = match words.get(on + 1).copied() {
                        Some("PK" | "PEQ") => Kind::Peak,
                        Some("LSC" | "LS" | "LSQ") => Kind::LowShelf,
                        Some("HSC" | "HS" | "HSQ") => Kind::HighShelf,
                        _ => continue,
                    };
                    let (Some(hz), Some(gain), q) = (after("Fc"), after("Gain"), after("Q").unwrap_or(0.7)) else { continue };
                    if hz > 0.0 && q > 0.0 && filters.len() < 14 {
                        filters.push(EqFilter::new(kind, hz, gain.clamp(-30.0, 30.0), q));
                    }
                }
                _ => {}
            }
        }
        (!filters.is_empty()).then(|| Self { name: name.into(), on: true, preamp: preamp.clamp(-30.0, 12.0), filters })
    }
}

/// AutoEq's list: `- [Name](./source/type/Name) by Source on Rig`. Returns name, source and path.
pub fn parse_autoeq_index(text: &str) -> Vec<(String, String, String)> {
    text.lines()
        .filter_map(|line| {
            let (name, rest) = line.strip_prefix("- [")?.split_once("](./")?;
            let (path, source) = match rest.rfind(") by ") {
                Some(i) => (&rest[..i], &rest[i + 5..]),
                None => (&rest[..rest.rfind(')')?], ""),
            };
            let lower = path.to_lowercase();
            if name.is_empty() || lower.contains("..") || lower.contains("%2e%2e") || path.contains(['?', '#']) {
                return None;
            }
            Some((name.into(), source.into(), path.into()))
        })
        .collect()
}

/// Everything that can be done to one source: an app, or everything on an output.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SourceSettings {
    pub volume: f64,
    pub muted: bool,
    /// The booster of an output: 1.5, 2, 2.5 or 3 times the level.
    pub boost: bool,
    /// Where an app plays instead of where it wants to: an output's or a group's ID.
    pub route: Option<String>,
    /// Extra loud: 1 is off, up to 4.
    pub times: u8,
    pub equalizer: Equalizer,
    pub balance: Option<f64>,
    /// 1 gentle, 2 strong.
    pub even: Option<u8>,
    /// 0 is mono, 1 as it came, 2 as wide as it gets.
    pub width: Option<f64>,
    /// 1 to 3.
    pub crossfeed: Option<u8>,
    pub spatial: Option<Spatial>,
    pub headphones: Option<HeadphoneProfile>,
    /// All effects off for now, each keeping its own switch.
    pub bypass: bool,
    /// Amplura doesn't touch this app at all.
    pub leave_alone: bool,
    /// Turned down while a call is on.
    pub steps_back: bool,
    /// Outputs only: more bass and a little more treble the lower the volume.
    pub full_sound: bool,
}

impl Default for SourceSettings {
    fn default() -> Self {
        Self {
            volume: 1.0, muted: false, boost: false, route: None, times: 1, equalizer: Equalizer::default(), balance: None, even: None, width: None,
            crossfeed: None, spatial: None, headphones: None, bypass: false, leave_alone: false, steps_back: true, full_sound: false,
        }
    }
}

impl SourceSettings {
    /// How loud the slider says it is, 1 being as it came.
    pub fn level(&self) -> f64 {
        self.volume * if self.bypass { 1.0 } else { self.times as f64 }
    }

    /// Whether the sound has to go through Amplura. A plain volume, mute or output doesn't: Windows does those.
    pub fn has_effects(&self) -> bool {
        !self.bypass
            && !self.leave_alone
            && (self.times > 1
                || self.boost
                || (self.equalizer.on && !self.equalizer.is_flat())
                || self.balance.is_some_and(|b| b.abs() > 0.005)
                || self.even.is_some()
                || self.width.is_some_and(|w| (w - 1.0).abs() > 0.005)
                || self.crossfeed.is_some()
                || self.spatial.as_ref().is_some_and(|s| s.on && s.amount > 0.005)
                || self.headphones.as_ref().is_some_and(|h| h.on)
                || self.full_sound)
    }

    /// `boost_gain` is how loud the booster is, and `turned_down` how far the output's own volume is
    /// below its loudest, in decibels.
    pub fn values(&self, boost_gain: f64, turned_down: f64, spatial_allowed: bool) -> ChainValues {
        let level = self.level();
        let mut v = ChainValues {
            gain: if self.muted { 0.0 } else { (level * if self.boost && !self.bypass { boost_gain } else { 1.0 }) as f32 },
            loud: (self.boost && !self.bypass) || level > 1.0,
            ..Default::default()
        };
        if self.bypass {
            return v;
        }
        let mut preamp = 0.0;
        let eq = self.equalizer.on && !self.equalizer.is_flat();
        let profile = self.headphones.as_ref().filter(|h| h.on);
        if eq {
            v.filters.extend(self.equalizer.filters());
        } else if profile.is_some() {
            v.filters.extend(Equalizer::default().filters()); // flat, so the profile keeps its places
        }
        if let Some(h) = profile {
            v.filters.extend(&h.filters);
            preamp += h.preamp;
        }
        if self.full_sound && turned_down > 3.0 {
            // About what the equal-loudness curves say for music that's mixed to be played loud.
            let bass = (((turned_down - 3.0) * 0.25).min(11.0) * 2.0).round() / 2.0;
            v.filters.push(EqFilter::new(Kind::LowShelf, 110.0, bass, 0.6));
            v.filters.push(EqFilter::new(Kind::HighShelf, 8500.0, bass * 0.3, 0.6));
            preamp -= bass * 0.4;
        }
        v.preamp = 10f64.powf(preamp / 20.0) as f32;
        v.loud |= v.filters.iter().any(|f| f.gain > 0.0);
        if let Some(e) = self.even {
            v.even = if e >= 2 { 0.85 } else { 0.5 };
            v.loud = true;
        }
        if let Some(c) = self.crossfeed {
            v.cross = [0.18, 0.3, 0.42][(c.clamp(1, 3) - 1) as usize];
        }
        if let Some(s) = self.spatial.as_ref().filter(|s| spatial_allowed && s.on && s.amount > 0.005) {
            v.spatial = Spatializer::kind(s.room, s.mode);
            v.spatial_amount = s.amount.min(1.0) as f32;
            v.spatial_bass = 10f64.powf(s.bass / 20.0) as f32;
            v.cross = 0.0; // they'd do the same work twice
            v.loud = true;
        }
        if let Some(b) = self.balance {
            let b = b.clamp(-1.0, 1.0) as f32;
            if b > 0.0 { v.ll = 1.0 - b } else { v.rr = 1.0 + b }
        }
        if let Some(w) = self.width {
            // First what the sides share and what they don't, then the balance.
            let (same, other) = ((1.0 + w) as f32 / 2.0, (1.0 - w) as f32 / 2.0);
            (v.rl, v.lr) = (other * v.ll, other * v.rr);
            v.ll *= same;
            v.rr *= same;
            v.loud |= w > 1.0;
        }
        v
    }
}

/// Outputs that play together.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OutputGroup {
    pub id: String,
    pub name: String,
    pub members: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shortcut {
    /// Windows' MOD_ values: 1 Alt, 2 Ctrl, 4 Shift, 8 Win.
    pub mods: u32,
    pub key: u32,
}

/// What makes a quick config start by itself.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Start {
    Output(String),
    App(String),
}

/// The whole setup under one name.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuickConfig {
    pub name: String,
    pub output: Option<String>,
    pub output_volume: Option<f64>,
    pub input: Option<String>,
    pub input_volume: Option<f64>,
    pub apps: BTreeMap<String, SourceSettings>,
    pub outputs: BTreeMap<String, SourceSettings>,
    pub start: Option<Start>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// By the lower-case path of the program.
    pub apps: BTreeMap<String, SourceSettings>,
    /// By output or group ID.
    pub outputs: BTreeMap<String, SourceSettings>,
    pub names: BTreeMap<String, String>,
    /// What outputs are called that were ever chosen for an app, for when they're unplugged.
    pub known: BTreeMap<String, String>,
    pub favorites: Vec<String>,
    pub hidden: Vec<String>,
    pub groups: Vec<OutputGroup>,
    /// The group that's the PC's output, if one is.
    pub group: Option<String>,
    pub presets: Vec<EqChoice>,
    pub configs: Vec<QuickConfig>,
    pub shortcuts: BTreeMap<String, Shortcut>,
    /// The outputs in the order they're preferred.
    pub order: Vec<String>,
    pub follow_order: bool,
    pub hide_virtual: bool,
    /// Where apps play silently while Amplura works on their sound; None picks one.
    pub spare: Option<String>,
    /// 0 to 3: 125, 150, 175, 200%.
    pub boost: usize,
    pub duck: bool,
    pub scroll: bool,
    pub messages: bool,
    pub low_battery: bool,
    pub big: bool,
    /// Whether it was said once where a minimized panel goes.
    pub told: bool,
    /// Taps and holds saved while they're stopped, by the pair's address.
    pub paused_gestures: BTreeMap<String, BTreeMap<String, u8>>,
    /// Check GitHub Releases in the background and notify when a newer version is available.
    pub update_check: bool,
    /// Download and verify updates automatically (still prompts before replacing the running exe).
    pub update_auto_download: bool,
    /// Release tag the user chose to skip notifications for.
    pub skipped_version: Option<String>,
    /// Strictly opt-in anonymous telemetry (random ID, version, arch, OS major version only).
    pub telemetry: bool,
    /// Random UUID v4 created only when telemetry is enabled and cleared when disabled.
    pub install_id: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            apps: Default::default(), outputs: Default::default(), names: Default::default(), known: Default::default(), favorites: vec![], hidden: vec![], groups: vec![], group: None,
            presets: vec![], configs: vec![], shortcuts: Default::default(), order: vec![], follow_order: false, hide_virtual: false, spare: None, boost: 1,
            duck: false, scroll: false, messages: true, low_battery: true, big: false, told: false, paused_gestures: Default::default(),
            update_check: true, update_auto_download: false, skipped_version: None, telemetry: false, install_id: None,
        }
    }
}

impl Settings {
    pub const BOOSTS: [(&'static str, f64); 4] = [("125%", 1.5), ("150%", 2.0), ("175%", 2.5), ("200%", 3.0)];

    pub fn boost_gain(&self) -> f64 {
        Self::BOOSTS[self.boost.min(3)].1
    }
    pub fn app(&self, key: &str) -> SourceSettings {
        self.apps.get(key).cloned().unwrap_or_default()
    }
    pub fn output(&self, id: &str) -> SourceSettings {
        self.outputs.get(id).cloned().unwrap_or_default()
    }
    /// A name that no preset has yet: "Rock" becomes "Rock 2".
    pub fn free_preset_name(&self, wanted: &str) -> String {
        let taken = |n: &str| PRESETS.iter().any(|p| p.0.eq_ignore_ascii_case(n)) || self.presets.iter().any(|p| p.name.eq_ignore_ascii_case(n));
        let wanted = if wanted.trim().is_empty() { "My preset" } else { wanted.trim() };
        std::iter::once(wanted.to_string()).chain((2..).map(|i| format!("{wanted} {i}"))).find(|n| !taken(n)).unwrap()
    }
}

/// `amplura://volume/Spotify/50` and the like.
#[derive(Clone, Debug, PartialEq)]
pub enum Link {
    Config(String),
    Output(String),
    Volume(Option<String>, f64),
    Mute(Option<String>),
    Panel,
}

pub fn parse_link(text: &str) -> Option<Link> {
    let rest = text.trim().trim_matches('"').strip_prefix("amplura://")?;
    let parts: Vec<String> = rest.trim_end_matches('/').split('/').map(decode).collect();
    let level = |s: &str| s.parse::<f64>().ok().filter(|v| (0.0..=100.0).contains(v)).map(|v| v / 100.0);
    match parts.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["panel"] => Some(Link::Panel),
        ["mute"] => Some(Link::Mute(None)),
        ["mute", app] => Some(Link::Mute(Some(app.into()))),
        ["volume", v] => Some(Link::Volume(None, level(v)?)),
        ["volume", app, v] => Some(Link::Volume(Some(app.into()), level(v)?)),
        ["config", n] => Some(Link::Config(n.into())),
        ["output", n] => Some(Link::Output(n.into())),
        _ => None,
    }
}

fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_changed_needs_no_processing() {
        assert!(!SourceSettings::default().has_effects());
        assert!(!SourceSettings { volume: 0.3, muted: true, route: Some("x".into()), ..Default::default() }.has_effects());
        assert!(SourceSettings { times: 2, ..Default::default() }.has_effects());
        assert!(!SourceSettings { times: 2, bypass: true, ..Default::default() }.has_effects());
    }

    #[test]
    fn mono_and_width() {
        let v = SourceSettings { width: Some(0.0), ..Default::default() }.values(1.0, 0.0, true);
        assert_eq!((v.ll, v.rr, v.lr, v.rl), (0.5, 0.5, 0.5, 0.5));
    }

    #[test]
    fn all_filters_fit() {
        let text = (1..20).map(|i| format!("Filter {i}: ON PK Fc {} Hz Gain 2.0 dB Q 1.0\r\n", i * 100)).collect::<String>();
        let mut s = SourceSettings { headphones: HeadphoneProfile::parse("x", &text), full_sound: true, ..Default::default() };
        s.equalizer.on = true;
        s.equalizer.gains[0] = 3.0;
        assert_eq!(s.values(1.0, 30.0, true).filters.len(), crate::dsp::MAX_FILTERS);
    }

    #[test]
    fn reads_autoeq() {
        let p = HeadphoneProfile::parse("HD 600", "\u{FEFF}Preamp: -6.0 dB\nFilter 1: ON LSC Fc 105 Hz Gain 2.6 dB Q 0.70\nFilter 2: OFF PK Fc 1 Hz Gain 1 dB Q 1\nFilter 3: ON PK Fc 200 Hz Gain nan dB\n").unwrap();
        assert_eq!((p.preamp, p.filters.len()), (-6.0, 1));
        let i = parse_autoeq_index("# Index\n- [AKG K371 (v2)](./oratory1990/over-ear/AKG%20K371%20(v2)) by oratory1990 on GRAS\n- [Bad](./../x) by y\n");
        assert_eq!(i, vec![("AKG K371 (v2)".into(), "oratory1990 on GRAS".into(), "oratory1990/over-ear/AKG%20K371%20(v2)".into())]);
    }

    #[test]
    fn links() {
        assert_eq!(parse_link("amplura://volume/Spotify/50"), Some(Link::Volume(Some("Spotify".into()), 0.5)));
        assert_eq!(parse_link("amplura://config/My%20Evening/"), Some(Link::Config("My Evening".into())));
        assert_eq!(parse_link("amplura://volume/500"), None);
        assert_eq!(parse_link("http://x"), None);
    }

    #[test]
    fn old_files_keep_what_they_have() {
        let s: Settings = serde_json::from_str(r#"{"apps":{"a":{"volume":0.5}},"new_thing":1}"#).unwrap();
        assert_eq!(s.app("a").volume, 0.5);
        assert!(s.messages);
        assert!(s.update_check);
        assert!(!s.update_auto_download);
        assert!(!s.telemetry);
        assert!(s.install_id.is_none());
        assert_eq!(serde_json::from_str::<Settings>(&serde_json::to_string(&s).unwrap()).unwrap(), s);
        assert_eq!(s.free_preset_name("rock"), "rock 2");
    }
}
