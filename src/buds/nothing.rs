//! Nothing and CMF earbuds and headphones. Everything is asked for, and only what they answer is
//! shown, so no model list is needed. Protocol facts from omarchy-nothing-ear and ear-web.
//!
//! Frame: 55, control, command, length (little endian each), counter, payload, CRC.

use super::*;

const READS: [u16; 11] = [0xC042, 0xC007, 0xC01E, 0xC00E, 0xC041, 0xC050, 0xC01F, 0xC044, 0xC04E, 0xC04F, 0xC018];
const LEVELS: [(u8, Level); 4] = [(1, Level::Max), (2, Level::Moderate), (3, Level::Mild), (4, Level::Adaptive)];
/// Bass, mid, treble: the buds keep them in another order.
const BANDS: [usize; 3] = [2, 0, 1];

pub struct Nothing {
    name: String,
    state: State,
    buffer: Vec<u8>,
    counter: u8,
    queue: Queue<(u16, Vec<u8>)>,
    /// Newer models have listening modes in place of the presets.
    listening: bool,
    /// The custom EQ as the buds sent it, with the frequency and width of each band.
    raw: Vec<u8>,
    find_until: Option<u64>,
}

fn float(p: &[u8], i: usize) -> f32 {
    let v = f32::from_le_bytes([p[i], p[i + 1], p[i + 2], p[i + 3]]);
    if v.is_finite() { v.clamp(-1e5, 1e5) } else { 0.0 }
}

impl Nothing {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_lowercase(), state: State::default(), buffer: vec![], counter: 0, queue: Queue::default(), listening: false, raw: vec![],
            find_until: None,
        }
    }

    fn add(&mut self, c: u16, p: &[u8]) {
        self.queue.add((c, p.to_vec()));
    }

    fn pump(&mut self, io: &mut Io) {
        if let Some((c, p)) = self.queue.next(io.now) {
            self.counter = self.counter.wrapping_add(1);
            io.out.push(frame(c, self.counter, &p));
        }
    }

    fn handle(&mut self, c: u16, p: &[u8]) {
        let s = &mut self.state;
        let Some(first) = p.first().copied() else { return };
        match c {
            0xC007 | 0xE001 => {
                (s.left, s.right, s.case, s.single) = (None, None, None, None);
                for e in p[1..].chunks_exact(2).take(first as usize) {
                    let b = Battery::flagged(e[1]);
                    match e[0] {
                        2 => s.left = b,
                        3 => s.right = b,
                        4 => s.case = b,
                        6 => s.single = b,
                        _ => {}
                    }
                }
            }
            0xC01E | 0xE003 => self.noise(p),
            0xC042 => s.firmware = Some(text(p)),
            0xC00E if p.len() > 2 => drop(s.switches.insert(Switch::WearDetection, p[2] == 1)),
            0xC041 => drop(s.switches.insert(Switch::LowLatency, first == 1)),
            0xC050 => {
                self.listening = true;
                s.eq = Some(first);
            }
            // Newer models answer this too, but play the listening mode.
            0xC01F if !self.listening => s.eq = Some(first),
            0xC044 if first == 3 && p.len() >= 44 && s.eq.is_some() => {
                let bands: Vec<(i32, i32)> = BANDS.iter().map(|b| (float(p, 10 + b * 13) as i32, float(p, 6 + b * 13).round() as i32)).collect();
                if bands.iter().all(|b| (20..=20000).contains(&b.0)) {
                    self.raw = p.to_vec();
                    s.custom = vec![CustomEq { id: if self.listening { 6 } else { 5 }, name: "Custom".into(), min: -6, max: 6, bands }];
                }
            }
            0xC04E if p.len() >= 2 => {
                s.switches.insert(Switch::BassBoost, first == 1);
                s.bass = Some((p[1] as i32 / 2).clamp(1, 5));
            }
            0xC04F => drop(s.switches.insert(Switch::SpatialAudio, first != 0)),
            0xC018 => {
                // Device (4 is the case), 1, kind, action.
                s.gestures = p[1..]
                    .chunks_exact(4)
                    .take(first as usize)
                    .filter_map(|e| {
                        let side = match e[0] { 2 => Side::Left, 3 => Side::Right, _ => return None };
                        let gesture = match e[2] { 2 => 2, 3 => 3, 7 => 4, _ => return None };
                        Some(((side, gesture), e[3]))
                    })
                    .collect();
            }
            _ => {}
        }
    }

    fn noise(&mut self, p: &[u8]) {
        let has_levels = !self.levels().is_empty();
        let s = &mut self.state;
        for e in p.chunks(3).filter(|e| e.len() >= 2) {
            let known = LEVELS.iter().find(|l| l.0 == e[1]).map(|l| l.1);
            match (e[0], e[1]) {
                (1, 0 | 5) => s.mode = Some(Noise::Off),
                (1, 7 | 0xFE) => s.mode = Some(Noise::Transparency),
                (1, _) if known.is_some() => {
                    s.mode = Some(Noise::Anc);
                    s.level = known.filter(|_| has_levels);
                }
                (2, _) if known.is_some() && s.mode != Some(Noise::Anc) && has_levels => s.level = known,
                _ => {}
            }
        }
    }

    fn eq_command(&self) -> (u16, u16) {
        if self.listening { (0xF01D, 0xC050) } else { (0xF010, 0xC01F) }
    }
}

fn frame(c: u16, counter: u8, p: &[u8]) -> Vec<u8> {
    let mut b = vec![0x55, 0x60, 1, c as u8, (c >> 8) as u8, p.len() as u8, (p.len() >> 8) as u8, counter];
    b.extend(p);
    b.extend(crc_modbus(&b).to_le_bytes());
    b
}

impl Driver for Nothing {
    fn state(&self) -> &State {
        &self.state
    }
    fn state_mut(&mut self) -> &mut State {
        &mut self.state
    }
    fn noise_modes(&self) -> Vec<Noise> {
        Noise::ALL.to_vec()
    }
    fn levels(&self) -> Vec<Level> {
        if self.name.contains("ear (1)") || self.name == "cmf buds" || self.name.contains("buds 2a") { vec![] } else { LEVELS.iter().map(|l| l.1).collect() }
    }
    fn presets(&self) -> Vec<(u8, String)> {
        let mut p: Vec<(u8, String)> = if self.listening {
            vec![(if self.state.eq == Some(7) { 7 } else { 0 }, "Default"), (1, "Rock"), (2, "Electronic"), (3, "Pop"), (4, "Vocals"), (5, "Classical")]
        } else {
            vec![(0, "Balanced"), (3, "More bass"), (2, "More treble"), (1, "More voice")]
        }
        .into_iter()
        .map(|(i, n)| (i, n.to_string()))
        .collect();
        p.extend(self.state.custom.iter().map(|c| (c.id, c.name.clone())));
        p
    }
    fn bass_range(&self) -> (i32, i32) {
        (1, 5)
    }
    fn can_find(&self) -> bool {
        self.state.lowest().is_some()
    }
    fn actions(&self, _: u8) -> Vec<(u8, &'static str)> {
        vec![
            (1, "None"), (2, "Play / Pause"), (8, "Previous track"), (9, "Next track"), (0x0A, "Noise control"), (0x0B, "Voice assistant"),
            (0x12, "Volume up"), (0x13, "Volume down"),
        ]
    }

    fn opened(&mut self, io: &mut Io) {
        self.buffer.clear();
        self.queue.clear();
        self.find_until = None;
        self.state.finding = false;
        for c in READS {
            self.add(c, &[]);
        }
        self.pump(io);
    }

    fn received(&mut self, bytes: &[u8], io: &mut Io) {
        self.buffer.extend(bytes);
        loop {
            let Some(at) = self.buffer.iter().position(|b| *b == 0x55) else {
                self.buffer.clear();
                break;
            };
            self.buffer.drain(..at);
            let b = &self.buffer;
            if b.len() < 8 {
                break;
            }
            let (crc, n) = (if b[1] & 0x20 != 0 { 2 } else { 0 }, b[5] as usize | (b[6] as usize) << 8);
            if n <= 1024 && b.len() < 8 + n + crc {
                break;
            }
            if n > 1024 || (crc == 2 && crc_modbus(&b[..8 + n]).to_le_bytes() != b[8 + n..10 + n]) {
                self.buffer.remove(0);
                continue;
            }
            let f: Vec<u8> = self.buffer.drain(..8 + n + crc).collect();
            let c = f[3] as u16 | (f[4] as u16) << 8;
            // The low bits of the control field say whether a request worked.
            if c >= 0xE000 || f[1] & 0x1F == 0 {
                self.handle(c | 0x8000, &f[8..8 + n]);
            }
            if c < 0x8000 && self.queue.current.as_ref().is_some_and(|q| q.0 == c | 0x8000) {
                self.queue.answered();
            }
        }
        self.pump(io);
    }

    fn refresh(&mut self, io: &mut Io) {
        self.add(0xC007, &[]);
        self.pump(io);
    }

    fn change(&mut self, change: Change, io: &mut Io) {
        match change {
            Change::Noise(mode, level) if self.state.mode.is_some() => {
                let code = match mode {
                    Noise::Off => 5,
                    Noise::Transparency => 7,
                    Noise::Anc => LEVELS.iter().find(|l| Some(l.1) == level).map_or(1, |l| l.0),
                };
                self.state.mode = Some(mode);
                if mode == Noise::Anc {
                    self.state.level = level;
                }
                self.add(0xF00F, &[1, code, 0]);
                self.add(0xC01E, &[]);
            }
            Change::Eq(id) if self.state.eq.is_some() => {
                self.state.eq = Some(id);
                let (set, get) = self.eq_command();
                self.add(set, &[id, 0]);
                self.add(get, &[]);
            }
            Change::CustomEq(gains) if self.raw.len() >= 44 && gains.len() == 3 => {
                let Some(c) = self.state.custom.first_mut() else { return };
                let id = c.id;
                // Turned down by the highest band, so nothing clips.
                let top = gains.iter().copied().max().unwrap_or(0).clamp(0, 6);
                self.raw[1..5].copy_from_slice(&(-(top as f32)).to_le_bytes());
                for ((g, band), shown) in gains.iter().zip(BANDS).zip(&mut c.bands) {
                    shown.1 = (*g).clamp(-6, 6);
                    self.raw[6 + band * 13..10 + band * 13].copy_from_slice(&(shown.1 as f32).to_le_bytes());
                }
                let mut p = self.raw.clone();
                p.resize(53, 0);
                self.state.eq = Some(id);
                self.add(0xF041, &p);
                self.add(self.eq_command().0, &[id, 0]);
            }
            Change::Switch(s, on) if self.state.switches.contains_key(&s) => {
                self.state.switches.insert(s, on);
                let bass = self.state.bass.unwrap_or(3) as u8 * 2;
                match s {
                    Switch::WearDetection => self.add(0xF004, &[1, 1, on as u8]),
                    Switch::SpatialAudio => self.add(0xF052, &[on as u8, 0]),
                    Switch::BassBoost => self.add(0xF051, &[on as u8, bass]),
                    Switch::LowLatency => self.add(0xF040, &[if on { 1 } else { 2 }, 0]),
                    _ => {}
                }
            }
            Change::Bass(v) if (1..=5).contains(&v) => {
                let Some(on) = self.state.switches.get(&Switch::BassBoost).copied() else { return };
                self.state.bass = Some(v);
                self.add(0xF051, &[on as u8, v as u8 * 2]);
            }
            Change::Gestures(list) => {
                for (s, g, a) in list {
                    let kind = match g { 2 => 2, 3 => 3, 4 => 7, _ => continue };
                    self.state.gestures.insert((s, g), a);
                    self.add(0xF003, &[1, s as u8 + 1, 1, kind, a]);
                }
            }
            Change::Find(on) => {
                self.state.finding = on;
                self.find_until = on.then_some(io.now + 30_000);
                if self.name.contains("ear (1)") {
                    self.add(0xF002, &[on as u8]);
                } else if self.state.single.is_some() || self.name.contains("headphone") {
                    self.add(0xF002, &[6, on as u8]);
                } else {
                    self.add(0xF002, &[2, on as u8]);
                    self.add(0xF002, &[3, on as u8]);
                }
            }
            _ => {}
        }
        self.pump(io);
    }

    fn due(&self) -> Option<u64> {
        [self.queue.deadline, self.find_until].into_iter().flatten().min()
    }
    fn tick(&mut self, io: &mut Io) {
        if self.find_until.is_some_and(|t| t <= io.now) {
            self.change(Change::Find(false), io);
        }
        self.pump(io);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_changes() {
        let mut d = Nothing::new("Nothing Ear (2)");
        let mut io = Io::default();
        d.opened(&mut io);
        assert_eq!(io.out, vec![frame(0xC042, 1, &[])]);
        let answer = |c, p: &[u8]| {
            let mut f = frame(c, 1, p);
            f.truncate(f.len() - 2);
            let crc = crc_modbus(&f).to_le_bytes();
            f.extend(crc);
            f
        };
        d.received(&answer(0x4042, b"1.0.1"), &mut io);
        assert_eq!(io.out.len(), 2); // the next one went out
        d.received(&answer(0x4007, &[3, 2, 50, 3, 0x80 | 51, 4, 99]), &mut io);
        d.received(&answer(0x401E, &[1, 2, 0]), &mut io);
        assert_eq!((d.state.left, d.state.right, d.state.level), (Battery::new(50, false), Battery::new(51, true), Some(Level::Moderate)));
        d.queue.clear();
        io.out.clear();
        d.change(Change::Noise(Noise::Transparency, None), &mut io);
        assert_eq!(io.out[0][3..11], [0x0F, 0xF0, 3, 0, d.counter, 1, 7, 0]);
    }
}
