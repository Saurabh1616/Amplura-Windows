//! Sony WF, WH and WI models, LinkBuds and ULT WEAR. There are two versions of the protocol; the
//! answer to the first message says which, and a list of functions says what the model has. Protocol
//! facts from SonyHeadphonesClient (both) and Gadgetbridge.
//!
//! Frame: 3E, type, sequence, length (big endian), payload, sum, 3C. 3C, 3D and 3E are escaped in between.

use super::*;

const MANUAL: u8 = 0xA0;

#[derive(Default)]
pub struct Sony {
    state: State,
    v1: bool,
    functions: Vec<u8>,
    buffer: Vec<u8>,
    overflowed: bool,
    sequence: u8,
    queue: Queue<Vec<u8>>,
    /// The last noise message, so a new mode leaves the ambient level and focus on voices as they were.
    noise: Vec<u8>,
    presets: Vec<u8>,
    blocked: bool,
}

#[rustfmt::skip]
fn preset_name(id: u8) -> Option<&'static str> {
    Some(match id {
        0x00 => "Off", 0x01 => "Rock", 0x02 => "Pop", 0x03 => "Jazz", 0x04 => "Dance", 0x05 => "EDM", 0x06 => "R&B / Hip-Hop", 0x07 => "Acoustic",
        0x10 => "Bright", 0x11 => "Excited", 0x12 => "Mellow", 0x13 => "Relaxed", 0x14 => "Vocal", 0x15 => "Treble boost", 0x16 => "Bass boost",
        0x17 => "Speech", 0x30 => "Heavy", 0x31 => "Clear", 0x32 => "Hard", 0x33 => "Soft", MANUAL => "Manual", 0xA1 => "Custom 1", 0xA2 => "Custom 2",
        0xA3 => "Custom 3", 0xA4 => "Custom 4", 0xA5 => "Custom 5", _ => return None,
    })
}

fn frame(kind: u8, sequence: u8, payload: &[u8]) -> Vec<u8> {
    let mut b = vec![kind, sequence];
    b.extend((payload.len() as u32).to_be_bytes());
    b.extend(payload);
    b.push(b.iter().fold(0u8, |a, x| a.wrapping_add(*x)));
    let mut out = vec![0x3E];
    for x in b {
        if matches!(x, 0x3C..=0x3E) { out.extend([0x3D, x & 0xEF]) } else { out.push(x) }
    }
    out.push(0x3C);
    out
}

impl Sony {
    fn has(&self, f: u8) -> bool {
        self.functions.contains(&f)
    }
    fn pick(&self, l: &[(u8, u8)]) -> Option<u8> {
        l.iter().find(|x| self.has(x.0)).map(|x| x.1)
    }
    fn noise_type(&self) -> Option<u8> {
        self.pick(if self.v1 { &[(0x62, 0x02)] } else { &[(0x6D, 0x19), (0x6B, 0x17), (0x6A, 0x16), (0x68, 0x15), (0x67, 0x22)] })
    }
    fn eq_type(&self) -> Option<u8> {
        self.pick(if self.v1 { &[(0x51, 0x01), (0x53, 0x03)] } else { &[(0x50, 0x00), (0x52, 0x02)] })
    }

    fn pump(&mut self, io: &mut Io) {
        if let Some(p) = self.queue.next(io.now) {
            io.out.push(frame(0x0C, self.sequence, &p));
        }
    }

    fn read_frame(&mut self, io: &mut Io) {
        let mut b = vec![];
        let mut escaped = false;
        for x in std::mem::take(&mut self.buffer) {
            if x == 0x3D && !escaped {
                escaped = true;
                continue;
            }
            b.push(if escaped { x | 0x10 } else { x });
            escaped = false;
        }
        if b.len() < 7 {
            return;
        }
        let sum = b.pop();
        let n = u32::from_be_bytes([b[2], b[3], b[4], b[5]]) as usize;
        if sum != Some(b.iter().fold(0u8, |a, x| a.wrapping_add(*x))) || n != b.len() - 6 {
            return;
        }
        if b[0] == 1 {
            self.sequence = b[1]; // an acknowledgement has the number for the next command
            self.queue.answered();
            return;
        }
        io.out.push(frame(1, 1 - (b[1] & 1), &[]));
        if b[0] == 0x0C && n > 0 {
            self.handle(&b[6..]);
        }
    }

    fn handle(&mut self, p: &[u8]) {
        let v2 = !self.v1;
        match p[0] {
            0x01 => {
                self.v1 = p.len() < 8;
                for q in [[4, 1], [4, 2], [6, 0]] {
                    self.queue.add(q.to_vec());
                }
            }
            0x05 if p.len() > 3 => {
                let Some(t) = p.get(3..3 + p[2] as usize).map(text) else { return };
                match p[1] {
                    1 => self.state.product = Some(t),
                    2 => self.state.firmware = Some(t),
                    _ => {}
                }
            }
            0x07 if p.len() > 3 => {
                self.functions = p[3..].iter().step_by(if v2 { 2 } else { 1 }).copied().collect();
                self.ask_batteries();
                if let Some(t) = self.noise_type() {
                    self.queue.add(vec![0x66, t]);
                }
                if let Some(t) = self.eq_type() {
                    self.queue.add(vec![0x50, t, 1]);
                    self.queue.add(vec![0x52, t]);
                    self.queue.add(vec![0x56, t]);
                }
                for (f, q) in if v2 { [(0xF1, 0x01), (0xFA, 0x0A)] } else { [(0xF3, 0x03), (0xF3, 0)] } {
                    if q != 0 && self.has(f) {
                        self.queue.add(vec![0xF6, q]);
                    }
                }
            }
            0x11 | 0x13 if !v2 => self.battery(p),
            0x23 | 0x25 if v2 => self.battery(p),
            0x67 | 0x69 => self.read_noise(p),
            // 1 while they're in a mode that has no equalizer.
            0x53 | 0x55 if p.len() >= 3 && Some(p[1]) == self.eq_type() => {
                self.blocked = p[2] == 1;
                if self.blocked {
                    self.state.eq = None;
                } else if p[0] == 0x55 {
                    self.queue.add(vec![0x56, p[1]]);
                }
            }
            0x51 if p.len() > 5 && Some(p[1]) == self.eq_type() => {
                let mut i = 5;
                self.presets.clear();
                for _ in 0..p[4] {
                    let (Some(id), Some(n)) = (p.get(i), p.get(i + 1)) else { break };
                    self.presets.push(*id);
                    i += 2 + *n as usize;
                }
            }
            0x57 | 0x59 => self.read_eq(p),
            0xF7 | 0xF9 if p.len() >= 3 => match (v2, p[1]) {
                // Here 0 is on.
                (true, 0x01) => drop(self.state.switches.insert(Switch::WearDetection, p[2] == 0)),
                (true, 0x0A) => drop(self.state.switches.insert(Switch::SmartVolume, p[2] == 0)),
                (false, 0x03) if p.len() > 3 => drop(self.state.switches.insert(Switch::WearDetection, p[3] == 1)),
                _ => {}
            },
            _ => {}
        }
    }

    fn ask_batteries(&mut self) {
        let (code, kinds): (u8, [&[(u8, u8)]; 3]) = if self.v1 {
            (0x10, [&[(0x11, 0)], &[(0x15, 1)], &[(0x18, 2)]])
        } else {
            (0x22, [&[(0x28, 8), (0x20, 0)], &[(0x29, 9), (0x21, 1)], &[(0x2A, 10), (0x22, 2)]])
        };
        for k in kinds {
            if let Some(t) = self.pick(k) {
                self.queue.add(vec![code, t]);
            }
        }
    }

    fn battery(&mut self, p: &[u8]) {
        // 0 means that bud, or the case, isn't connected.
        let b = |i: usize| Battery::new(*p.get(i).filter(|l| **l > 0)?, *p.get(i + 1)? == 1);
        match p.get(1) {
            Some(0 | 8) => self.state.single = b(2),
            Some(1 | 9) => (self.state.left, self.state.right) = (b(2), b(4)),
            Some(2 | 10) => self.state.case = b(2),
            _ => {}
        }
    }

    fn read_noise(&mut self, p: &[u8]) {
        if p.len() < 6 || Some(p[1]) != self.noise_type() || (self.v1 && p.len() != 8) {
            return;
        }
        let mode = if self.v1 {
            if p[2] == 0 { Noise::Off } else if p[4] == 0 { Noise::Transparency } else { Noise::Anc }
        } else if p[3] == 0 {
            Noise::Off
        } else if p[1] == 0x22 || p[4] == 1 {
            Noise::Transparency
        } else {
            Noise::Anc
        };
        self.noise = p.to_vec();
        self.state.mode = Some(mode);
    }

    fn read_eq(&mut self, p: &[u8]) {
        if p.len() < 4 || Some(p[1]) != self.eq_type() {
            return;
        }
        let Some(gains) = p.get(4..4 + p[3] as usize) else { return };
        // FF is how the bands are sent on the first version: what's playing is then Manual.
        let id = if p[2] == 0xFF { MANUAL } else { p[2] };
        // Six bands are Clear Bass and five frequencies in steps around 10; ten are around 6.
        let (hz, middle): (&[i32], i32) = match gains.len() {
            6 => (&[0, 400, 1000, 2500, 6300, 16000], 10),
            10 => (&[31, 63, 125, 250, 500, 1000, 2000, 4000, 8000, 16000], 6),
            _ => (&[], 0),
        };
        if middle > 0 && self.presets.contains(&MANUAL) && (id == MANUAL || self.state.custom.is_empty()) {
            let bands = hz.iter().zip(gains).map(|(h, g)| (*h, if id == MANUAL { *g as i32 - middle } else { 0 })).collect();
            self.state.custom = vec![CustomEq { id: MANUAL, name: "Manual".into(), min: -middle, max: middle, bands }];
        }
        if !self.blocked {
            self.state.eq = Some(id);
        }
    }
}

impl Driver for Sony {
    fn state(&self) -> &State {
        &self.state
    }
    fn state_mut(&mut self) -> &mut State {
        &mut self.state
    }
    fn model(&self) -> Option<String> {
        self.state.product.as_ref().map(|p| if p.to_lowercase().starts_with("sony") { p.clone() } else { format!("Sony {p}") })
    }
    fn noise_modes(&self) -> Vec<Noise> {
        if self.noise.get(1) == Some(&0x22) { vec![Noise::Off, Noise::Transparency] } else { Noise::ALL.to_vec() }
    }
    fn presets(&self) -> Vec<(u8, String)> {
        self.presets.iter().filter_map(|id| Some((*id, preset_name(*id)?.into()))).collect()
    }

    fn opened(&mut self, io: &mut Io) {
        self.sequence = 0;
        self.buffer.clear();
        self.functions.clear();
        self.noise.clear();
        self.queue.clear();
        self.queue.add(vec![0, 0]);
        self.pump(io);
    }

    fn received(&mut self, bytes: &[u8], io: &mut Io) {
        for b in bytes {
            match b {
                0x3E => {
                    self.buffer.clear();
                    self.overflowed = false;
                }
                0x3C => {
                    if !self.overflowed {
                        self.read_frame(io); // a cut-off frame could still pass its 8-bit checksum
                    }
                    self.buffer.clear();
                }
                _ if self.buffer.len() < 2048 => self.buffer.push(*b),
                _ => self.overflowed = true,
            }
        }
        self.pump(io);
    }

    fn refresh(&mut self, io: &mut Io) {
        self.ask_batteries();
        self.pump(io);
    }

    fn change(&mut self, change: Change, io: &mut Io) {
        let eq = self.eq_type();
        match change {
            Change::Noise(mode, _) if self.noise.len() >= 6 && self.noise_modes().contains(&mode) => {
                let n = &mut self.noise;
                n[0] = 0x68;
                if !self.v1 {
                    n[2] = 1; // not in the middle of a slider drag
                    n[3] = (mode != Noise::Off) as u8;
                    if n[1] != 0x22 && mode != Noise::Off {
                        n[4] = (mode == Noise::Transparency) as u8;
                    }
                    // 3 and 5 reduce wind noise instead of cancelling; 2 is plain noise cancelling.
                    let has_value = n[1] == 0x16 || (n[1] == 0x17 && n.len() == 8);
                    if has_value && mode == Noise::Anc {
                        n[5] = 2;
                    }
                    let ambient = if n[1] == 0x22 { n.len() - 1 } else if has_value { 7 } else { 6 };
                    if mode == Noise::Transparency && n.get(ambient) == Some(&0) {
                        n[ambient] = 20;
                    }
                } else {
                    n[2] = if mode == Noise::Off { 0 } else { 0x11 };
                    n[4] = if mode != Noise::Anc { 0 } else if n[3] == 2 { 2 } else { 1 };
                    n[7] = if mode == Noise::Anc { 0 } else if n[7] == 0 { 20 } else { n[7] };
                }
                self.state.mode = Some(mode);
                self.queue.add(self.noise.clone());
            }
            Change::Eq(id) if self.state.eq.is_some() && eq.is_some() => {
                self.state.eq = Some(id);
                self.queue.add(vec![0x58, eq.unwrap(), id, 0]);
                self.queue.add(vec![0x56, eq.unwrap()]);
            }
            Change::CustomEq(gains) if eq.is_some() => {
                let Some(c) = self.state.custom.first_mut().filter(|c| c.bands.len() == gains.len()) else { return };
                for (b, g) in c.bands.iter_mut().zip(gains) {
                    b.1 = g.clamp(c.min, c.max);
                }
                let mut p = vec![0x58, eq.unwrap(), if self.v1 { 0xFF } else { MANUAL }, c.bands.len() as u8];
                p.extend(c.bands.iter().map(|b| (b.1 + c.max) as u8));
                if self.v1 {
                    // This version changes the bands of whichever preset is playing.
                    self.queue.add(vec![0x58, eq.unwrap(), MANUAL, 0]);
                }
                self.queue.add(p);
                self.state.eq = Some(MANUAL);
            }
            Change::Switch(s, on) if self.state.switches.contains_key(&s) => {
                self.state.switches.insert(s, on);
                self.queue.add(match (s, self.v1) {
                    (Switch::SmartVolume, _) => vec![0xF8, 0x0A, !on as u8],
                    (_, false) => vec![0xF8, 0x01, !on as u8],
                    (_, true) => vec![0xF8, 0x03, 0, on as u8],
                });
            }
            _ => {}
        }
        self.pump(io);
    }

    fn due(&self) -> Option<u64> {
        self.queue.deadline
    }
    fn tick(&mut self, io: &mut Io) {
        self.pump(io);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Answers like headphones would: acknowledges, then sends.
    fn talk(d: &mut Sony, io: &mut Io, p: &[u8]) {
        d.received(&frame(1, 1, &[]), io);
        d.received(&frame(0x0C, 0, p), io);
    }

    #[test]
    fn markers_inside_are_escaped() {
        let f = frame(0x0C, 0, &[0x3C, 0x3D, 0x3E]);
        assert_eq!(f[1..f.len() - 1].iter().filter(|b| matches!(b, 0x3C | 0x3E)).count(), 0);
    }

    #[test]
    fn second_version_connects_reads_and_changes() {
        let mut d = Sony::default();
        let mut io = Io::default();
        d.opened(&mut io);
        assert_eq!(io.out, vec![frame(0x0C, 0, &[0, 0])]);
        talk(&mut d, &mut io, &[1, 0, 0, 0, 0, 0, 0, 0]);
        talk(&mut d, &mut io, &[7, 0, 3, 0x20, 0, 0x6B, 0, 0x50, 0]);
        talk(&mut d, &mut io, &[0x23, 0, 70, 0]);
        talk(&mut d, &mut io, &[0x67, 0x17, 1, 1, 0, 2, 0, 0]);
        assert_eq!((d.state.single, d.state.mode), (Battery::new(70, false), Some(Noise::Anc)));
        d.queue.clear();
        io.out.clear();
        d.change(Change::Noise(Noise::Transparency, None), &mut io);
        assert_eq!(io.out, vec![frame(0x0C, 1, &[0x68, 0x17, 1, 1, 1, 2, 0, 20])]);
    }

    #[test]
    fn a_silent_command_doesnt_block_the_next() {
        let mut d = Sony::default();
        let mut io = Io::default();
        d.opened(&mut io);
        d.queue.add(vec![9]);
        io.now = 2000;
        io.out.clear();
        d.tick(&mut io);
        assert_eq!(io.out, vec![frame(0x0C, 0, &[9])]);
    }
}
