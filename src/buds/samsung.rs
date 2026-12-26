//! Samsung Galaxy Buds. They send their whole state when the channel opens and a shorter status when
//! something changes. Protocol facts from GalaxyBudsClient.
//!
//! Frame: FD, length and flags (little endian), message, payload, CRC, DD. The first Galaxy Buds use
//! FE ... EE with one byte each for type and length.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    Buds,
    Plus,
    Live,
    Pro,
    Buds2,
    Buds2Pro,
    Fe,
    Core,
    Buds3,
    Buds3Pro,
    Buds3Fe,
    Buds4,
    Buds4Pro,
    On,
}
use Model as M;

impl Model {
    pub fn named(name: &str) -> Option<Model> {
        let n = name.to_lowercase().replace("buds ", "buds");
        // The longer names first.
        [
            ("buds4pro", M::Buds4Pro), ("buds4 pro", M::Buds4Pro), ("buds4", M::Buds4), ("buds3 pro", M::Buds3Pro), ("buds3 fe", M::Buds3Fe),
            ("buds3", M::Buds3), ("buds2 pro", M::Buds2Pro), ("buds2", M::Buds2), ("budscore", M::Core), ("budsfe", M::Fe), ("budson", M::On),
            ("galaxy able", M::On), ("budslive", M::Live), ("budspro", M::Pro), ("buds+", M::Plus), ("galaxy buds", M::Buds),
        ]
        .into_iter()
        .find(|m| n.contains(m.0))
        .map(|m| m.1)
    }
    fn title(self) -> &'static str {
        [
            "Galaxy Buds", "Galaxy Buds+", "Galaxy Buds Live", "Galaxy Buds Pro", "Galaxy Buds2", "Galaxy Buds2 Pro", "Galaxy Buds FE", "Galaxy Buds Core",
            "Galaxy Buds3", "Galaxy Buds3 Pro", "Galaxy Buds3 FE", "Galaxy Buds4", "Galaxy Buds4 Pro", "Galaxy Buds On",
        ][self as usize]
    }
    /// Off, noise cancelling and ambient sound in one setting; older models have only one of the two.
    fn three_modes(self) -> bool {
        !matches!(self, M::Buds | M::Plus | M::Live | M::On)
    }
    fn high_and_low(self) -> bool {
        matches!(self, M::Pro | M::Fe | M::Core | M::Buds3Fe)
    }
    fn new_generation(self) -> bool {
        matches!(self, M::Buds4 | M::Buds4Pro | M::On)
    }
    /// Where the extended status has the charging bits, and from which revision.
    fn charging(self) -> Option<(usize, u8)> {
        match self {
            M::Buds2 => Some((36, 10)),
            M::Buds2Pro => Some((43, 11)),
            M::Buds3 | M::Buds3Pro => Some((42, 0)),
            M::Buds | M::Plus | M::Live | M::Pro => None,
            _ => Some((43, 0)),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Timer {
    Ask,
    FindStop,
    FitEnd,
    Message,
}

pub struct Samsung {
    model: Option<Model>,
    state: State,
    buffer: Vec<u8>,
    high: bool,
    adaptive: bool,
    last: Option<u8>,
    timers: Vec<(u64, Timer)>,
}

impl Samsung {
    pub fn new(name: &str) -> Self {
        Self { model: Model::named(name), state: State::default(), buffer: vec![], high: true, adaptive: false, last: None, timers: vec![] }
    }

    fn is(&self, f: impl Fn(Model) -> bool) -> bool {
        self.model.is_some_and(f)
    }

    fn send(&self, io: &mut Io, message: u8, payload: &[u8]) {
        let first = self.model == Some(M::Buds);
        let size = payload.len() + 3;
        let mut b = if first { vec![0xFE, 0, size as u8] } else { vec![0xFD, size as u8, (size >> 8) as u8] };
        b.push(message);
        b.extend(payload);
        b.extend(crc_xmodem(&b[3..]).to_le_bytes());
        b.push(if first { 0xEE } else { 0xDD });
        io.out.push(b);
    }

    fn after(&mut self, io: &Io, ms: u64, t: Timer) {
        self.cancel(t);
        self.timers.push((io.now + ms, t));
    }
    fn cancel(&mut self, t: Timer) {
        self.timers.retain(|x| x.1 != t);
    }

    fn handle(&mut self, message: u8, p: &[u8], io: &mut Io) {
        match message {
            0x61 => {
                self.cancel(Timer::Ask);
                self.extended(p);
                // Samsung's app introduces itself here: version 1, not a Samsung phone, Android 34.
                self.send(io, 0x88, &[1, 2, 34]);
            }
            // The answer to a new mode is the one they use. Buds Pro stay off unless both are worn.
            0x42 if p.len() >= 2 && p[0] == 0x78 => {
                let worn = [Side::Left, Side::Right].iter().all(|s| self.state.wear.get(s) == Some(&Wear::InEar));
                if self.last.is_some_and(|l| l != p[1]) && !worn {
                    self.noise(p[1]);
                    self.state.message = Some("Wear both earbuds to use this mode.".into());
                    self.after(io, 5000, Timer::Message);
                }
            }
            0x60 if p.len() >= 7 => {
                let charging = if self.is(|m| m.charging().is_none()) { None } else { p.get(7).copied() };
                self.batteries(p[1], p[2], p[5], p[6], charging);
            }
            0x77 if !p.is_empty() => self.noise(p[0]),
            0x81 if !p.is_empty() => self.state.mode = Some(if p[0] == 1 { Noise::Transparency } else { Noise::Off }),
            0x9B if !p.is_empty() => self.state.mode = Some(if p[0] == 1 { Noise::Anc } else { Noise::Off }),
            0x9E if p.len() >= 2 && self.state.fitting => {
                let r = |b: u8| [Fit::Poor, Fit::Good, Fit::NotMeasured][b.min(2) as usize];
                self.state.fit = [(Side::Left, r(p[0])), (Side::Right, r(p[1]))].into();
                self.change(Change::Fit(false), io);
            }
            0xA1 => {
                self.cancel(Timer::FindStop);
                self.state.finding = false;
            }
            _ => {}
        }
    }

    fn extended(&mut self, p: &[u8]) {
        let (Some(model), true) = (self.model, p.len() >= 12) else { return };
        let charging = model.charging().filter(|c| p[0] >= c.1).and_then(|c| p.get(c.0).copied());
        self.batteries(p[2], p[3], p[6], p[7], charging);
        let eq = match model {
            M::Buds => if p[10] == 1 { p[11] % 5 + 1 } else { 0 },
            M::Plus => p[11],
            _ => p[9],
        };
        self.state.eq = Some(eq).filter(|e| *e <= 5);
        if let Some(on) = p.get(46).filter(|_| model.new_generation()) {
            self.state.switches.insert(Switch::WearDetection, *on == 1);
        }
        let on = |b: u8, m| Some(if b == 1 { m } else { Noise::Off });
        match model {
            M::Buds => self.state.mode = on(p[7], Noise::Transparency),
            M::Plus => self.state.mode = on(p[8], Noise::Transparency),
            M::Live => self.state.mode = p.get(12).and_then(|b| on(*b, Noise::Anc)),
            M::On => {}
            _ => {
                if let Some(l) = p.get(24).filter(|_| model.high_and_low()) {
                    self.high = *l == 1;
                    // Known while ANC is off too, so turning it on doesn't change the strength.
                    self.state.level = Some(if self.high { Level::Max } else { Level::Mild });
                }
                if let Some(m) = p.get(12) {
                    self.noise(*m);
                }
            }
        }
    }

    /// `placement` has a place per bud: 0 not connected, 1 worn, 2 out of the ear, 3 and 4 in the case.
    fn batteries(&mut self, left: u8, right: u8, placement: u8, case: u8, charging: Option<u8>) {
        let first = self.model == Some(M::Buds);
        let c = charging.unwrap_or(0);
        let places = if first {
            // The first model only says which buds are worn, and a level of 0 for one that's away.
            [if placement & 0x10 != 0 { 1 } else { 2 }, if placement & 1 != 0 { 1 } else { 2 }]
        } else {
            [placement >> 4, placement & 15]
        };
        let bud = |level, place, bit| if level == 0 || place == 0 { None } else { Battery::new(level, c & bit != 0) };
        self.state.left = bud(left, places[0], 0x10);
        self.state.right = bud(right, places[1], 0x04);
        // The case's level is only known while a bud is in it; 101 and up stand for unknown.
        let seen = !first && case > 0 && places.iter().any(|p| matches!(p, 3 | 4));
        self.state.case = if seen { Battery::new(case, c & 1 != 0) } else { None };
        self.state.wear = [Side::Left, Side::Right]
            .into_iter()
            .zip(places)
            .filter_map(|(s, p)| Some((s, match p { 1 => Wear::InEar, 2 => Wear::OutOfEar, 3 | 4 => Wear::InCase, _ => return None })))
            .collect();
    }

    fn noise(&mut self, code: u8) {
        let (mode, level) = match code {
            0 => (Noise::Off, self.state.level),
            1 if self.is(Model::high_and_low) => (Noise::Anc, Some(if self.high { Level::Max } else { Level::Mild })),
            1 => (Noise::Anc, self.levels().first().copied()),
            2 => (Noise::Transparency, self.state.level),
            3 => {
                self.adaptive = true;
                (Noise::Anc, Some(Level::Adaptive))
            }
            _ => return,
        };
        self.state.mode = Some(mode);
        self.state.level = level;
    }
}

impl Driver for Samsung {
    fn state(&self) -> &State {
        &self.state
    }
    fn state_mut(&mut self) -> &mut State {
        &mut self.state
    }
    fn model(&self) -> Option<String> {
        self.model.map(|m| m.title().into())
    }
    fn noise_modes(&self) -> Vec<Noise> {
        match self.model {
            None | Some(M::On) => vec![],
            Some(M::Buds | M::Plus) => vec![Noise::Off, Noise::Transparency],
            Some(M::Live) => vec![Noise::Off, Noise::Anc],
            _ => Noise::ALL.to_vec(),
        }
    }
    fn levels(&self) -> Vec<Level> {
        if self.is(Model::high_and_low) {
            vec![Level::Max, Level::Mild]
        } else if self.adaptive || matches!(self.model, Some(M::Buds4 | M::Buds4Pro)) {
            vec![Level::Max, Level::Adaptive]
        } else {
            vec![] // others may have Adaptive too; it's offered once they've been seen using it
        }
    }
    fn presets(&self) -> Vec<(u8, String)> {
        ["Off", "Bass boost", "Soft", "Dynamic", "Clear", "Treble boost"].iter().enumerate().map(|(i, n)| (i as u8, n.to_string())).collect()
    }
    fn can_find(&self) -> bool {
        self.state.left.is_some() || self.state.right.is_some()
    }
    fn can_fit(&self) -> bool {
        self.is(|m| m.three_modes() && m != M::Pro) && self.state.left.is_some()
    }

    fn opened(&mut self, io: &mut Io) {
        self.buffer.clear();
        self.timers.clear();
        (self.state.finding, self.state.fitting) = (false, false);
        // They send their state on their own; asking covers a channel that was already open.
        self.after(io, 1500, Timer::Ask);
    }

    fn received(&mut self, bytes: &[u8], io: &mut Io) {
        self.buffer.extend(bytes);
        loop {
            let Some(at) = self.buffer.iter().position(|b| matches!(b, 0xFD | 0xFE)) else {
                self.buffer.clear();
                return;
            };
            self.buffer.drain(..at);
            let b = &self.buffer;
            if b.len() < 3 {
                return;
            }
            let first = b[0] == 0xFE;
            let header = b[1] as usize | (b[2] as usize) << 8;
            let size = if first { b[2] as usize } else { header & 0x3FF };
            if size >= 3 && b.len() < size + 4 {
                return;
            }
            let good = size >= 3
                && b[size + 3] == if first { 0xEE } else { 0xDD }
                && crc_xmodem(&b[3..size + 1]).to_le_bytes() == b[size + 1..size + 3];
            if !good {
                self.buffer.remove(0);
                continue;
            }
            let f: Vec<u8> = self.buffer.drain(..size + 4).collect();
            // Long messages (logs, firmware) come in pieces; nothing the app uses does.
            if first || header & 0x2000 == 0 {
                self.handle(f[3], &f[4..size + 1], io);
            }
        }
    }

    fn refresh(&mut self, _: &mut Io) {}

    fn change(&mut self, change: Change, io: &mut Io) {
        match change {
            Change::Noise(mode, level) if self.noise_modes().contains(&mode) => {
                self.state.mode = Some(mode);
                if mode == Noise::Anc {
                    self.state.level = level;
                }
                match self.model {
                    Some(M::Buds | M::Plus) => self.send(io, 0x80, &[(mode == Noise::Transparency) as u8]),
                    Some(M::Live) => self.send(io, 0x98, &[(mode == Noise::Anc) as u8]),
                    _ => {
                        if let Some(l) = level.filter(|_| mode == Noise::Anc && self.is(Model::high_and_low)) {
                            self.high = l == Level::Max;
                            self.send(io, 0x83, &[self.high as u8]);
                        }
                        let code = match mode {
                            Noise::Off => 0,
                            Noise::Anc => if level == Some(Level::Adaptive) { 3 } else { 1 },
                            Noise::Transparency => 2,
                        };
                        self.last = Some(code);
                        self.send(io, 0x78, &[code]);
                    }
                }
            }
            Change::Eq(id) if self.state.eq.is_some() && id <= 5 => {
                self.state.eq = Some(id);
                if self.model == Some(M::Buds) {
                    self.send(io, 0x86, &if id == 0 { [0, 0] } else { [1, id + 4] });
                } else {
                    self.send(io, 0x86, &[id]);
                }
            }
            Change::Switch(Switch::WearDetection, on) if self.state.switches.contains_key(&Switch::WearDetection) => {
                self.state.switches.insert(Switch::WearDetection, on);
                self.send(io, 0x6C, &[on as u8]);
            }
            Change::Find(on) => {
                self.state.finding = on;
                self.send(io, if on { 0xA0 } else { 0xA1 }, &[]);
                self.cancel(Timer::FindStop);
                if on {
                    self.after(io, 30_000, Timer::FindStop);
                }
            }
            Change::Fit(true) if self.can_fit() && !self.state.fitting => {
                self.state.fit.clear();
                self.state.message = None;
                if [Side::Left, Side::Right].iter().any(|s| self.state.wear.get(s) != Some(&Wear::InEar)) {
                    self.state.message = Some("Put both earbuds in your ears first.".into());
                    return;
                }
                self.state.fitting = true;
                self.send(io, 0x9D, &[1]);
                self.after(io, 20_000, Timer::FitEnd);
            }
            Change::Fit(false) if self.state.fitting => {
                self.state.fitting = false;
                self.cancel(Timer::FitEnd);
                self.send(io, 0x9D, &[0]);
            }
            _ => {}
        }
    }

    fn due(&self) -> Option<u64> {
        self.timers.iter().map(|t| t.0).min()
    }
    fn tick(&mut self, io: &mut Io) {
        while let Some(i) = self.timers.iter().position(|t| t.0 <= io.now) {
            match self.timers.remove(i).1 {
                Timer::Ask => self.send(io, 0x26, &[]),
                Timer::FindStop => self.change(Change::Find(false), io),
                Timer::Message => self.state.message = None,
                Timer::FitEnd => {
                    self.state.message = Some("The earbuds didn't send a result. Try again.".into());
                    self.change(Change::Fit(false), io);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(d: &Samsung, m: u8, p: &[u8]) -> Vec<u8> {
        let mut io = Io::default();
        d.send(&mut io, m, p);
        io.out.remove(0)
    }

    #[test]
    fn reads_the_state_and_changes_the_mode() {
        let mut d = Samsung::new("Galaxy Buds Pro (12AB)");
        let mut io = Io::default();
        d.opened(&mut io);
        let mut p = vec![0u8; 50];
        (p[2], p[3], p[6], p[7], p[9], p[12], p[24]) = (80, 75, 0x13, 60, 2, 2, 0);
        let bytes = message(&d, 0x61, &p);
        for b in bytes {
            d.received(&[b], &mut io);
        }
        assert_eq!((d.state.left, d.state.right, d.state.case), (Battery::new(80, false), Battery::new(75, false), Battery::new(60, false)));
        assert_eq!((d.state.mode, d.state.eq), (Some(Noise::Transparency), Some(2)));
        assert_eq!(io.out.last().unwrap(), &message(&d, 0x88, &[1, 2, 34]));
        io.out.clear();
        d.change(Change::Noise(Noise::Anc, Some(Level::Max)), &mut io);
        assert_eq!(io.out, vec![message(&d, 0x83, &[1]), message(&d, 0x78, &[1])]);
        assert_eq!(io.out[1][..5], [0xFD, 4, 0, 0x78, 1]);
    }

    #[test]
    fn a_wrong_checksum_is_dropped() {
        let mut d = Samsung::new("Galaxy Buds2");
        let mut io = Io::default();
        let mut bad = message(&d, 0x77, &[1]);
        bad[4] = 2;
        bad.extend(message(&d, 0x77, &[0]));
        d.received(&bad, &mut io);
        assert_eq!(d.state.mode, Some(Noise::Off));
    }

    #[test]
    fn the_first_buds_have_their_own_frame() {
        let d = Samsung::new("Galaxy Buds (1234)");
        assert_eq!(d.model, Some(M::Buds));
        let b = message(&d, 0x80, &[1]);
        assert_eq!((b[0], b[2], *b.last().unwrap()), (0xFE, 4, 0xEE));
    }
}
