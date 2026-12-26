//! The sound processing, ported from the Mac app's MixDSP.swift. Nothing in `process`, `push` or
//! `mix` allocates or takes a lock.

use crate::spatial::Spatializer;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

pub type Frame = [f32; 2];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "PK")]
    Peak,
    #[serde(rename = "LSC")]
    LowShelf,
    #[serde(rename = "HSC")]
    HighShelf,
}

/// One band of an equalizer.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct EqFilter {
    pub kind: Kind,
    pub hz: f64,
    /// dB
    pub gain: f64,
    pub q: f64,
}

const FLAT: [f64; 5] = [1.0, 0.0, 0.0, 0.0, 0.0];

impl EqFilter {
    pub fn new(kind: Kind, hz: f64, gain: f64, q: f64) -> Self {
        Self { kind, hz, gain, q }
    }

    /// b0 b1 b2 a1 a2, after Robert Bristow-Johnson's cookbook.
    pub fn coefficients(&self, rate: f64) -> [f64; 5] {
        // Above what the output can play there's nothing to shape.
        if !(self.gain.abs() > 0.01 && self.hz > 0.0 && self.hz < rate * 0.49) {
            return FLAT;
        }
        let a = 10f64.powf(self.gain / 40.0);
        let w = 2.0 * std::f64::consts::PI * self.hz / rate;
        let (c, alpha) = (w.cos(), w.sin() / (2.0 * self.q.max(0.05)));
        let s = 2.0 * a.sqrt() * alpha;
        let (b, d) = match self.kind {
            Kind::Peak => ([1.0 + alpha * a, -2.0 * c, 1.0 - alpha * a], [1.0 + alpha / a, -2.0 * c, 1.0 - alpha / a]),
            Kind::LowShelf => (
                [a * ((a + 1.0) - (a - 1.0) * c + s), 2.0 * a * ((a - 1.0) - (a + 1.0) * c), a * ((a + 1.0) - (a - 1.0) * c - s)],
                [(a + 1.0) + (a - 1.0) * c + s, -2.0 * ((a - 1.0) + (a + 1.0) * c), (a + 1.0) + (a - 1.0) * c - s],
            ),
            Kind::HighShelf => (
                [a * ((a + 1.0) + (a - 1.0) * c + s), -2.0 * a * ((a - 1.0) + (a + 1.0) * c), a * ((a + 1.0) + (a - 1.0) * c - s)],
                [(a + 1.0) - (a - 1.0) * c + s, 2.0 * ((a - 1.0) - (a + 1.0) * c), (a + 1.0) - (a - 1.0) * c - s],
            ),
        };
        [b[0] / d[0], b[1] / d[0], b[2] / d[0], d[1] / d[0], d[2] / d[0]]
    }
}

/// What happens to one source's sound, worked out beforehand.
#[derive(Clone, Debug, PartialEq)]
pub struct ChainValues {
    /// Volume, overdrive and boost in one number; 0 is muted.
    pub gain: f32,
    /// Turned up past what it was: peaks are then kept under -1 dB rather than just under clipping.
    pub loud: bool,
    /// How much of each side goes to each side.
    pub ll: f32,
    pub rr: f32,
    pub lr: f32,
    pub rl: f32,
    /// Before the equalizers, to make room for what they turn up.
    pub preamp: f32,
    pub filters: Vec<EqFilter>,
    /// 0 leaves loud and quiet parts, 1 would make them all the same.
    pub even: f32,
    /// How much of each side's lower sounds the other ear gets too.
    pub cross: f32,
    /// The volume takes its time, as when a timed mute ends.
    pub slow: bool,
    /// 0 is off, otherwise `Spatializer::kind`.
    pub spatial: u8,
    pub spatial_amount: f32,
    pub spatial_bass: f32,
    /// One bit for each of the seven speakers that plays.
    pub spatial_speakers: u8,
}

impl Default for ChainValues {
    fn default() -> Self {
        Self {
            gain: 1.0, loud: false, ll: 1.0, rr: 1.0, lr: 0.0, rl: 0.0, preamp: 1.0, filters: vec![], even: 0.0, cross: 0.0, slow: false,
            spatial: 0, spatial_amount: 1.0, spatial_bass: 1.0, spatial_speakers: 0x7F,
        }
    }
}

/// Numbers this small are slow to compute with and can't be heard; broken ones would stay forever.
#[inline(always)]
fn flush(v: f32) -> f32 {
    if !v.is_finite() || v.abs() < 1e-15 { 0.0 } else { v }
}
#[inline(always)]
fn flush64(v: f64) -> f64 {
    if !v.is_finite() || v.abs() < 1e-20 { 0.0 } else { v }
}

const LOOKAHEAD: usize = 256;

/// Looks ahead, so the level is already down when a peak arrives. Both sides go down together.
pub struct Limiter {
    ring: [Frame; LOOKAHEAD],
    gain: f32,
    hold: f32,
    count: usize,
    write: usize,
    ahead: usize,
    attack: f32,
    release: f32,
}

impl Limiter {
    pub fn new(rate: f64) -> Self {
        let ahead = ((0.0015 * rate) as usize).clamp(1, LOOKAHEAD - 1);
        Self {
            ring: [[0.0; 2]; LOOKAHEAD], gain: 1.0, hold: 0.0, count: 0, write: 0, ahead,
            // The attack has to be done within the look-ahead, or the start of a peak gets through.
            attack: 1.0 - (-8.0 / ahead as f32).exp(),
            release: 1.0 - (-1.0 / (0.2 * rate as f32)).exp(),
        }
    }

    #[inline(always)]
    pub fn run(&mut self, x: Frame, ceiling: f32) -> Frame {
        const MASK: usize = LOOKAHEAD - 1;
        let w = self.write;
        let p = x[0].abs().max(x[1].abs());
        if p >= self.hold {
            self.hold = p;
            self.count = self.ahead;
        } else if self.count > 0 {
            self.count -= 1;
        } else {
            // The hold is over: go down to the loudest sample still on its way out, not this one.
            let mut m = p;
            for j in 1..self.ahead {
                let f = self.ring[w.wrapping_sub(j) & MASK];
                m = m.max(f[0].abs()).max(f[1].abs());
            }
            self.hold = m;
            self.count = self.ahead;
        }
        let wanted = if self.hold > ceiling { ceiling / self.hold } else { 1.0 };
        self.gain += (wanted - self.gain) * if wanted < self.gain { self.attack } else { self.release };
        self.ring[w] = x;
        let out = self.ring[w.wrapping_sub(self.ahead) & MASK];
        self.write = (w + 1) & MASK;
        [clip(out[0] * self.gain), clip(out[1] * self.gain)]
    }
}

/// Last resort, for the few samples the limiter doesn't catch in time.
#[inline(always)]
fn clip(x: f32) -> f32 {
    if x.is_finite() { x.clamp(-1.0, 1.0) } else { 0.0 }
}

pub const MAX_FILTERS: usize = 26; // the equalizer's 10, a headphone profile's 14 and full sound's 2
const STEP: usize = 32; // the equalizers' values move once every so many frames
const THRESHOLD: f32 = 0.89; // about -1 dBFS
const PATH: usize = 128; // a power of two, at least as long as the way around a head
const SPATIAL_FADE: f32 = 0.05;

/// Volume, balance and equalizers for one source, then a limiter. New values glide in, so nothing clicks.
pub struct Chain {
    rate: f64,
    values: ChainValues,
    spatial: Option<Box<Spatializer>>,
    spatial_kind: u8,
    spatial_mix: f32,
    /// A change that waits for the 3D sound to fade out.
    waiting: Option<ChainValues>,
    now: [f32; 4], // ll rr lr rl, gain included
    target: [f32; 4],
    filters: [[f64; 5]; MAX_FILTERS],
    goal: [[f64; 5]; MAX_FILTERS],
    memory: [[[f64; 2]; 2]; MAX_FILTERS],
    active: usize,
    settling: i32,
    bass: Frame,
    power: f32,
    lift: f32,
    around: [Frame; PATH],
    low: Frame,
    crossing: f32,
    step: usize,
    limiter: Limiter,
    /// The loudest sample since the meter last looked.
    pub peak: f32,
}

impl Chain {
    pub fn new(rate: f64, values: ChainValues, fade_in: bool) -> Self {
        let mut c = Self {
            rate, values: ChainValues::default(), spatial: None, spatial_kind: 0, spatial_mix: 0.0, waiting: None, now: [0.0; 4], target: [0.0; 4],
            filters: [FLAT; MAX_FILTERS], goal: [FLAT; MAX_FILTERS], memory: [[[0.0; 2]; 2]; MAX_FILTERS], active: 0, settling: 0,
            bass: [0.0; 2], power: 0.0, lift: 0.0, around: [[0.0; 2]; PATH], low: [0.0; 2], crossing: 0.0, step: 0,
            limiter: Limiter::new(rate), peak: 0.0,
        };
        c.set(values);
        if fade_in {
            c.now = [1.0, 1.0, 0.0, 0.0]; // from how it sounded a moment ago, which was untouched
        } else {
            c.now = c.target;
            c.filters = c.goal;
        }
        c
    }

    /// New values. Call it from the thread that calls `process`, between two rounds.
    pub fn set(&mut self, new: ChainValues) {
        // A 3D sound that can be heard fades out before it changes; stopping at once clicks.
        if self.spatial_kind != 0 && new.spatial != self.spatial_kind && self.spatial_mix > 0.0 {
            self.waiting = Some(new);
            return;
        }
        self.waiting = None;
        self.apply(new);
    }

    fn apply(&mut self, new: ChainValues) {
        if new.filters != self.values.filters {
            let used = new.filters.len().min(MAX_FILTERS);
            for i in 0..MAX_FILTERS {
                self.goal[i] = if i < used { new.filters[i].coefficients(self.rate) } else { FLAT };
            }
            self.active = self.active.max(used);
            self.settling = (0.15 * self.rate) as i32;
        }
        if new.spatial != self.spatial_kind {
            self.spatial = (new.spatial != 0).then(|| Box::new(Spatializer::new(self.rate, new.spatial)));
            self.spatial_kind = new.spatial;
            self.spatial_mix = 0.0;
        }
        let g = new.gain * new.preamp;
        self.target = [g * new.ll, g * new.rr, g * new.lr, g * new.rl];
        self.values = new;
    }

    pub fn process(&mut self, s: &mut [Frame]) {
        let wanted = if self.waiting.is_some() { 0.0 } else { self.values.spatial_amount };
        if let Some(sp) = &mut self.spatial {
            if self.spatial_mix > 0.0 || wanted > 0.0 {
                let step = s.len() as f32 / (SPATIAL_FADE * self.rate as f32);
                self.spatial_mix =
                    if self.spatial_mix < wanted { wanted.min(self.spatial_mix + step) } else { wanted.max(self.spatial_mix - step) };
                sp.process(s, self.spatial_mix, self.values.spatial_bass, self.values.spatial_speakers);
                if self.spatial_mix == 0.0 {
                    sp.clear(); // or it would start with an old echo when it comes back
                }
            }
        }
        if self.spatial_mix == 0.0 {
            if let Some(next) = self.waiting.take() {
                self.apply(next);
            }
        }
        for part in s.chunks_mut(STEP) {
            if self.values.even > 0.0 || self.lift != 0.0 {
                self.even_out(part);
            }
            if self.active > 0 {
                self.equalize(part);
            }
            if self.values.cross > 0.0 || self.crossing != 0.0 {
                self.crossfeed(part);
            }
        }
        self.finish(s);
    }

    /// Slowly turns quiet parts up and quickly turns loud ones down, towards the level music and
    /// speech usually have. Silence isn't turned up: the gain stays where it was.
    fn even_out(&mut self, s: &mut [Frame]) {
        let (sr, n) = (self.rate as f32, s.len() as f32);
        let time = n / sr;
        let k = 1.0 - (-2.0 * std::f32::consts::PI * 150.0 / sr).exp();
        let (mut b, mut sum) = (self.bass, 0.0);
        for x in s.iter() {
            for c in 0..2 {
                b[c] += (x[c] - b[c]) * k;
                let y = x[c] - b[c];
                sum += y * y;
            }
        }
        self.bass = b.map(flush);
        self.power += (sum / (2.0 * n) - self.power) * (1.0 - (-time / 0.05).exp());
        if !(self.power > 1e-12) {
            self.power = 0.0;
        }
        let before = self.lift;
        if self.values.even == 0.0 {
            self.lift -= self.lift * (1.0 - (-time / 0.1).exp());
            if self.lift.abs() < 0.01 {
                self.lift = 0.0;
            }
        } else if self.power > 1e-5 {
            let wanted = ((-18.0 - 10.0 * self.power.log10()) * self.values.even).clamp(-20.0, 12.0);
            self.lift += (wanted - self.lift) * (1.0 - (-time / if wanted < self.lift { 0.12 } else { 2.0 }).exp());
        }
        let mut gain = 10f32.powf(before / 20.0);
        let change = (10f32.powf(self.lift / 20.0) - gain) / n;
        for x in s {
            gain += change;
            x[0] *= gain;
            x[1] *= gain;
        }
    }

    /// With speakers each ear hears both, the far one a little later and without its treble. Both parts
    /// come late, so what the sides share cancels out and stays as it is.
    fn crossfeed(&mut self, s: &mut [Frame]) {
        let sr = self.rate as f32;
        let k = 1.0 - (-2.0 * std::f32::consts::PI * 700.0 / sr).exp();
        let late = ((0.0003 * sr) as usize).min(PATH - 1);
        let mut target = self.crossing + (self.values.cross - self.crossing) * (1.0 - (-(s.len() as f32) / (0.03 * sr)).exp());
        if (target - self.values.cross).abs() < 1e-4 {
            target = self.values.cross;
        }
        let change = (target - self.crossing) / s.len() as f32;
        let mut amount = self.crossing;
        for x in s {
            amount += change;
            for c in 0..2 {
                self.low[c] += (x[c] - self.low[c]) * k;
            }
            self.around[self.step] = self.low;
            let far = self.around[self.step.wrapping_sub(late) & (PATH - 1)];
            x[0] += (far[1] - far[0]) * amount;
            x[1] += (far[0] - far[1]) * amount;
            self.step = (self.step + 1) & (PATH - 1);
        }
        self.low = self.low.map(flush);
        self.crossing = target;
        if target == 0.0 {
            self.around = [[0.0; 2]; PATH];
            self.low = [0.0; 2];
        }
    }

    fn equalize(&mut self, s: &mut [Frame]) {
        if self.settling > 0 {
            let k = 1.0 - (-(s.len() as f64) / (0.012 * self.rate)).exp();
            for f in 0..self.active {
                for i in 0..5 {
                    self.filters[f][i] += (self.goal[f][i] - self.filters[f][i]) * k;
                }
            }
            self.settling -= s.len() as i32;
            if self.settling <= 0 {
                self.filters[..self.active].copy_from_slice(&self.goal[..self.active]);
                while self.active > 0 && self.filters[self.active - 1] == FLAT {
                    self.active -= 1;
                    self.memory[self.active] = [[0.0; 2]; 2];
                }
            }
        }
        for f in 0..self.active {
            let [b0, b1, b2, a1, a2] = self.filters[f];
            let [mut z1, mut z2] = self.memory[f];
            for x in s.iter_mut() {
                for c in 0..2 {
                    let i = x[c] as f64;
                    let y = b0 * i + z1[c];
                    z1[c] = b1 * i - a1 * y + z2[c];
                    z2[c] = b2 * i - a2 * y;
                    x[c] = y as f32;
                }
            }
            self.memory[f] = [z1.map(flush64), z2.map(flush64)];
        }
    }

    fn finish(&mut self, s: &mut [Frame]) {
        let k = 1.0 - (-1.0 / (if self.values.slow { 0.6 } else { 0.014 } * self.rate as f32)).exp();
        let ceiling = if self.values.loud { THRESHOLD } else { 1.0 };
        let (mut m, t, mut top) = (self.now, self.target, self.peak);
        for x in s {
            for i in 0..4 {
                m[i] += (t[i] - m[i]) * k;
            }
            let y = [x[0] * m[0] + x[1] * m[3], x[1] * m[1] + x[0] * m[2]];
            top = top.max(y[0].abs()).max(y[1].abs());
            *x = self.limiter.run(y, ceiling);
        }
        self.now = m.map(flush);
        self.peak = if top.is_finite() { top.min(4.0) } else { 0.0 };
    }
}

// MARK: From one clock to another

/// Sound on its way from the one that makes it to everyone who plays it, without locks.
pub struct Ring {
    data: Box<[AtomicU32]>,
    mask: usize,
    written: AtomicUsize,
}

impl Ring {
    /// Room for 1.3 s at 48 kHz: the longest wait of an output group fits in half of it.
    pub fn new() -> Self {
        let frames = 1 << 16;
        Self { data: (0..2 * frames).map(|_| AtomicU32::new(0)).collect(), mask: frames - 1, written: AtomicUsize::new(0) }
    }

    fn capacity(&self) -> usize {
        self.mask + 1
    }

    pub fn written(&self) -> usize {
        self.written.load(Ordering::Acquire)
    }

    /// Only one thread may push.
    pub fn push(&self, s: &[Frame]) {
        let w = self.written.load(Ordering::Relaxed);
        for (i, x) in s.iter().enumerate() {
            let j = (w.wrapping_add(i) & self.mask) * 2;
            self.data[j].store(x[0].to_bits(), Ordering::Relaxed);
            self.data[j + 1].store(x[1].to_bits(), Ordering::Relaxed);
        }
        self.written.store(w.wrapping_add(s.len()), Ordering::Release);
    }

    #[inline(always)]
    fn at(&self, i: usize) -> Frame {
        let j = (i & self.mask) * 2;
        [f32::from_bits(self.data[j].load(Ordering::Relaxed)), f32::from_bits(self.data[j + 1].load(Ordering::Relaxed))]
    }
}

impl Default for Ring {
    fn default() -> Self {
        Self::new()
    }
}

const TAPS: usize = 32;
const PHASES: usize = 256;
const RESYNC: usize = 512;

/// Plays a ring on one output, keeping just enough queued that it doesn't run dry. The sound is
/// resampled and the speed follows the queue so closely that it can't be heard, but two clocks never
/// drift apart.
pub struct RingReader {
    ring: std::sync::Arc<Ring>,
    kernel: std::sync::Arc<[f32]>,
    read: usize,
    fraction: f64,
    base: usize,
    target: usize,
    primed: bool,
    level: f64,
    fade: usize,
    fade_length: usize,
    /// Frames since it last ran dry.
    quiet: usize,
}

impl RingReader {
    /// `queue` and `delay` are in frames.
    pub fn new(ring: std::sync::Arc<Ring>, queue: usize, delay: usize) -> Self {
        let target = (queue + delay + TAPS).min(ring.capacity() / 2);
        let read = ring.written();
        Self { ring, kernel: kernel(), read, fraction: 0.0, base: target, target, primed: false, level: 0.0, fade: 0, fade_length: 240, quiet: 0 }
    }

    /// There's something to play.
    pub fn ready(&self) -> bool {
        self.primed || self.ring.written().wrapping_sub(self.read) >= self.target
    }

    /// Adds to what's in `out`. Returns whether it played.
    pub fn mix(&mut self, out: &mut [Frame]) -> bool {
        let w = self.ring.written();
        let mut queued = w.wrapping_sub(self.read);
        if !self.primed {
            if queued < self.target {
                return false; // silence until enough is queued
            }
            self.start(w);
            queued = self.target;
        } else if queued > self.target + RESYNC.max(self.target / 2) {
            self.start(w); // fell behind: catch up
            queued = self.target;
        }
        let played = self.resample(out, queued);
        if played < out.len() {
            // Ran dry: keep a little more for a while.
            self.primed = false;
            self.read = self.ring.written();
            self.target = (self.target + 128).min(self.ring.capacity() / 2);
            self.quiet = 0;
        } else if self.target > self.base {
            self.quiet += out.len();
            if self.quiet > 48_000 * 300 {
                self.target = self.base.max(self.target - 128); // it drifts there by itself
                self.quiet = 48_000 * 270;
            }
        }
        true
    }

    fn start(&mut self, w: usize) {
        self.read = w.wrapping_sub(self.target);
        self.fraction = 0.0;
        self.level = self.target as f64;
        self.primed = true;
        self.fade = self.fade_length;
    }

    fn resample(&mut self, out: &mut [Frame], queued: usize) -> usize {
        self.level += (queued as f64 - self.level) * 0.02;
        let step = 1.0 + ((self.level - self.target as f64) * 2e-6).clamp(-0.002, 0.002);
        let mut left = queued;
        for (i, o) in out.iter_mut().enumerate() {
            if left <= TAPS {
                return i;
            }
            let mut g = 1.0;
            if self.fade > 0 {
                g = 1.0 - self.fade as f32 / self.fade_length as f32;
                self.fade -= 1;
            }
            let p = self.fraction * PHASES as f64;
            let phase = p as usize;
            let t = (p - phase as f64) as f32;
            let rows = &self.kernel[phase * TAPS..(phase + 2) * TAPS];
            let (a, b) = rows.split_at(TAPS);
            let mut sum = [0f32; 2];
            for j in 0..TAPS {
                let c = a[j] + (b[j] - a[j]) * t;
                let x = self.ring.at(self.read.wrapping_add(j));
                sum[0] += x[0] * c;
                sum[1] += x[1] * c;
            }
            o[0] += sum[0] * g;
            o[1] += sum[1] * g;
            self.fraction += step;
            let whole = self.fraction as usize;
            self.fraction -= whole as f64;
            self.read = self.read.wrapping_add(whole);
            left -= whole;
        }
        out.len()
    }
}

/// A windowed sinc at 256 places between two samples, with one more row to blend into.
fn kernel() -> std::sync::Arc<[f32]> {
    static K: std::sync::OnceLock<std::sync::Arc<[f32]>> = std::sync::OnceLock::new();
    K.get_or_init(|| {
        let bessel = |x: f64| {
            let (mut sum, mut term, mut n) = (1.0, 1.0, 1.0);
            while term > 1e-12 * sum {
                term *= (x / (2.0 * n)).powi(2);
                sum += term;
                n += 1.0;
            }
            sum
        };
        let (half, fc, beta) = (TAPS as f64 / 2.0, 0.94, 8.0);
        let norm = bessel(beta);
        let mut k = Vec::with_capacity((PHASES + 1) * TAPS);
        for p in 0..=PHASES {
            let row: Vec<f64> = (0..TAPS)
                .map(|j| {
                    let x = j as f64 - (half - 1.0) - p as f64 / PHASES as f64;
                    let u = x / half;
                    let window = if u.abs() >= 1.0 { 0.0 } else { bessel(beta * (1.0 - u * u).sqrt()) / norm };
                    let pi = std::f64::consts::PI;
                    window * if x.abs() < 1e-9 { fc } else { (pi * fc * x).sin() / (pi * x) }
                })
                .collect();
            let sum: f64 = row.iter().sum();
            k.extend(row.iter().map(|v| (v / sum) as f32));
        }
        k.into()
    })
    .clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn sine(hz: f64, amp: f32, n: usize) -> Vec<Frame> {
        (0..n).map(|i| [amp * (2.0 * std::f64::consts::PI * hz * i as f64 / 48000.0).sin() as f32; 2]).collect()
    }
    fn rms(s: &[Frame]) -> f32 {
        (s.iter().map(|x| x[0] * x[0]).sum::<f32>() / s.len() as f32).sqrt()
    }
    fn run(v: ChainValues, mut s: Vec<Frame>) -> Vec<Frame> {
        let mut c = Chain::new(48000.0, v, false);
        for part in s.chunks_mut(480) {
            c.process(part);
        }
        s
    }

    #[test]
    fn untouched_sound_stays_as_it_is() {
        let input = sine(1000.0, 0.5, 9600);
        let out = run(ChainValues::default(), input.clone());
        for i in 100..9500 {
            assert!((out[i][0] - input[i - 72][0]).abs() < 1e-6);
        }
    }

    #[test]
    fn boost_is_louder_and_never_clips() {
        let quiet = run(ChainValues { gain: 4.0, loud: true, ..Default::default() }, sine(440.0, 0.1, 48000));
        assert!((rms(&quiet[4800..]) / rms(&sine(440.0, 0.1, 48000)) - 4.0).abs() < 0.02);
        let loud = run(ChainValues { gain: 4.0, loud: true, ..Default::default() }, sine(440.0, 0.9, 48000));
        assert!(loud.iter().all(|x| x[0].abs() <= 0.9), "{}", loud.iter().fold(0f32, |m, x| m.max(x[0].abs())));
    }

    #[test]
    fn a_band_changes_its_own_frequency() {
        let v = ChainValues { filters: vec![EqFilter::new(Kind::Peak, 1000.0, 6.0, 1.41)], ..Default::default() };
        let at = |hz| 20.0 * (rms(&run(v.clone(), sine(hz, 0.1, 48000))[9600..]) / rms(&sine(hz, 0.1, 48000)[9600..])).log10();
        assert!((at(1000.0) - 6.0).abs() < 0.1);
        assert!(at(60.0).abs() < 0.1);
    }

    #[test]
    fn even_volume_brings_loud_and_quiet_together() {
        let v = ChainValues { even: 0.85, loud: true, ..Default::default() };
        let loud = rms(&run(v.clone(), sine(1000.0, 0.8, 480000))[432000..]);
        let quiet = rms(&run(v, sine(1000.0, 0.05, 480000))[432000..]);
        assert!(loud / quiet < 4.0, "{}", loud / quiet); // it came in 16 times as loud
    }

    #[test]
    fn crossfeed_leaves_the_middle_alone() {
        let input = sine(300.0, 0.5, 9600);
        let out = run(ChainValues { cross: 0.42, ..Default::default() }, input.clone());
        for i in 100..9500 {
            assert!((out[i][0] - input[i - 72][0]).abs() < 1e-5);
        }
    }

    #[test]
    fn broken_samples_dont_stay() {
        let mut c = Chain::new(48000.0, ChainValues { even: 0.5, cross: 0.3, spatial: 2, filters: vec![EqFilter::new(Kind::Peak, 100.0, 6.0, 1.0)], ..Default::default() }, false);
        let mut s = sine(440.0, 0.5, 480);
        s[10] = [f32::NAN, f32::INFINITY];
        c.process(&mut s);
        let mut last = vec![];
        for _ in 0..100 {
            last = sine(440.0, 0.5, 480);
            c.process(&mut last);
        }
        assert!(last.iter().all(|x| x[0].is_finite()) && rms(&last) > 0.05);
    }

    #[test]
    fn reader_follows_another_clock_without_gaps() {
        for drift in [0.9995, 1.0005] {
            let ring = Arc::new(Ring::new());
            let mut reader = RingReader::new(ring.clone(), 1440, 0);
            let (mut made, mut worst, mut due, mut last) = (0usize, 0f32, 0f64, None::<f32>);
            for round in 0..12000 {
                due += 480.0 * drift;
                let n = due as usize;
                due -= n as f64;
                let s: Vec<Frame> = (0..n).map(|i| [0.5 * ((made + i) as f64 * 0.05).sin() as f32; 2]).collect();
                made += n;
                ring.push(&s);
                let mut out = [[0f32; 2]; 480];
                reader.mix(&mut out);
                if round > 20 {
                    for x in out {
                        if let Some(l) = last {
                            worst = worst.max((x[0] - l).abs());
                        }
                        last = Some(x[0]);
                    }
                }
            }
            assert!(worst < 0.03, "a jump of {worst} at drift {drift}"); // the sine itself moves 0.025 a sample
        }
    }
}
