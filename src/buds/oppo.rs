//! OnePlus, Oppo, Realme and Dizo buds, over the protocol the HeyMelody app uses. What each model has
//! comes from the catalog. See docs/PROTOCOLS.md.
//!
//! Frame: AA, length, 00 00, command (little endian), sequence, payload length (little endian), payload.
//! Answers use the request's command with the high bit set.

use super::catalog::MODELS;
use super::*;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Maker {
    OnePlus,
    Oppo,
    Realme,
}
pub const ONEPLUS: Maker = Maker::OnePlus;
pub const OPPO: Maker = Maker::Oppo;
pub const REALME: Maker = Maker::Realme;

type Bits = &'static [(u8, u8)];

#[derive(Clone, Copy, Debug)]
pub struct Model {
    id: &'static str,
    name: &'static str,
    maker: Maker,
    /// The noise modes the model offers, as HeyMelody's types.
    modes: &'static [u8],
    /// Bit to type: what sets a mode, and all that may be reported.
    set: Bits,
    reported: Bits,
    /// Preset to HeyMelody's equalizer type.
    eq: Bits,
    /// 1 noise control, 2 equalizer, 4 custom EQ, 8 low latency, 16 find, 32 gestures; None if not known.
    features: Option<u8>,
}

#[allow(clippy::too_many_arguments)]
pub const fn m(id: &'static str, name: &'static str, maker: Maker, modes: &'static [u8], set: Bits, reported: Bits, eq: Bits, features: Option<u8>) -> Model {
    Model { id, name, maker, modes, set, reported, eq, features }
}

/// A model known by name only: the layout its brand shares.
pub const fn shared(id: &'static str, name: &'static str, maker: Maker, eq: Bits) -> Model {
    let base = if matches!(maker, Maker::Realme) { GENERIC_REALME } else { GENERIC };
    Model { id, name, maker, eq, ..base }
}

/// Buds the catalog doesn't know: the layout most models share, without levels, as those can't be trusted.
const GENERIC: Model = m(
    "", "", OPPO, &[1, 2, 5], &[(0, 1), (1, 5), (2, 2), (3, 1), (8, 2)],
    &[(0, 1), (1, 5), (2, 2), (3, 1), (4, 4), (5, 8), (6, 3), (7, 7), (8, 2)], &[], None,
);
const REALME_BITS: Bits = &[(0, 1), (1, 2), (2, 3), (3, 4), (4, 8), (5, 7)];
const GENERIC_REALME: Model = m("", "", REALME, &[1, 2, 3, 4, 7, 8], REALME_BITS, REALME_BITS, &[], None);
/// Some answer with the Nord Buds 2's product ID, and use bit 3 for plain noise cancelling.
const REALME_AIR5: Model = m(
    "062012", "realme Buds Air 5", REALME, &[1, 2, 5], &[(0, 1), (1, 2), (3, 5)], &[(0, 1), (1, 2), (2, 5), (3, 5), (4, 5), (5, 5)],
    &[(0, 101), (1, 102), (2, 103), (3, 104)], None,
);

fn model(id: Option<&str>, name: &str) -> Model {
    let air5 = name.to_lowercase().replace(' ', "") == "realmebudsair5";
    if id == Some("062012") || (air5 && matches!(id, None | Some("062414"))) {
        return REALME_AIR5;
    }
    let known = |id: &str| MODELS.iter().find(|m| m.id == id);
    // The name first, as HeyMelody does: some models report another's ID. Renamed buds fall back to the ID.
    if let Some(first) = MODELS.iter().find(|m| !m.name.is_empty() && m.name == name) {
        return *id.and_then(known).filter(|m| m.name == name).unwrap_or(first);
    }
    if let Some(m) = id.and_then(known) {
        return *m;
    }
    let realme = name.to_lowercase().contains("realme") || id.is_some_and(|i| i.ends_with("12") || i.ends_with("52"));
    if realme { GENERIC_REALME } else { GENERIC }
}

/// Some colours of one model report their own ID.
fn normalised(id: String) -> String {
    match id.as_str() {
        "100100" | "100101" | "100102" => "060414".into(),
        "100200" | "100201" | "100202" => "060814".into(),
        "108100" | "108101" | "108102" => "068414".into(),
        "108200" | "108201" | "108202" => "068814".into(),
        _ => id,
    }
}

impl Model {
    fn bit(&self, kind: u8) -> Option<u8> {
        let find = |l: Bits| l.iter().filter(|b| b.1 == kind).map(|b| b.0).min();
        find(self.set).or_else(|| find(self.reported))
    }
}

fn level_kind(l: Level) -> u8 {
    [7, 4, 8, 3, 10][l as usize]
}
fn level_of(kind: u8) -> Option<Level> {
    Level::ALL.into_iter().find(|l| level_kind(*l) == kind)
}
fn mode_of(kind: u8) -> Noise {
    match kind {
        1 => Noise::Off,
        2 | 6 => Noise::Transparency,
        _ => Noise::Anc,
    }
}

#[rustfmt::skip]
fn preset_name(kind: u8) -> String {
    match kind {
        1 | 16 => "Classic", 2 => "Bass boost", 3 => "Clear vocals", 4 | 13 => "Bright", 5 | 35 => "Default", 6 | 36 => "Dynaudio Natural",
        7 | 37 => "Dynaudio Warm", 8 | 38 => "Dynaudio Bold", 9 | 39 => "Dynaudio Pure", 10 => "Joe Hisaishi", 11 | 17 => "Balanced", 12 => "Bass",
        14 => "Vocal", 15 => "Mellow", 18 => "Reno Dawn", 19 => "Hans Zimmer", 20 => "Natural", 21 => "Reno Sunrise", 22 => "Pure", 23 => "Bold",
        24 => "Spacious", 25 => "Reno Galaxy", 26 => "Ultimate", 27 => "Detailed", 28 => "Pure vocals", 29 => "Big bass", 30 => "Dynaudio",
        31 => "Punchy bass", 32 => "Warm vocals", 33 => "Galaxy", 34 => "Vibrant", 40 => "Dynaudio Vocal", 41 => "Clear", 101 => "Nature Balance",
        102 => "Bass Boost", 103 => "Clear Vocals", 104 => "Clear Bass", _ => return format!("Preset {kind}"),
    }.into()
}

const HELLO: u16 = 0x0100;
const PRODUCT: u16 = 0x0103;
const FIRMWARE: u16 = 0x0105;
const BATTERY: u16 = 0x0106;
const GESTURES: u16 = 0x0108;
const WEAR: u16 = 0x0109;
const NOISE: u16 = 0x010C;
const SWITCHES: u16 = 0x010D;
const EQ: u16 = 0x010F;
const HOSTS: u16 = 0x0112;
const EQ_LIST: u16 = 0x0122;
const BASS: u16 = 0x0124;
const PROMPT: u16 = 0x0130;
const EVENTS: u16 = 0x0200;
const SUBSCRIBE_ONE: u16 = 0x0201;
const PUSH: u16 = 0x0204;
const SUBSCRIBE: u16 = 0x0205;
const FIND: u16 = 0x0400;
const SET_GESTURES: u16 = 0x0401;
const SET_SWITCH: u16 = 0x0403;
const SET_NOISE: u16 = 0x0404;
const FIT: u16 = 0x0405;
const SET_EQ: u16 = 0x0406;
const SET_CUSTOM: u16 = 0x0418;
const SET_BASS: u16 = 0x041B;
const SET_PROMPT: u16 = 0x0427;
const SWITCH_PUSH: u16 = 0x0503;
const EQ_PUSH: u16 = 0x0504;

/// The bit in the buds' command list for a command, per HeyMelody's table as written up by QuickBuds.
fn command_bit(c: u16) -> Option<usize> {
    Some(match c {
        FIRMWARE => 0,
        GESTURES | SET_GESTURES => 3,
        WEAR => 4,
        FIND => 5,
        SET_SWITCH => 7,
        NOISE | SET_NOISE => 8,
        FIT => 9,
        EQ | SET_EQ => 10,
        SUBSCRIBE => 22,
        HOSTS => 29,
        EQ_LIST | SET_CUSTOM => 34,
        BASS | SET_BASS => 38,
        PROMPT | SET_PROMPT => 57,
        _ => return None,
    })
}

fn frame(command: u16, seq: u8, payload: &[u8]) -> Vec<u8> {
    let mut b = vec![0xAA];
    let mut n = payload.len() + 7;
    loop {
        let more = n > 0x7F;
        b.push((n & 0x7F) as u8 | if more { 0x80 } else { 0 });
        n >>= 7;
        if !more {
            break;
        }
    }
    b.extend([0, 0, command as u8, (command >> 8) as u8, seq, payload.len() as u8, (payload.len() >> 8) as u8]);
    b.extend(payload);
    b
}

/// Takes the first whole frame off the buffer: command, sequence and payload.
fn take(buffer: &mut Vec<u8>) -> Option<(u16, u8, Vec<u8>)> {
    let mut i = 0;
    let found = loop {
        let Some(at) = buffer[i..].iter().position(|b| *b == 0xAA) else {
            i = buffer.len();
            break None;
        };
        i += at;
        let (mut len, mut pos, mut done) = (0usize, i + 1, false);
        while pos < buffer.len() && pos < i + 5 {
            len |= ((buffer[pos] & 0x7F) as usize) << (7 * (pos - i - 1));
            pos += 1;
            if buffer[pos - 1] & 0x80 == 0 {
                done = true;
                break;
            }
        }
        if !done && pos < i + 5 {
            break None; // the rest of the length is still to come
        }
        // A start marker in the middle of other bytes, or the parser would wait for ever.
        if !done || !(7..=4096).contains(&len) {
            i += 1;
            continue;
        }
        if buffer.len() < pos + len {
            break None;
        }
        let h = &buffer[pos + 2..];
        let n = h[3] as usize | (h[4] as usize) << 8;
        if n + 7 > len {
            i += 1;
            continue;
        }
        let f = (h[0] as u16 | (h[1] as u16) << 8, h[2], h[5..5 + n].to_vec());
        i = pos + len;
        break Some(f);
    };
    buffer.drain(..i);
    found
}

#[derive(Clone, Copy, PartialEq)]
enum Timer {
    Start,
    Reread(u16, u8),
    EqCheck(bool),
    FindStop,
    FitEnd,
}

pub struct Oppo {
    name: String,
    state: State,
    buffer: Vec<u8>,
    seq: u8,
    capabilities: Option<BTreeSet<usize>>,
    events: Vec<u8>,
    started: bool,
    hello: bool,
    offered: bool,
    timers: Vec<(u64, Timer)>,
    /// Noise queries still in flight; answers to those sent before the last change describe the old mode.
    asked: BTreeSet<u8>,
    stale: BTreeSet<u8>,
    pending_eq: Option<u8>,
}

impl Oppo {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.into(), state: State::default(), buffer: vec![], seq: 0, capabilities: None, events: vec![], started: false, hello: false,
            offered: false, timers: vec![], asked: BTreeSet::new(), stale: BTreeSet::new(), pending_eq: None,
        }
    }

    fn spec(&self) -> Model {
        model(self.state.product.as_deref(), &self.name)
    }

    /// Without the buds' list, only what the app always sent.
    fn allowed(&self, c: u16) -> bool {
        match (command_bit(c), &self.capabilities) {
            (None, _) => true,
            (Some(_), None) => ![FIRMWARE, BASS, SET_BASS, PROMPT, SET_PROMPT].contains(&c),
            (Some(bit), Some(have)) => have.contains(&bit),
        }
    }

    fn feature(&self, mask: u8, bit: usize) -> bool {
        self.spec().features.is_none_or(|f| f & mask != 0) && self.capabilities.as_ref().is_none_or(|c| c.contains(&bit))
    }

    fn send(&mut self, io: &mut Io, c: u16, payload: &[u8]) -> Option<u8> {
        if !self.allowed(c) {
            return None;
        }
        self.seq = self.seq.wrapping_add(1);
        io.out.push(frame(c, self.seq, payload));
        Some(self.seq)
    }

    fn after(&mut self, io: &Io, ms: u64, t: Timer) {
        self.timers.retain(|x| x.1 != t);
        self.timers.push((io.now + ms, t));
    }
    fn cancel(&mut self, f: impl Fn(&Timer) -> bool) {
        self.timers.retain(|x| !f(&x.1));
    }

    fn query_noise(&mut self, io: &mut Io) {
        if let Some(s) = self.send(io, NOISE, &[1, 1]) {
            self.asked.insert(s);
        }
    }

    /// Subscribes to pushes and reads the buds' state, once per link.
    fn start(&mut self, io: &mut Io) {
        if std::mem::replace(&mut self.started, true) {
            return;
        }
        self.cancel(|t| *t == Timer::Start);
        let mut events: Vec<u8> = vec![1, 2, 3, 4];
        if !self.events.is_empty() {
            events.retain(|e| self.events.contains(e));
        }
        if self.allowed(HOSTS) {
            events.push(6);
        }
        if self.allowed(SUBSCRIBE) {
            let mut p = vec![events.len() as u8];
            p.extend(&events);
            self.send(io, SUBSCRIBE, &p);
        } else {
            for e in events {
                self.send(io, SUBSCRIBE_ONE, &[e]);
            }
        }
        self.send(io, WEAR, &[]);
        self.send(io, EQ, &[]);
        self.send(io, EQ_LIST, &[1, 5]);
        // One per query: a long list makes some buds drop the link.
        for s in Switch::ALL {
            self.send(io, SWITCHES, &[1, s as u8]);
        }
        for c in [GESTURES, FIRMWARE, PROMPT, BASS] {
            self.send(io, c, &[]);
        }
        self.refresh(io);
    }

    fn handle(&mut self, c: u16, seq: u8, p: &[u8], io: &mut Io) {
        let ok = p.first() == Some(&0);
        match c {
            0x8103 if ok && p.len() >= 4 => self.state.product = Some(normalised(format!("{:02X}{:02X}{:02X}", p[3], p[2], p[1]))),
            0x8100 => {
                if ok && p.len() >= 2 {
                    self.capabilities = Some((0..(p.len() - 1) * 8).filter(|b| p[1 + b / 8] & (1 << (b % 8)) != 0).collect());
                }
                self.hello = true;
                if self.offered {
                    self.start(io);
                }
            }
            0x8200 => {
                if ok && p.len() >= 2 {
                    self.events = p[2..].iter().take(p[1] as usize).copied().collect();
                }
                self.offered = true;
                if self.hello {
                    self.start(io);
                }
            }
            0x8106 => self.batteries(p, true),
            0x810C => {
                if p.get(1) == Some(&2) {
                    return; // the modes touch & hold switches between
                }
                self.asked.remove(&seq);
                if !self.stale.remove(&seq) {
                    self.noise(p, 0);
                }
            }
            0x8404 => self.query_noise(io), // read back which level the buds picked
            0x8403 if !ok => {
                for s in self.state.switches.keys().copied().collect::<Vec<_>>() {
                    self.send(io, SWITCHES, &[1, s as u8]);
                }
            }
            0x810D if ok => self.switches(&p[1..]),
            0x8405 => {
                if let Some(status) = p.first().filter(|s| **s != 0 && self.state.fitting) {
                    self.state.message = Some(if *status == 14 { "Put both buds in your ears first.".into() } else { "The buds couldn't start the check.".into() });
                    self.end_fit(io);
                }
            }
            0x810F if ok && p.len() >= 2 => match self.pending_eq {
                // Anything but what was asked for is an answer from before the change.
                Some(want) if want != p[1] => {}
                _ => self.eq_is(p[1]),
            },
            0x8122 if ok => self.eq_list(p),
            0x8406 | 0x8418 => {
                if !ok {
                    self.pending_eq = None;
                }
                self.after(io, if ok { 500 } else { 0 }, Timer::EqCheck(c == 0x8418));
            }
            0x8108 if ok && p.len() >= 2 => {
                self.state.gestures = p[2..]
                    .chunks_exact(4)
                    .take(p[1] as usize)
                    .filter(|e| e[1] == 1 && (1..=4).contains(&e[2]))
                    .filter_map(|e| Some(((side(e[0])?, e[2]), e[3])))
                    .collect();
            }
            0x8401 => {
                self.send(io, GESTURES, &[]);
            }
            0x8400 if !ok && self.state.finding => {
                self.state.finding = false;
                self.cancel(|t| *t == Timer::FindStop);
            }
            0x8112 => self.hosts(p),
            0x8109 => self.wear(p),
            0x8105 if ok && p.len() > 2 => {
                let all = text(&p[2..]);
                let f: Vec<&str> = all.split(',').map(str::trim).collect();
                let v: Vec<&str> = f.chunks_exact(3).filter(|t| t[1] == "2").map(|t| t[2]).collect();
                if !v.is_empty() {
                    self.state.firmware = Some(v.join("."));
                }
            }
            0x8130 | 0x8427 if ok && p.len() >= 2 && (1..=10).contains(&p[1]) => self.state.prompt = Some(p[1]),
            0x8124 if ok && p.len() >= 4 => self.state.bass = Some((p[3] as i8 as i32).clamp(-5, 5)),
            0x841B => {
                self.send(io, BASS, &[]);
            }
            SWITCH_PUSH => self.switches(p),
            EQ_PUSH => {
                if let Some(id) = p.first().filter(|id| self.pending_eq.is_none_or(|w| w == **id)) {
                    self.eq_is(*id);
                }
            }
            PUSH => match p.first() {
                Some(1) => self.batteries(p, false),
                Some(2) => self.wear(p),
                Some(3) if p.get(1) != Some(&2) => self.noise(p, 3),
                Some(4) => {
                    self.state.fit = p[1..]
                        .chunks_exact(2)
                        .filter_map(|e| Some((side(e[0])?, match e[1] { 1 => Fit::Good, 0 => Fit::Average, 6 => Fit::Poor, _ => Fit::NotMeasured })))
                        .collect();
                    self.end_fit(io);
                }
                Some(5) if p.len() >= 2 => {
                    self.state.switches.insert(Switch::LowLatency, p[1] != 0);
                }
                Some(6) => self.hosts(p),
                Some(0xF2) => io.out.push(frame(c | 0x8000, seq, &[0, 0xF2])),
                Some(0xF4) => io.out.push(frame(c | 0x8000, seq, &[0, 0xF4])),
                _ => {}
            },
            // Requests from the buds, answered as HeyMelody does. Some firmwares drop the link otherwise.
            0x0500 => {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as u32);
                let mut a = vec![0];
                a.extend(now.to_le_bytes());
                io.out.push(frame(0x8500, seq, &a));
            }
            0x050C => io.out.push(frame(0x850C, seq, &[0, 1, 0])),
            0x051C => io.out.push(frame(0x851C, seq, &[0, 0, 0])),
            0x051D => io.out.push(frame(0x851D, seq, &[1])),
            _ => {}
        }
    }

    fn eq_is(&mut self, id: u8) {
        self.pending_eq = None;
        self.cancel(|t| matches!(t, Timer::EqCheck(false)));
        self.state.eq = Some(id);
    }

    /// `complete`: an answer lists every part the buds can see; a push may carry only what changed.
    fn batteries(&mut self, p: &[u8], complete: bool) {
        if p.len() < 2 {
            return;
        }
        let mut case = false;
        for e in p[2..].chunks_exact(2).take(p[1] as usize) {
            let b = Battery::flagged(e[1]);
            match e[0] {
                1 => self.state.left = b,
                2 => self.state.right = b,
                3 => {
                    // 0% without charging: the lid is closed, so the buds can't see the case.
                    case = b.is_some_and(|b| b.level > 0 || b.charging);
                    self.state.case = b.filter(|_| case);
                }
                _ => {}
            }
        }
        if complete && !case {
            self.state.case = None;
        }
    }

    fn noise(&mut self, p: &[u8], prefix: u8) {
        if p.len() < 4 || p[..3] != [prefix, 1, 1] {
            return;
        }
        let mask = p[3] as u16 | (*p.get(4).unwrap_or(&0) as u16) << 8;
        let Some((_, kind)) = self.spec().reported.iter().find(|b| mask != 0 && b.0 as u32 == mask.trailing_zeros()) else { return };
        let mode = mode_of(*kind);
        self.state.level = level_of(*kind).or(if mode == Noise::Anc { self.state.level } else { None });
        self.state.mode = Some(mode);
    }

    fn switches(&mut self, p: &[u8]) {
        for e in p.get(1..).unwrap_or(&[]).chunks_exact(2).take(*p.first().unwrap_or(&0) as usize) {
            if let Some(s) = Switch::ALL.into_iter().find(|s| *s as u8 == e[0]) {
                self.state.switches.insert(s, e[1] == 1);
            }
        }
    }

    /// Per EQ: selected, lowest and highest gain, id, name, then the bands.
    fn eq_list(&mut self, p: &[u8]) {
        let mut out = vec![];
        let mut i = 2;
        for _ in 0..*p.get(1).unwrap_or(&0) {
            let Some(h) = p.get(i..i + 5) else { break };
            let (min, max, id, n) = (h[1] as i8 as i32, h[2] as i8 as i32, h[3], h[4] as usize);
            i += 5;
            let (Some(name), Some(count)) = (p.get(i..i + n), p.get(i + n)) else { break };
            i += n + 1;
            let Some(bands) = p.get(i..i + *count as usize * 3) else { break };
            i += bands.len();
            if min < max {
                let name = text(name);
                out.push(CustomEq {
                    id, min, max,
                    name: if name.is_empty() { "Custom".into() } else { name },
                    bands: bands.chunks_exact(3).map(|b| (b[0] as i32 | (b[1] as i32) << 8, b[2] as i8 as i32)).collect(),
                });
            }
        }
        self.state.custom = out;
    }

    /// Bit 0: out of the case, bit 1: worn.
    fn wear(&mut self, p: &[u8]) {
        for e in p.get(2..).unwrap_or(&[]).chunks_exact(2) {
            if let Some(s) = side(e[0]) {
                self.state.wear.insert(s, if e[1] & 1 == 0 { Wear::InCase } else if e[1] & 2 != 0 { Wear::InEar } else { Wear::OutOfEar });
            }
        }
    }

    /// Per device: address, reserved, 2 if connected, 1 if it's this one, name.
    fn hosts(&mut self, p: &[u8]) {
        let mut out = vec![];
        let mut i = 2;
        for _ in 0..*p.get(1).unwrap_or(&0) {
            let Some(h) = p.get(i..i + 10) else { break };
            let Some(name) = p.get(i + 10..i + 10 + h[9] as usize) else { break };
            if h[..6] != [0; 6] && h[7] == 2 && h[8] != 1 {
                out.push(text(name));
            }
            i += 10 + name.len();
        }
        self.state.hosts = out;
    }

    fn end_fit(&mut self, io: &mut Io) {
        self.cancel(|t| *t == Timer::FitEnd);
        if std::mem::replace(&mut self.state.fitting, false) {
            self.send(io, FIT, &[0]);
        }
    }
}

fn side(b: u8) -> Option<Side> {
    match b {
        1 => Some(Side::Left),
        2 => Some(Side::Right),
        _ => None,
    }
}

impl Driver for Oppo {
    fn state(&self) -> &State {
        &self.state
    }
    fn state_mut(&mut self) -> &mut State {
        &mut self.state
    }
    fn model(&self) -> Option<String> {
        Some(self.spec().name.to_string()).filter(|n| !n.is_empty())
    }
    fn noise_modes(&self) -> Vec<Noise> {
        if !self.feature(1, 8) {
            return vec![];
        }
        let s = self.spec();
        Noise::ALL.into_iter().filter(|n| s.modes.iter().any(|k| mode_of(*k) == *n)).collect()
    }
    fn levels(&self) -> Vec<Level> {
        let s = self.spec();
        Level::ALL.into_iter().filter(|l| s.modes.contains(&level_kind(*l))).collect()
    }
    fn presets(&self) -> Vec<(u8, String)> {
        if !self.feature(2, 10) {
            return vec![];
        }
        let mut p: Vec<_> = self.spec().eq.iter().map(|(id, kind)| (*id, preset_name(*kind))).collect();
        p.extend(self.state.custom.iter().map(|c| (c.id, c.name.clone())));
        p
    }
    /// Nothing confirms it, so the catalog or the buds' list has to say so.
    fn can_find(&self) -> bool {
        self.feature(16, 5) && (self.spec().features.is_some() || self.capabilities.is_some())
    }
    fn can_fit(&self) -> bool {
        self.events.contains(&4)
    }
    fn actions(&self, gesture: u8) -> Vec<(u8, &'static str)> {
        if gesture == 1 {
            return vec![(0, "None"), (1, "Play / Pause")]; // HeyMelody offers nothing else for it
        }
        let realme = self.spec().maker == REALME;
        let mut a = vec![
            (0, "None"), (1, "Play / Pause"), (5, "Previous track"), (6, "Next track"), (0x0B, "Volume up"), (0x0C, "Volume down"),
            (if realme { 4 } else { 3 }, "Voice assistant"),
        ];
        if !realme && self.state.mode.is_some() {
            a.push((8, "Noise control"));
        }
        if self.state.switches.contains_key(&Switch::LowLatency) {
            a.push((0x11, "Low latency"));
        }
        a
    }

    fn opened(&mut self, io: &mut Io) {
        // First what the buds are; the rest waits for those answers, so nothing goes out that the
        // buds haven't listed. Buds that don't answer within a second get what the app always sent.
        self.buffer.clear();
        self.timers.clear();
        self.asked.clear();
        self.stale.clear();
        self.pending_eq = None;
        (self.started, self.hello, self.offered) = (false, false, false);
        (self.state.finding, self.state.fitting) = (false, false);
        for c in [HELLO, PRODUCT, EVENTS] {
            self.send(io, c, &[]);
        }
        self.after(io, 1000, Timer::Start);
    }

    fn received(&mut self, bytes: &[u8], io: &mut Io) {
        self.buffer.extend(bytes);
        while let Some((c, seq, p)) = take(&mut self.buffer) {
            self.handle(c, seq, &p, io);
        }
    }

    fn refresh(&mut self, io: &mut Io) {
        self.send(io, BATTERY, &[]);
        self.query_noise(io);
        self.send(io, HOSTS, &[]);
        io.expects = true;
    }

    fn change(&mut self, change: Change, io: &mut Io) {
        match change {
            Change::Noise(mode, level) => {
                let kind = match mode {
                    Noise::Off => 1,
                    Noise::Transparency => 2,
                    Noise::Anc => level.map_or(5, level_kind),
                };
                let Some(bit) = self.spec().bit(kind) else { return };
                let mask = 1u16 << bit;
                let mut p = vec![1, 1, mask as u8];
                if bit >= 8 {
                    p.push((mask >> 8) as u8);
                }
                self.stale.append(&mut self.asked);
                self.state.mode = Some(mode);
                self.state.level = level.filter(|_| mode == Noise::Anc);
                self.send(io, SET_NOISE, &p);
            }
            Change::Switch(s, on) => {
                let Some(now) = self.state.switches.get_mut(&s) else { return };
                *now = on;
                self.send(io, SET_SWITCH, &[s as u8, on as u8]);
                self.after(io, 1200, Timer::Reread(SWITCHES, s as u8));
            }
            Change::Prompt(v) if self.state.prompt.is_some() && (1..=10).contains(&v) => {
                self.state.prompt = Some(v);
                self.send(io, SET_PROMPT, &[v]);
            }
            Change::Bass(v) if self.state.bass.is_some() => {
                let v = v.clamp(-5, 5);
                self.state.bass = Some(v);
                self.send(io, SET_BASS, &[0xFB, 5, v as i8 as u8]);
            }
            Change::Eq(id) => {
                self.state.eq = Some(id);
                self.pending_eq = Some(id);
                self.send(io, SET_EQ, &[id]);
                self.after(io, 1200, Timer::EqCheck(false));
            }
            Change::CustomEq(gains) => {
                let current = self.state.eq;
                let i = self.state.custom.iter().position(|c| Some(c.id) == current).unwrap_or(0);
                let Some(eq) = self.state.custom.get_mut(i) else { return };
                for (b, g) in eq.bands.iter_mut().zip(gains) {
                    b.1 = g.clamp(eq.min, eq.max);
                }
                let mut name = eq.name.clone().into_bytes();
                name.truncate(255);
                let mut p = vec![2, eq.min as i8 as u8, eq.max as i8 as u8, eq.id, name.len() as u8];
                p.extend(name);
                p.push(eq.bands.len() as u8);
                for (hz, g) in &eq.bands {
                    p.extend([*hz as u8, (*hz >> 8) as u8, *g as i8 as u8]);
                }
                self.state.eq = Some(eq.id);
                self.pending_eq = Some(eq.id);
                self.send(io, SET_CUSTOM, &p);
                self.after(io, 1200, Timer::EqCheck(false));
            }
            Change::Gestures(list) if !list.is_empty() => {
                let mut p = vec![list.len() as u8];
                for (s, g, a) in list {
                    self.state.gestures.insert((s, g), a);
                    p.extend([s as u8, 1, g, a]);
                }
                self.send(io, SET_GESTURES, &p);
            }
            Change::Find(on) => {
                self.state.finding = on;
                self.send(io, FIND, &[on as u8]);
                self.cancel(|t| *t == Timer::FindStop);
                if on {
                    self.after(io, 30_000, Timer::FindStop);
                }
                return;
            }
            Change::Fit(true) if self.can_fit() && !self.state.fitting => {
                self.state.fit.clear();
                self.state.message = None;
                self.state.fitting = true;
                self.send(io, FIT, &[1]);
                self.after(io, 15_000, Timer::FitEnd);
            }
            Change::Fit(false) => self.end_fit(io),
            _ => return,
        }
        io.expects = true;
    }

    fn due(&self) -> Option<u64> {
        self.timers.iter().map(|t| t.0).min()
    }

    fn tick(&mut self, io: &mut Io) {
        while let Some(i) = self.timers.iter().position(|t| t.0 <= io.now) {
            match self.timers.remove(i).1 {
                Timer::Start => self.start(io),
                Timer::Reread(c, id) => {
                    self.send(io, c, &[1, id]);
                }
                Timer::EqCheck(list) => {
                    // Take whatever the buds report from here on.
                    self.pending_eq = None;
                    self.send(io, EQ, &[]);
                    if list {
                        self.send(io, EQ_LIST, &[1, 5]);
                    }
                }
                Timer::FindStop => self.change(Change::Find(false), io),
                Timer::FitEnd => {
                    self.state.message = Some("The buds didn't send a result. Try again.".into());
                    self.end_fit(io);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(d: &mut Oppo, io: &mut Io, c: u16, p: &[u8]) {
        d.received(&frame(c, 1, p), io);
    }
    fn sent(io: &Io) -> Vec<(u16, Vec<u8>)> {
        let mut all: Vec<u8> = io.out.concat();
        std::iter::from_fn(|| take(&mut all)).map(|f| (f.0, f.2)).collect()
    }
    fn connected() -> (Oppo, Io) {
        let mut d = Oppo::new("OnePlus Buds 4");
        let mut io = Io::default();
        d.opened(&mut io);
        feed(&mut d, &mut io, 0x8103, &[0, 0x14, 0x54, 0x06]);
        feed(&mut d, &mut io, 0x8100, &[0, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]);
        feed(&mut d, &mut io, 0x8200, &[0, 4, 1, 2, 3, 4]);
        (d, io)
    }

    #[test]
    fn frames_survive_splitting_and_noise() {
        let long = vec![7u8; 300];
        let mut stream = vec![1, 0xAA, 0xFF];
        stream.extend(frame(0x8106, 3, &[0, 1, 1, 50]));
        stream.extend(frame(0x8112, 4, &long));
        let (mut buffer, mut got) = (vec![], vec![]);
        for b in stream {
            buffer.push(b);
            while let Some(f) = take(&mut buffer) {
                got.push(f);
            }
        }
        assert_eq!(got, vec![(0x8106, 3, vec![0, 1, 1, 50]), (0x8112, 4, long)]);
    }

    #[test]
    fn knows_the_model_and_sends_the_documented_mode() {
        let (mut d, mut io) = connected();
        assert_eq!(d.model().as_deref(), Some("OnePlus Buds 4"));
        assert!(d.can_find() && d.can_fit());
        io.out.clear();
        d.change(Change::Noise(Noise::Anc, Some(Level::Max)), &mut io);
        assert_eq!(sent(&io), vec![(0x0404, vec![1, 1, 0x10])]); // bit 4 is max on the Buds 4
        io.out.clear();
        d.change(Change::Noise(Noise::Anc, Some(Level::Adaptive)), &mut io);
        assert_eq!(sent(&io), vec![(0x0404, vec![1, 1, 0, 8])]); // bit 11
    }

    #[test]
    fn reads_what_the_buds_say() {
        let (mut d, mut io) = connected();
        feed(&mut d, &mut io, 0x8106, &[0, 3, 1, 92, 2, 0x80 | 88, 3, 0]);
        assert_eq!((d.state.left, d.state.right, d.state.case), (Battery::new(92, false), Battery::new(88, true), None));
        feed(&mut d, &mut io, 0x0204, &[3, 1, 1, 0, 1]); // transparency comes back as bit 8
        assert_eq!(d.state.mode, Some(Noise::Transparency));
        feed(&mut d, &mut io, 0x8109, &[0, 2, 1, 7, 2, 4]);
        assert_eq!(d.state.wear, [(Side::Left, Wear::InEar), (Side::Right, Wear::InCase)].into());
        feed(&mut d, &mut io, 0x8122, &[0, 1, 1, 0xFA, 6, 5, 2, b'M', b'e', 2, 62, 0, 3, 250, 0, 0xFE]);
        assert_eq!(d.state.custom[0].bands, vec![(62, 3), (250, -2)]);
        io.out.clear();
        feed(&mut d, &mut io, 0x0500, &[]);
        assert_eq!(sent(&io)[0].0, 0x8500);
    }

    #[test]
    fn an_old_answer_doesnt_undo_a_change() {
        let (mut d, mut io) = connected();
        let mut all = io.out.concat();
        let asked = std::iter::from_fn(|| take(&mut all)).find(|f| f.0 == NOISE).unwrap().1;
        d.change(Change::Noise(Noise::Off, None), &mut io);
        d.received(&frame(0x810C, asked, &[0, 1, 1, 0x10]), &mut io);
        assert_eq!(d.state.mode, Some(Noise::Off));
        d.received(&frame(0x810C, asked, &[0, 1, 1, 0x10]), &mut io); // a later one counts again
        assert_eq!(d.state.mode, Some(Noise::Anc));
        assert!(d.stale.is_empty());
    }

    #[test]
    fn sends_only_what_the_buds_list() {
        let mut d = Oppo::new("OPPO Enco Free");
        let mut io = Io::default();
        d.opened(&mut io);
        feed(&mut d, &mut io, 0x8100, &[0, 0b0001_1000]); // gestures and wear only
        feed(&mut d, &mut io, 0x8200, &[0, 0]);
        let list: Vec<u16> = sent(&io).iter().map(|f| f.0).collect();
        assert!(list.contains(&GESTURES) && !list.contains(&NOISE) && !list.contains(&EQ) && !list.contains(&FIRMWARE));
    }

    #[test]
    fn a_silent_pair_still_gets_asked() {
        let mut d = Oppo::new("OnePlus Buds 4");
        let mut io = Io::default();
        d.opened(&mut io);
        io.now = d.due().unwrap();
        d.tick(&mut io);
        assert!(sent(&io).iter().any(|f| f.0 == BATTERY));
    }

    #[test]
    fn the_catalog_is_whole() {
        assert!(MODELS.len() > 120);
        for m in MODELS {
            assert!(m.modes.is_empty() || m.bit(1).is_some(), "{} can't be switched off", m.id);
        }
    }
}
