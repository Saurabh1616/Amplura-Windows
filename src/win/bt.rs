//! Bluetooth: which earbuds are paired and connected, the link to the pair in use, and connecting or
//! disconnecting it. The protocols themselves are in `amplura::buds`.

use super::audio::{take, Target};
use amplura::buds::{Battery, Brand, Change, Driver, Io, State};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::{mpsc, Arc};
use windows::core::*;
use windows::Win32::Devices::Bluetooth::*;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::Properties::*;
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::KernelStreaming::*;
use windows::Win32::Networking::WinSock::*;
use windows::Win32::System::Com::*;

pub const WM_BUDS: u32 = 0x8000 + 2;

#[derive(Clone, Debug, PartialEq)]
pub struct Pair {
    pub address: u64,
    pub name: String,
    pub connected: bool,
    /// Earbuds or headphones, rather than a speaker.
    pub ears: bool,
}
impl Pair {
    pub fn key(&self) -> String {
        format!("{:012X}", self.address)
    }
}

/// The paired audio devices. What's earbuds or headphones is told by Bluetooth's class of device or the maker's name.
fn paired() -> Vec<Pair> {
    let mut out = vec![];
    unsafe {
        let search = BLUETOOTH_DEVICE_SEARCH_PARAMS {
            dwSize: size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
            fReturnAuthenticated: true.into(),
            fReturnRemembered: true.into(),
            fReturnConnected: true.into(),
            ..Default::default()
        };
        let mut info = BLUETOOTH_DEVICE_INFO { dwSize: size_of::<BLUETOOTH_DEVICE_INFO>() as u32, ..Default::default() };
        let Ok(find) = BluetoothFindFirstDevice(&search, &mut info) else { return out };
        loop {
            let end = info.szName.iter().position(|c| *c == 0).unwrap_or(info.szName.len());
            let name = String::from_utf16_lossy(&info.szName[..end]);
            let (major, minor) = ((info.ulClassofDevice >> 8) & 0x1F, (info.ulClassofDevice >> 2) & 0x3F);
            // Audio: 1 headset, 2 hands-free, 6 headphones. Phones and speakers have the brand in their name too.
            let ears = major == 4 && matches!(minor, 1 | 2 | 6);
            let other = matches!(major, 1 | 2) || (major == 4 && matches!(minor, 5 | 7 | 8 | 9 | 10));
            let named = Brand::by_name(&name).is_some() && !other;
            if major == 4 || named {
                out.push(Pair { address: info.Address.Anonymous.ullLong, name, connected: info.fConnected.as_bool(), ears: ears || named });
            }
            if BluetoothFindNextDevice(find, &mut info).is_err() {
                break;
            }
        }
        BluetoothFindDeviceClose(find).ok();
    }
    out
}

/// The one level Windows itself has for a pair, as its Settings show it.
fn windows_battery(address: u64) -> Option<u8> {
    let wanted = format!("{address:012X}");
    unsafe {
        let filter = w!("BTHENUM");
        let mut n = 0;
        if CM_Get_Device_ID_List_SizeW(&mut n, filter, CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT) != CR_SUCCESS {
            return None;
        }
        let mut list = vec![0u16; n as usize];
        if CM_Get_Device_ID_ListW(filter, &mut list, CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT) != CR_SUCCESS {
            return None;
        }
        for id in list.split(|c| *c == 0).filter(|i| !i.is_empty()) {
            if !String::from_utf16_lossy(id).to_uppercase().contains(&wanted) {
                continue;
            }
            let id: Vec<u16> = id.iter().copied().chain([0]).collect();
            let mut node = 0;
            if CM_Locate_DevNodeW(&mut node, PCWSTR(id.as_ptr()), CM_LOCATE_DEVNODE_NORMAL) != CR_SUCCESS {
                continue;
            }
            let key = DEVPROPKEY { fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5), pid: 2 };
            let (mut kind, mut value, mut size) = (DEVPROPTYPE(0), 0u8, 1u32);
            if CM_Get_DevNode_PropertyW(node, &key, &mut kind, Some(&mut value), &mut size, 0) == CR_SUCCESS && value <= 100 {
                return Some(value);
            }
        }
    }
    None
}

/// Connects a pair's sound to this PC, or disconnects it, as Windows' Settings do. The outputs of a pair
/// that's away are still there, unplugged, and lead to the Bluetooth driver.
fn connect_sound(name: &str, on: bool) -> bool {
    const BT_AUDIO: GUID = GUID::from_u128(0x7fa06c40_b8f6_4c7e_8556_e8c33a12e54d);
    let run = || -> Result<bool> {
        unsafe {
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let list = all.EnumAudioEndpoints(eAll, DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_UNPLUGGED.0))?;
            let mut done = false;
            for i in 0..list.GetCount()? {
                let d = list.Item(i)?;
                let store = d.OpenPropertyStore(STGM_READ)?;
                let title = store
                    .GetValue(&windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName)
                    .and_then(|v| StructuredStorage::PropVariantToStringAlloc(&v))
                    .map(|s| take(s))
                    .unwrap_or_default();
                if !title.contains(name) {
                    continue;
                }
                let Ok(topology) = d.Activate::<IDeviceTopology>(CLSCTX_ALL, None) else { continue };
                let Ok(filter) = topology.GetConnector(0).and_then(|c| c.GetDeviceIdConnectedTo()).map(|s| take(s)) else { continue };
                if !filter.to_lowercase().contains("bth") {
                    continue;
                }
                let Ok(ks) = all.GetDevice(&HSTRING::from(filter)).and_then(|d| d.Activate::<IKsControl>(CLSCTX_ALL, None)) else { continue };
                let p = KSIDENTIFIER {
                    Anonymous: KSIDENTIFIER_0 {
                        Anonymous: KSIDENTIFIER_0_0 { Set: BT_AUDIO, Id: if on { 0 } else { 1 }, Flags: KSPROPERTY_TYPE_GET },
                    },
                };
                let mut n = 0;
                done |= ks.KsProperty(&p, size_of::<KSIDENTIFIER>() as u32, std::ptr::null_mut(), 0, &mut n).is_ok();
            }
            Ok(done)
        }
    };
    run().unwrap_or(false)
}

enum News {
    Pairs(Vec<Pair>, HashMap<u64, u8>),
    Opened(u32, Brand, Socket),
    Data(u32, Vec<u8>),
    /// The channel closed, or none opened.
    Closed(u32),
}

/// Closed when the last one using it lets go.
#[derive(Clone)]
struct Socket(Arc<Raw>);
struct Raw(SOCKET);
unsafe impl Send for Raw {}
unsafe impl Sync for Raw {}
impl Drop for Raw {
    fn drop(&mut self) {
        unsafe { closesocket(self.0) };
    }
}

impl Socket {
    /// Opens a pair's serial channel, by service or by number.
    fn open(address: u64, service: Option<GUID>, channel: u32) -> Option<Self> {
        unsafe {
            let s = socket(AF_BTH as i32, SOCK_STREAM, BTHPROTO_RFCOMM as i32).ok()?;
            let s = Self(Arc::new(Raw(s)));
            let to = SOCKADDR_BTH { addressFamily: AF_BTH, btAddr: address, serviceClassId: service.unwrap_or_default(), port: channel };
            (connect(s.0 .0, &to as *const _ as *const SOCKADDR, size_of::<SOCKADDR_BTH>() as i32) == 0).then_some(s)
        }
    }
    fn write(&self, mut b: &[u8]) -> bool {
        while !b.is_empty() {
            let n = unsafe { send(self.0 .0, b, SEND_RECV_FLAGS(0)) };
            if n <= 0 {
                return false;
            }
            b = &b[n as usize..];
        }
        true
    }
    fn close(&self) {
        unsafe { shutdown(self.0 .0, SD_BOTH) };
    }
}

pub struct Buds {
    target: Target,
    news: mpsc::Receiver<News>,
    tell: mpsc::Sender<News>,
    pub pairs: Vec<Pair>,
    levels: HashMap<u64, u8>,
    /// The pair the controls are for.
    pub current: Option<Pair>,
    pub driver: Option<Box<dyn Driver>>,
    brand: Brand,
    socket: Option<Socket>,
    opening: Option<Arc<AtomicBool>>,
    /// Counts links, so news from an earlier one is dropped.
    link: u32,
    /// When to try next, how often it failed, and when what's expected is due.
    retry: Option<u64>,
    failures: u32,
    answer_by: Option<u64>,
    /// When a link that says nothing counts as silent.
    talk_by: Option<u64>,
    refresh_at: u64,
    /// With the phone on purpose, so nothing connects again by itself.
    pub released: Option<u64>,
    pub busy: Option<&'static str>,
    busy_until: u64,
    scanning: Arc<AtomicBool>,
    /// When to look at Windows' own battery level again, for pairs that don't tell it themselves.
    look_at: u64,
}

impl Buds {
    pub fn new(target: Target) -> Self {
        unsafe { WSAStartup(0x0202, &mut WSADATA::default()) };
        let (tell, news) = mpsc::channel();
        Self {
            target, news, tell, pairs: vec![], levels: HashMap::new(), current: None, driver: None, brand: Brand::Basic, socket: None, opening: None, link: 0,
            retry: None, failures: 0, answer_by: None, talk_by: None, refresh_at: 0, released: None, busy: None, busy_until: 0,
            scanning: Arc::new(AtomicBool::new(false)), look_at: 0,
        }
    }

    pub fn state(&self) -> Option<&State> {
        self.driver.as_ref().map(|d| d.state())
    }

    /// Reads which pairs are connected, away from the interface as the radio can take its time.
    pub fn scan(&self) {
        if self.scanning.swap(true, AcqRel) {
            return;
        }
        let (tell, target, scanning) = (self.tell.clone(), self.target, self.scanning.clone());
        std::thread::spawn(move || {
            let pairs = paired();
            let levels = pairs.iter().filter(|p| p.connected).filter_map(|p| Some((p.address, windows_battery(p.address)?))).collect();
            scanning.store(false, Release);
            tell.send(News::Pairs(pairs, levels)).ok();
            target.post(WM_BUDS, 0, 0);
        });
    }

    /// The controls are for the pair the PC plays to, or else the first that's connected.
    pub fn choose(&mut self, playing: Option<&str>, now: u64) {
        let connected = || self.pairs.iter().filter(|p| p.connected && p.ears);
        let playing = playing.and_then(|name| connected().find(|p| !p.name.is_empty() && name.contains(&p.name)));
        let same = connected().find(|p| self.current.as_ref().is_some_and(|c| c.address == p.address));
        let next = playing.or(same).or_else(|| connected().next()).cloned();
        if next.as_ref().map(|p| p.address) != self.current.as_ref().map(|p| p.address) {
            self.pick(next, now);
        }
    }

    pub fn pick(&mut self, pair: Option<Pair>, now: u64) {
        self.drop_link();
        self.failures = 0;
        self.driver = None;
        self.current = pair;
        if let Some(p) = &self.current {
            self.brand = Brand::by_name(&p.name).unwrap_or(Brand::Basic);
            self.driver = Some(self.brand.driver(&p.name));
            // Opened earlier, the channel hangs while the sound is still being set up.
            self.retry = Some(now + 3000);
            self.show_level();
        }
    }

    /// Windows' own level counts for pairs that don't say more.
    fn show_level(&mut self) {
        let Some(level) = self.current.as_ref().and_then(|p| self.levels.get(&p.address)) else { return };
        if let Some(d) = &mut self.driver {
            let s = d.state_mut();
            if s.left.is_none() && s.right.is_none() && (s.single.is_none() || self.brand == Brand::Basic) {
                s.single = Battery::new(*level, false);
            }
        }
    }

    fn drop_link(&mut self) {
        self.link += 1;
        if let Some(s) = self.socket.take() {
            s.close();
        }
        if let Some(o) = self.opening.take() {
            o.store(true, Release);
        }
        (self.retry, self.answer_by, self.talk_by) = (None, None, None);
    }

    fn open(&mut self) {
        let Some(p) = self.current.clone() else { return };
        self.link += 1;
        let (link, brand, tell, target) = (self.link, self.brand, self.tell.clone(), self.target);
        let cancelled = Arc::new(AtomicBool::new(false));
        self.opening = Some(cancelled.clone());
        std::thread::spawn(move || {
            let r = brand.route(&p.name);
            let post = |n| {
                tell.send(n).ok();
                target.post(WM_BUDS, 0, 0);
            };
            let services = r.services.iter().map(|s| (Some(guid(s)), 0));
            let channels = r.channels.iter().map(|c| (None, *c as u32));
            for (service, channel) in services.chain(channels) {
                if cancelled.load(Acquire) {
                    return;
                }
                let Some(s) = Socket::open(p.address, service, channel) else { continue };
                if cancelled.load(Acquire) {
                    return;
                }
                post(News::Opened(link, brand, s.clone()));
                let mut b = [0u8; 2048];
                loop {
                    let n = unsafe { recv(s.0 .0, &mut b, SEND_RECV_FLAGS(0)) };
                    if n <= 0 {
                        break;
                    }
                    post(News::Data(link, b[..n as usize].to_vec()));
                }
                break;
            }
            post(News::Closed(link));
        });
    }

    fn with_driver(&mut self, now: u64, f: impl FnOnce(&mut dyn Driver, &mut Io)) {
        let mut io = Io { now, ..Default::default() };
        let Some(d) = &mut self.driver else { return };
        f(d.as_mut(), &mut io);
        let Some(s) = self.socket.clone() else { return };
        if !io.out.iter().all(|b| s.write(b)) {
            self.lost(now);
        } else if io.expects && self.answer_by.is_none() {
            self.answer_by = Some(now + 3000);
        }
    }

    fn lost(&mut self, now: u64) {
        self.drop_link();
        self.failures += 1;
        if self.current.as_ref().is_some_and(|c| c.connected) {
            // 6 s, then 12, and so on up to 5 minutes.
            self.retry = Some(now + (6000u64 << (self.failures - 1).min(6)).min(300_000));
        }
    }

    /// Takes in what the threads reported. Returns whether pairs came or went.
    pub fn read_news(&mut self, now: u64) -> bool {
        let mut moved = false;
        while let Ok(n) = self.news.try_recv() {
            match n {
                News::Pairs(pairs, levels) => {
                    self.levels = levels;
                    moved |= pairs != self.pairs;
                    self.pairs = pairs;
                    if let Some(c) = &mut self.current {
                        c.connected = self.pairs.iter().any(|p| p.address == c.address && p.connected);
                        if !c.connected {
                            self.pick(None, now);
                        }
                    }
                    self.show_level();
                }
                News::Opened(link, brand, socket) if link == self.link => {
                    self.socket = Some(socket);
                    if brand != Brand::Basic {
                        self.talk_by = Some(now + 6000);
                    }
                    self.refresh_at = now + 30_000;
                    self.with_driver(now, |d, io| d.opened(io));
                }
                News::Data(link, b) if link == self.link => {
                    (self.answer_by, self.talk_by) = (None, None);
                    self.failures = 0;
                    self.with_driver(now, |d, io| d.received(&b, io));
                }
                News::Closed(link) if link == self.link => {
                    self.lost(now);
                    // A pair whose own channel doesn't open twice still has to work with the basics.
                    if self.failures >= 2 {
                        self.fall_back(now);
                    }
                }
                _ => {}
            }
        }
        moved
    }

    fn fall_back(&mut self, now: u64) {
        if self.brand == Brand::Basic {
            return;
        }
        self.drop_link();
        self.brand = Brand::Basic;
        self.failures = 0;
        self.driver = Some(Brand::Basic.driver(""));
        self.retry = Some(now + 1000);
        self.show_level();
    }

    pub fn change(&mut self, c: Change, now: u64) {
        self.with_driver(now, |d, io| d.change(c, io));
    }

    pub fn reconnect(&mut self, now: u64) {
        let p = self.current.clone();
        self.pick(p, now);
        self.retry = Some(now);
    }

    pub fn is_linked(&self) -> bool {
        self.socket.is_some()
    }

    /// Hands the pair to the phone, or takes it back.
    pub fn move_sound(&mut self, address: u64, here: bool, now: u64) {
        let Some(p) = self.pairs.iter().find(|p| p.address == address).cloned() else { return };
        if !here && self.current.as_ref().is_some_and(|c| c.address == address) {
            self.drop_link();
        }
        self.released = (!here).then_some(address);
        self.busy = Some(if here { "Connecting\u{2026}" } else { "Disconnecting\u{2026}" });
        self.busy_until = now + if here { 12_000 } else { 5_000 };
        let (target, tell) = (self.target, self.tell.clone());
        std::thread::spawn(move || {
            let _com = super::engine::Com::new();
            // Buds that are busy with the phone need to be asked more than once.
            for _ in 0..if here { 3 } else { 1 } {
                connect_sound(&p.name, here);
                std::thread::sleep(std::time::Duration::from_millis(2500));
                let pairs = paired();
                let over = pairs.iter().any(|x| x.address == p.address && x.connected == here);
                tell.send(News::Pairs(pairs, HashMap::new())).ok();
                target.post(WM_BUDS, 0, 0);
                if over {
                    break;
                }
            }
        });
    }

    /// When `tick` has something to do next.
    pub fn due(&self) -> Option<u64> {
        let linked = self.socket.is_some().then_some(self.refresh_at);
        let busy = self.busy.map(|_| self.busy_until);
        let driver = self.driver.as_ref().filter(|_| self.socket.is_some()).and_then(|d| d.due());
        let look = self.watches_windows().then_some(self.look_at);
        [look, self.retry, self.answer_by, self.talk_by, linked, busy, driver].into_iter().flatten().min()
    }

    fn watches_windows(&self) -> bool {
        self.brand == Brand::Basic && self.current.as_ref().is_some_and(|c| c.connected)
    }

    pub fn tick(&mut self, now: u64) {
        if self.look_at <= now && self.watches_windows() {
            self.look_at = now + 300_000;
            self.scan();
        }
        let over = |t: Option<u64>| t.is_some_and(|t| t <= now);
        if over(self.retry) {
            self.retry = None;
            self.open();
        }
        if over(self.talk_by) {
            self.fall_back(now);
        } else if over(self.answer_by) {
            self.lost(now);
        }
        if self.busy.is_some() && (self.busy_until <= now || self.released.is_none_or(|r| !self.pairs.iter().any(|p| p.address == r && p.connected)) && self.busy == Some("Disconnecting\u{2026}")) {
            self.busy = None;
        }
        if self.socket.is_some() {
            if self.driver.as_ref().and_then(|d| d.due()).is_some_and(|t| t <= now) {
                self.with_driver(now, |d, io| d.tick(io));
            }
            if self.refresh_at <= now {
                self.refresh_at = now + 30_000;
                self.with_driver(now, |d, io| d.refresh(io));
            }
        }
    }

    /// Made-up earbuds, to show the interface.
    pub fn demo(&mut self) {
        use amplura::buds::*;
        let p = Pair { address: 1, name: "OnePlus Buds 4".into(), connected: true, ears: true };
        self.pairs = vec![p.clone()];
        self.current = Some(p);
        self.brand = Brand::Oppo;
        let mut d = Brand::Oppo.driver("OnePlus Buds 4");
        *d.state_mut() = State {
            product: Some("065414".into()),
            firmware: Some("126.126.105".into()),
            left: Battery::new(92, false),
            right: Battery::new(88, false),
            case: Battery::new(70, false),
            mode: Some(Noise::Anc),
            level: Some(Level::Max),
            eq: Some(5),
            custom: vec![CustomEq { id: 5, name: "Custom".into(), min: -6, max: 6, bands: vec![(62, 3), (250, 1), (1000, 0), (4000, 2), (8000, 3), (16000, 1)] }],
            switches: [(Switch::LowLatency, false), (Switch::SpatialAudio, false), (Switch::BassBoost, true), (Switch::WearDetection, true)].into(),
            gestures: [Side::Left, Side::Right].into_iter().flat_map(|s| [((s, 1), 1), ((s, 2), 6), ((s, 3), 5), ((s, 4), 8)]).collect(),
            hosts: vec!["Pixel 9".into()],
            ..Default::default()
        };
        self.driver = Some(d);
    }
}

fn guid(s: &str) -> GUID {
    GUID::from_u128(u128::from_str_radix(&s.replace('-', ""), 16).unwrap_or(0))
}
