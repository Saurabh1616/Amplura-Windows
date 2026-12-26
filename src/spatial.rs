//! 3D sound for headphones: the stereo is spread over seven speakers around the listener, as a 7.1
//! system has them, and each is heard from its direction. The bass stays out of that, as a
//! subwoofer's would, so it keeps its weight. A room can add its echo.
//!
//! The Mac app uses Apple's HRTF. Windows has none that can be used by hand, so Natural is a
//! structural model of a head: the time and level differences between the ears, the shadow the head
//! casts (Brown and Duda, 1998) and the duller sound of what's behind you. Light only has the time and level.

use crate::dsp::{EqFilter, Frame, Kind};

const SPEAKERS: [f32; 7] = [-30.0, 30.0, 0.0, -90.0, 90.0, -150.0, 150.0];
/// Rows and columns: speakers heard at each ear.
const LINE: usize = 1024; // a power of two, longer than the way around a head and the late sides
const HEAD: f32 = 0.0875;
const SOUND: f32 = 343.0;

#[derive(Clone, Copy, Default)]
struct Biquad {
    c: [f32; 5],
    z: [f32; 2],
}

impl Biquad {
    fn new(c: [f64; 5]) -> Self {
        Self { c: c.map(|x| x as f32), z: [0.0; 2] }
    }
    fn low_pass(hz: f64, rate: f64) -> Self {
        let w = 2.0 * std::f64::consts::PI * hz / rate;
        let (alpha, c) = (w.sin() / (2.0 * 0.7071), w.cos());
        let a0 = 1.0 + alpha;
        Self::new([(1.0 - c) / 2.0 / a0, (1.0 - c) / a0, (1.0 - c) / 2.0 / a0, -2.0 * c / a0, (1.0 - alpha) / a0])
    }
    #[inline(always)]
    fn run(&mut self, x: f32) -> f32 {
        let y = self.c[0] * x + self.z[0];
        self.z[0] = self.c[1] * x - self.c[3] * y + self.z[1];
        self.z[1] = self.c[2] * x - self.c[4] * y;
        y
    }
    fn flush(&mut self) {
        self.z = self.z.map(small);
    }
}

fn small(v: f32) -> f32 {
    if !v.is_finite() || v.abs() < 1e-15 { 0.0 } else { v }
}

/// One speaker on its way to one ear.
#[derive(Clone, Copy, Default)]
struct Path {
    delay: usize,
    gain: f32,
    // The head's shadow: one pole, one zero.
    b0: f32,
    b1: f32,
    a1: f32,
    x1: f32,
    y1: f32,
}

/// Eight delay lines that feed each other: a room's echo.
struct Room {
    lines: [Vec<f32>; 8],
    at: [usize; 8],
    damp: [f32; 8],
    feedback: [f32; 8],
    dull: f32,
    level: f32,
}

impl Room {
    fn new(rate: f64, hall: bool) -> Self {
        let (scale, seconds, level) = if hall { (2.1, 1.6, 0.16) } else { (1.0, 0.45, 0.13) };
        let ms = [11.3, 13.7, 17.1, 19.9, 23.3, 27.7, 31.1, 36.7];
        let lengths = ms.map(|m: f64| (m * scale * rate / 1000.0) as usize);
        Self {
            lines: lengths.map(|n| vec![0.0; n]),
            at: [0; 8],
            damp: [0.0; 8],
            feedback: lengths.map(|n| 10f64.powf(-3.0 * n as f64 / (seconds * rate)) as f32),
            dull: 1.0 - (-2.0 * std::f32::consts::PI * if hall { 4200.0 } else { 5500.0 } / rate as f32).exp(),
            level,
        }
    }

    #[inline(always)]
    fn run(&mut self, x: Frame) -> Frame {
        let mut out = [0f32; 8];
        let mut sum = 0.0;
        for i in 0..8 {
            let v = self.lines[i][self.at[i]];
            self.damp[i] += (v - self.damp[i]) * self.dull;
            out[i] = self.damp[i] * self.feedback[i];
            sum += out[i];
        }
        sum *= 0.25; // a Householder matrix, which loses nothing
        for i in 0..8 {
            self.lines[i][self.at[i]] = small(x[i & 1] + out[i] - sum);
            self.at[i] += 1;
            if self.at[i] == self.lines[i].len() {
                self.at[i] = 0;
            }
        }
        [(out[0] + out[2] - out[4] + out[6]) * self.level, (out[1] + out[3] - out[5] + out[7]) * self.level]
    }
}

pub struct Spatializer {
    lines: Vec<[f32; 7]>,
    apart: Vec<f32>,
    write: usize,
    late: [usize; 4],
    side: f32,
    treble: f32,
    low: [Biquad; 2],
    back: [Biquad; 2],
    bright: [Biquad; 2],
    paths: [[Path; 2]; 7],
    room: Option<Room>,
    level: f32,
    speaker_gain: [f32; 7],
}

impl Spatializer {
    /// One number for a room (0 none, 1 room, 2 hall) and a mode (0 natural, 1 light); 0 is off.
    pub fn kind(room: usize, mode: usize) -> u8 {
        (1 + room.min(2) + 3 * mode.min(1)) as u8
    }

    pub fn new(rate: f64, kind: u8) -> Self {
        let (room, natural) = ((kind.max(1) - 1) % 3, (kind.max(1) - 1) / 3 == 0);
        let sr = rate as f32;
        let mut paths = [[Path::default(); 2]; 7];
        for (i, angle) in SPEAKERS.iter().enumerate() {
            for ear in 0..2 {
                // The angle between the speaker and the direction this ear points in.
                let ear_angle = if ear == 0 { -90.0 } else { 90.0 };
                let mut off = (angle - ear_angle as f32).abs();
                if off > 180.0 {
                    off = 360.0 - off;
                }
                let r = off.to_radians();
                let pi2 = std::f32::consts::FRAC_PI_2;
                // Woodworth: straight to the near ear, around the head to the far one.
                let way = if r < pi2 { -r.cos() } else { r - pi2 };
                let delay = ((HEAD / SOUND * (way + 1.0)) * sr).round() as usize;
                let mut p = Path { delay, gain: 1.0, b0: 1.0, ..Default::default() };
                if natural {
                    let alpha = 1.05 + 0.95 * (r * 180.0 / 150.0).cos();
                    let w = SOUND / HEAD; // the corner of the shadow
                    let k = 2.0 * sr;
                    // H(s) = (alpha s + 2w) / (s + 2w), through the bilinear transform
                    p.b0 = (alpha * k + 2.0 * w) / (k + 2.0 * w);
                    p.b1 = (2.0 * w - alpha * k) / (k + 2.0 * w);
                    p.a1 = (2.0 * w - k) / (k + 2.0 * w);
                } else {
                    p.gain = 0.78 + 0.22 * r.cos();
                }
                paths[i][ear] = p;
            }
        }
        let shelf = |hz, gain| Biquad::new(EqFilter::new(Kind::HighShelf, hz, gain, 0.7).coefficients(rate));
        let mut s = Self {
            lines: vec![[0.0; 7]; LINE],
            apart: vec![0.0; LINE],
            write: 0,
            // Late enough for the sides and back to be heard apart from the front, short of an echo.
            late: [0.005, 0.006, 0.010, 0.011].map(|t: f64| ((t * rate) as usize).min(LINE - 1)),
            side: 0.0,
            treble: 1.0 - (-2.0 * std::f32::consts::PI * 7000.0 / sr).exp(),
            low: [Biquad::low_pass(120.0, rate); 2],
            back: [shelf(3500.0, if natural { -5.0 } else { 0.0 }); 2],
            bright: [shelf(5000.0, if natural { 2.0 } else { 0.0 }); 2],
            paths,
            room: (room > 0).then(|| Room::new(rate, room == 2)),
            level: 1.0,
            speaker_gain: [1.0; 7],
        };
        s.level = s.measure();
        s
    }

    /// The gain to come out as loud as it went in, tried on noise that's partly the same on both sides, as music is.
    fn measure(&mut self) -> f32 {
        let mut seed = 0x2545_F491u32;
        let mut noise = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as f32 / u32::MAX as f32 - 0.5
        };
        let (mut before, mut after, mut pink) = (0.0, 0.0, [0f32; 3]);
        let mut buffer = [[0f32; 2]; 512];
        for round in 0..24 {
            for x in &mut buffer {
                for p in &mut pink {
                    *p += (noise() - *p) * 0.12;
                }
                *x = [pink[0] + 0.5 * pink[1], pink[0] + 0.5 * pink[2]];
            }
            let power = |b: &[Frame]| b.iter().map(|x| x[0] * x[0] + x[1] * x[1]).sum::<f32>();
            let was = power(&buffer);
            self.process(&mut buffer, 1.0, 1.0, 0x7F);
            if round >= 8 {
                before += was;
                after += power(&buffer);
            }
        }
        self.clear();
        (before / after.max(1e-9)).sqrt().clamp(0.2, 2.0)
    }

    /// Empties the echo and the delays.
    pub fn clear(&mut self) {
        self.lines.fill([0.0; 7]);
        self.apart.fill(0.0);
        self.side = 0.0;
        for b in self.low.iter_mut().chain(&mut self.back).chain(&mut self.bright) {
            b.z = [0.0; 2];
        }
        for p in self.paths.iter_mut().flatten() {
            p.x1 = 0.0;
            p.y1 = 0.0;
        }
        if let Some(r) = &mut self.room {
            r.lines.iter_mut().for_each(|l| l.fill(0.0));
            r.damp = [0.0; 8];
        }
    }

    /// Replaces the sound with the 3D version, `mix` of the way (0 leaves it as it was).
    pub fn process(&mut self, s: &mut [Frame], mix: f32, bass_gain: f32, speakers: u8) {
        const MASK: usize = LINE - 1;
        let fade = 1.0 - (-1.0f32 / 240.0).exp();
        let (dry, wet, low_gain) = (1.0 - mix, mix * self.level, mix * bass_gain);
        for x in s.iter_mut() {
            // One broken sample would stay in the echo for good.
            let i = x.map(|v| if v.abs() < 1000.0 { v } else { 0.0 });
            let bass = [self.low[0].run(i[0]), self.low[1].run(i[1])];
            let (l, r) = (i[0] - bass[0], i[1] - bass[1]);
            // A passive matrix, as surround decoders had: what the sides share goes to the middle too,
            // and what differs, without its treble, to the sides and a little later to the back.
            self.side += ((l - r) * 0.5 - self.side) * self.treble;
            let w = self.write;
            self.apart[w] = self.side;
            let late = |k: usize| self.apart[w.wrapping_sub(self.late[k]) & MASK];
            let back = [self.back[0].run(late(2)), self.back[1].run(late(3))];
            let mut feeds = [l * 0.7, r * 0.7, (l + r) * 0.25, late(0) * 0.5, -late(1) * 0.5, back[0] * 0.4, -back[1] * 0.4];
            for (k, f) in feeds.iter_mut().enumerate() {
                let on = if speakers & (1 << k) != 0 { 1.0 } else { 0.0 };
                self.speaker_gain[k] += (on - self.speaker_gain[k]) * fade;
                *f *= self.speaker_gain[k];
            }
            self.lines[w] = feeds;
            let mut ears = [0f32; 2];
            for (k, pair) in self.paths.iter_mut().enumerate() {
                for (e, p) in pair.iter_mut().enumerate() {
                    let v = self.lines[w.wrapping_sub(p.delay) & MASK][k];
                    let y = p.b0 * v + p.b1 * p.x1 - p.a1 * p.y1;
                    p.x1 = v;
                    p.y1 = y;
                    ears[e] += y * p.gain;
                }
            }
            if let Some(room) = &mut self.room {
                let echo = room.run([feeds[0] + feeds[3] + feeds[5] + feeds[2], feeds[1] + feeds[4] + feeds[6] + feeds[2]]);
                ears[0] += echo[0];
                ears[1] += echo[1];
            }
            for e in 0..2 {
                x[e] = i[e] * dry + self.bright[e].run(ears[e]) * wet + bass[e] * low_gain;
            }
            self.write = (w + 1) & MASK;
        }
        self.side = small(self.side);
        for b in self.low.iter_mut().chain(&mut self.back).chain(&mut self.bright) {
            b.flush();
        }
        for p in self.paths.iter_mut().flatten() {
            p.y1 = small(p.y1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_is_about_as_loud_as_before() {
        for kind in 1..=6 {
            let mut s = Spatializer::new(48000.0, kind);
            assert!(s.level > 0.25 && s.level < 1.9, "kind {kind}: {}", s.level);
            let mut x: Vec<Frame> = (0..48000).map(|i| [0.3 * (i as f32 * 0.13).sin(), 0.3 * (i as f32 * 0.11).sin()]).collect();
            s.process(&mut x, 1.0, 1.0, 0x7F);
            assert!(x.iter().all(|f| f[0].abs() < 1.5 && f[1].abs() < 1.5));
        }
    }

    #[test]
    fn a_sound_on_the_left_reaches_the_left_ear_first_and_louder() {
        for kind in [1, 4] {
            let mut s = Spatializer::new(48000.0, kind);
            let mut x = vec![[0f32; 2]; 4000];
            for (i, f) in x.iter_mut().enumerate().take(100) {
                f[0] = (i as f32 * 0.4).sin();
            }
            s.process(&mut x, 1.0, 1.0, 0b0000001);
            let first = |e: usize| x.iter().position(|f| f[e].abs() > 0.02).unwrap();
            let power = |e: usize| x[..300].iter().map(|f| f[e] * f[e]).sum::<f32>();
            assert!(first(0) < first(1) && power(0) > 1.2 * power(1), "kind {kind}");
        }
    }

    #[test]
    fn the_echo_ends() {
        let mut s = Spatializer::new(48000.0, 3);
        let mut x = vec![[0f32; 2]; 48000 * 4];
        x[0] = [1.0, 1.0];
        s.process(&mut x, 1.0, 1.0, 0x7F);
        assert!(x[48000 * 3..].iter().all(|f| f[0].abs() < 1e-4));
    }
}
