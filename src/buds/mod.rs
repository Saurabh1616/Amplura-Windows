//! Talking to earbuds. A driver speaks one brand's protocol: it gets the bytes the buds send, keeps
//! `State` up to date and queues bytes to send. It never touches Bluetooth or a clock, so all of it
//! runs in tests. Ported from the Mac app's BudsDriver.swift and Brands/.

pub mod basic;
pub mod catalog;
pub mod nothing;
pub mod oppo;
pub mod samsung;
pub mod sony;

use std::collections::{BTreeMap, VecDeque};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Battery {
    pub level: u8,
    pub charging: bool,
}
impl Battery {
    /// None for anything that isn't a percentage, which is how most buds say "not here".
    pub fn new(level: u8, charging: bool) -> Option<Self> {
        (level <= 100).then_some(Self { level, charging })
    }
    /// A level and charging flag in one byte.
    pub fn flagged(b: u8) -> Option<Self> {
        Self::new(b & 0x7F, b & 0x80 != 0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Noise {
    Off,
    Transparency,
    Anc,
}
impl Noise {
    pub const ALL: [Noise; 3] = [Noise::Off, Noise::Transparency, Noise::Anc];
    pub fn title(self) -> &'static str {
        ["Off", "Transparency", "ANC"][self as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Smart,
    Max,
    Moderate,
    Mild,
    Adaptive,
}
impl Level {
    pub const ALL: [Level; 5] = [Level::Smart, Level::Max, Level::Moderate, Level::Mild, Level::Adaptive];
    pub fn title(self) -> &'static str {
        ["Smart", "Max", "Moderate", "Mild", "Adaptive"][self as usize]
    }
}

/// On/off settings, numbered as the Oppo protocol does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Switch {
    LowLatency = 0x06,
    SpatialAudio = 0x1B,
    BassBoost = 0x1D,
    WearDetection = 0x04,
    SmartVolume = 0x1C,
    ClearVoices = 0x09,
    GoldenSound = 0x0B,
    DualConnection = 0x11,
}
impl Switch {
    pub const ALL: [Switch; 8] = [
        Switch::LowLatency, Switch::SpatialAudio, Switch::BassBoost, Switch::WearDetection, Switch::SmartVolume, Switch::ClearVoices,
        Switch::GoldenSound, Switch::DualConnection,
    ];
    pub fn text(self) -> (&'static str, &'static str) {
        match self {
            Switch::LowLatency => ("Low latency", "For games and video"),
            Switch::SpatialAudio => ("3D audio", "Sound all around you"),
            Switch::BassBoost => ("Bass boost", "Deeper bass"),
            Switch::WearDetection => ("Auto play and pause", "When you take one out"),
            Switch::SmartVolume => ("Smart volume", "Follows the noise around you"),
            Switch::ClearVoices => ("Clear voices", "In calls and videos"),
            Switch::GoldenSound => ("Golden Sound", "Tuned to your hearing"),
            Switch::DualConnection => ("Dual connection", "Two devices at once"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Side {
    Left = 1,
    Right = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wear {
    InCase,
    OutOfEar,
    InEar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    Good,
    Average,
    Poor,
    NotMeasured,
}

/// Bands of a frequency and a gain in dB.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomEq {
    pub id: u8,
    pub name: String,
    pub min: i32,
    pub max: i32,
    pub bands: Vec<(i32, i32)>,
}

/// Everything a pair has told its driver. None or empty means the pair doesn't have it or hasn't said
/// yet, and its control is left out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub product: Option<String>,
    pub firmware: Option<String>,
    pub left: Option<Battery>,
    pub right: Option<Battery>,
    pub single: Option<Battery>,
    pub case: Option<Battery>,
    pub wear: BTreeMap<Side, Wear>,
    pub mode: Option<Noise>,
    pub level: Option<Level>,
    pub switches: BTreeMap<Switch, bool>,
    /// How loud the buds' own sounds are, 1 to 10.
    pub prompt: Option<u8>,
    pub bass: Option<i32>,
    pub eq: Option<u8>,
    pub custom: Vec<CustomEq>,
    /// By side and gesture (1 single, 2 double, 3 triple tap, 4 hold): the brand's code for what it does.
    pub gestures: BTreeMap<(Side, u8), u8>,
    /// The names of the other devices they're connected to.
    pub hosts: Vec<String>,
    pub finding: bool,
    pub fitting: bool,
    pub fit: BTreeMap<Side, Fit>,
    /// Something to tell, such as why a fit check didn't work.
    pub message: Option<String>,
}

impl State {
    /// The level that matters: the lowest of what's in use. A bud in the case isn't.
    pub fn lowest(&self) -> Option<u8> {
        let cased = |s| self.wear.get(&s) == Some(&Wear::InCase);
        let one = cased(Side::Left) != cased(Side::Right);
        [
            self.left.filter(|_| !(one && cased(Side::Left))),
            self.right.filter(|_| !(one && cased(Side::Right))),
            self.single,
        ]
        .into_iter()
        .flatten()
        .map(|b| b.level)
        .min()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Noise(Noise, Option<Level>),
    Switch(Switch, bool),
    Prompt(u8),
    Bass(i32),
    Eq(u8),
    CustomEq(Vec<i32>),
    Gestures(Vec<(Side, u8, u8)>),
    Find(bool),
    Fit(bool),
}

/// The driver's side of the link: what to send, and the time in milliseconds.
#[derive(Default)]
pub struct Io {
    pub now: u64,
    pub out: Vec<Vec<u8>>,
    /// Something was sent that the buds always answer: if they stay silent the link is lost.
    pub expects: bool,
}

pub trait Driver {
    fn state(&self) -> &State;
    fn state_mut(&mut self) -> &mut State;
    fn model(&self) -> Option<String> {
        None
    }
    fn noise_modes(&self) -> Vec<Noise> {
        vec![]
    }
    fn levels(&self) -> Vec<Level> {
        vec![]
    }
    fn presets(&self) -> Vec<(u8, String)> {
        vec![]
    }
    fn bass_range(&self) -> (i32, i32) {
        (-5, 5)
    }
    fn can_find(&self) -> bool {
        false
    }
    fn can_fit(&self) -> bool {
        false
    }
    /// The code and name of what a gesture can do; the first one is "None".
    fn actions(&self, _gesture: u8) -> Vec<(u8, &'static str)> {
        vec![]
    }
    fn opened(&mut self, io: &mut Io);
    fn received(&mut self, bytes: &[u8], io: &mut Io);
    /// Reads what can change without the buds saying so.
    fn refresh(&mut self, io: &mut Io);
    fn change(&mut self, change: Change, io: &mut Io);
    /// When `tick` wants to be called next.
    fn due(&self) -> Option<u64>;
    fn tick(&mut self, io: &mut Io);
}

/// The brands with a driver, and how to reach them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Brand {
    Oppo,
    Samsung,
    Sony,
    Nothing,
    Basic,
}

pub struct Route {
    pub services: &'static [&'static str],
    /// Tried when none of the services is there.
    pub channels: &'static [u8],
}

const SERIAL: &str = "00001101-0000-1000-8000-00805f9b34fb";

impl Brand {
    pub fn by_name(name: &str) -> Option<Brand> {
        let n = name.to_lowercase();
        let has = |l: &[&str]| l.iter().any(|x| n.contains(x));
        if has(&["oneplus", "oppo", "enco", "realme", "dizo"]) {
            Some(Brand::Oppo)
        } else if has(&["galaxy buds", "galaxy able"]) {
            Some(Brand::Samsung)
        } else if ["wf-", "wh-", "wi-", "linkbuds", "ult wear"].iter().any(|x| n.starts_with(x)) {
            // Only at the start: "LE_WH-..." is the Bluetooth LE side, which takes no commands.
            Some(Brand::Sony)
        } else if has(&["nothing ear", "nothing headphone", "cmf "]) || ["ear (1)", "ear (2)", "ear (stick)", "ear (a)", "ear (open)"].contains(&n.as_str()) {
            Some(Brand::Nothing)
        } else {
            None
        }
    }

    pub fn route(self, name: &str) -> Route {
        match self {
            Brand::Oppo if name.to_lowercase().contains("realme") || name.to_lowercase().contains("dizo") => Route {
                services: &["0000079a-d102-11e1-9b23-00025b00a5a5", "00001107-d102-11e1-9b23-00025b00a5a5", SERIAL],
                channels: &[15, 12, 13],
            },
            Brand::Oppo => Route {
                services: &["0000079a-d102-11e1-9b23-00025b00a5a5", "00001107-d102-11e1-9b23-00025b00a5a5"],
                channels: &[15, 12, 13],
            },
            // Only the 2019 Buds use the second one, and it isn't theirs alone.
            Brand::Samsung if samsung::Model::named(name) == Some(samsung::Model::Buds) => {
                Route { services: &["00001102-0000-1000-8000-00805f9b34fb"], channels: &[] }
            }
            Brand::Samsung => Route { services: &["2e73a4ad-332d-41fc-90e2-16bef06523f2", SERIAL], channels: &[] },
            Brand::Sony => Route { services: &["956c7b26-d49a-4ba8-b03f-b17d393cb6e2", "96cc203e-5068-46ad-b32d-e316f5e069ba"], channels: &[] },
            Brand::Nothing => Route { services: &["aeac4a03-dff5-498f-843a-34487cf133eb"], channels: &[15, 16, 28] },
            // Google Fast Pair's message stream; the app only listens.
            Brand::Basic => Route { services: &["df21fe2c-2515-4fdb-8886-f12c4d67927c"], channels: &[] },
        }
    }

    pub fn driver(self, name: &str) -> Box<dyn Driver> {
        match self {
            Brand::Oppo => Box::new(oppo::Oppo::new(name)),
            Brand::Samsung => Box::new(samsung::Samsung::new(name)),
            Brand::Sony => Box::new(sony::Sony::default()),
            Brand::Nothing => Box::new(nothing::Nothing::new(name)),
            Brand::Basic => Box::new(basic::Basic::default()),
        }
    }
}

/// Sends one request at a time: the next goes out when the answer arrives or after a while, so a
/// command the buds ignore doesn't block the rest.
pub struct Queue<T> {
    pub current: Option<T>,
    waiting: VecDeque<T>,
    pub deadline: Option<u64>,
}
impl<T> Default for Queue<T> {
    fn default() -> Self {
        Self { current: None, waiting: VecDeque::new(), deadline: None }
    }
}
impl<T: Clone> Queue<T> {
    pub fn add(&mut self, t: T) {
        self.waiting.push_back(t);
    }
    pub fn answered(&mut self) {
        self.current = None;
        self.deadline = None;
    }
    pub fn clear(&mut self) {
        self.waiting.clear();
        self.answered();
    }
    /// The next request, if it's its turn.
    pub fn next(&mut self, now: u64) -> Option<T> {
        if self.deadline.is_some_and(|d| d <= now) {
            self.answered();
        }
        if self.current.is_some() {
            return None;
        }
        self.current = self.waiting.pop_front();
        self.deadline = self.current.is_some().then_some(now + 1500);
        self.current.clone()
    }
}

/// CRC-16 with polynomial 1021, starting from 0 (XMODEM).
pub fn crc_xmodem(b: &[u8]) -> u16 {
    b.iter().fold(0, |crc, x| (0..8).fold(crc ^ (*x as u16) << 8, |v: u16, _| if v & 0x8000 != 0 { v << 1 ^ 0x1021 } else { v << 1 }))
}
/// CRC-16 as Modbus uses it: reversed, starting from FFFF.
pub fn crc_modbus(b: &[u8]) -> u16 {
    b.iter().fold(0xFFFF, |crc, x| (0..8).fold(crc ^ *x as u16, |v: u16, _| if v & 1 != 0 { v >> 1 ^ 0xA001 } else { v >> 1 }))
}

pub fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).trim_matches(|c: char| c.is_whitespace() || c.is_control()).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksums() {
        assert_eq!(crc_xmodem(b"123456789"), 0x31C3);
        assert_eq!(crc_modbus(b"123456789"), 0x4B37);
    }

    #[test]
    fn brands_by_name() {
        assert_eq!(Brand::by_name("OnePlus Buds 4"), Some(Brand::Oppo));
        assert_eq!(Brand::by_name("Galaxy Buds2 Pro (A1B2)"), Some(Brand::Samsung));
        assert_eq!(Brand::by_name("LE_WH-1000XM4"), None);
        assert_eq!(Brand::by_name("WH-1000XM4"), Some(Brand::Sony));
        assert_eq!(Brand::by_name("Pixel Buds Pro"), None);
    }

    #[test]
    fn a_bud_in_the_case_doesnt_count() {
        let mut s = State { left: Battery::new(5, true), right: Battery::new(80, false), ..Default::default() };
        assert_eq!(s.lowest(), Some(5));
        s.wear = [(Side::Left, Wear::InCase), (Side::Right, Wear::InEar)].into();
        assert_eq!(s.lowest(), Some(80));
    }

    /// Whatever arrives, no driver may panic, and none may send something for ever.
    #[test]
    fn garbage_breaks_nothing() {
        let mut seed = 7u32;
        let mut random = move || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 16) as u8
        };
        for brand in [Brand::Oppo, Brand::Samsung, Brand::Sony, Brand::Nothing, Brand::Basic] {
            for name in ["OnePlus Buds 4", "Galaxy Buds", "Galaxy Buds3 Pro", "Nothing Ear (2)"] {
                let mut d = brand.driver(name);
                let mut io = Io::default();
                d.opened(&mut io);
                let starts = [0xAAu8, 0xFD, 0xFE, 0x3E, 0x55, 0x03];
                for round in 0..3000 {
                    let mut b: Vec<u8> = (0..random() % 40).map(|_| random()).collect();
                    if !b.is_empty() && round % 2 == 0 {
                        b[0] = starts[round % starts.len()];
                    }
                    io.now += 50;
                    io.out.clear();
                    d.received(&b, &mut io);
                    d.tick(&mut io);
                    assert!(io.out.len() < 200);
                    d.presets();
                    d.levels();
                }
            }
        }
    }
}
