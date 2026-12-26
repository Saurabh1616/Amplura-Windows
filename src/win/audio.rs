//! Windows' side of the sound: outputs, microphones, what plays, and where each app plays.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use windows::core::*;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::Endpoints::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::WinRT::RoGetActivationFactory;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Something about the sound changed: read it again.
pub const WM_AUDIO: u32 = 0x8000 + 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Speakers,
    Headphones,
    Monitor,
    Virtual,
    Microphone,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub look: Look,
    pub bluetooth: bool,
    pub volume: f32,
    pub muted: bool,
    /// How far the volume is below its loudest, in dB.
    pub down: f32,
}

pub struct Session {
    pub pid: u32,
    /// The program's path in lower case; "system" for Windows' own sounds.
    pub key: String,
    pub device: String,
    pub active: bool,
    pub volume: f32,
    pub muted: bool,
    control: Control,
    meter: Option<IAudioMeterInformation>,
}

enum Control {
    Windows(ISimpleAudioVolume),
    #[cfg(test)]
    Fake(std::rc::Rc<std::cell::Cell<(f32, bool)>>),
}
impl Control {
    fn set(&self, volume: Option<f32>, mute: Option<bool>) {
        match self {
            Control::Windows(c) => unsafe {
                volume.map(|v| c.SetMasterVolume(v, &OURS).ok());
                mute.map(|m| c.SetMute(m, &OURS).ok());
            },
            #[cfg(test)]
            Control::Fake(c) => c.set((volume.unwrap_or(c.get().0), mute.unwrap_or(c.get().1))),
        }
    }
}

/// What the app asks of Windows, so its decisions can be tested with a made-up PC.
pub trait Sound {
    fn can_route(&self) -> bool;
    fn devices(&self, input: bool) -> Vec<Device>;
    fn default(&self, input: bool) -> Option<String>;
    fn set_default(&self, id: &str);
    fn set_volume(&self, id: &str, v: f32);
    fn set_mute(&self, id: &str, m: bool);
    fn peak(&self, id: &str) -> f32;
    fn sessions(&self, devices: &[Device], input: bool) -> Vec<Session>;
    fn program(&self, key: &str) -> Option<String>;
    fn route(&self, pid: u32) -> Option<String>;
    fn set_route(&self, pid: u32, to: Option<&str>);
    fn clear_routes(&self);
}

#[cfg(test)]
impl Session {
    pub fn fake(pid: u32, key: &str, device: &str, now: std::rc::Rc<std::cell::Cell<(f32, bool)>>) -> Self {
        let (volume, muted) = now.get();
        Self { pid, key: key.into(), device: device.into(), active: true, volume, muted, control: Control::Fake(now), meter: None }
    }
}

impl Session {
    pub fn set_volume(&self, v: f32) {
        if (self.volume - v).abs() > 0.001 {
            self.control.set(Some(v.clamp(0.0, 1.0)), None);
        }
    }
    pub fn set_mute(&self, m: bool) {
        if self.muted != m {
            self.control.set(None, Some(m));
        }
    }
    pub fn peak(&self) -> f32 {
        self.meter.as_ref().and_then(|m| unsafe { m.GetPeakValue().ok() }).unwrap_or(0.0)
    }
}

/// Marks the changes Amplura makes itself, so it doesn't answer them.
const OURS: GUID = GUID::from_u128(0x3f0a4c1e_6b1d_4b57_9a10_a3f1b2c4d5e6);

/// A window to post to, which any thread may do.
#[derive(Clone, Copy)]
pub struct Target(pub isize);
impl Target {
    pub fn post(self, message: u32, w: usize, l: isize) {
        unsafe { PostMessageW(Some(HWND(self.0 as *mut c_void)), message, WPARAM(w), LPARAM(l)).ok() };
    }
}

#[implement(IMMNotificationClient)]
struct DeviceEvents(Target);
impl IMMNotificationClient_Impl for DeviceEvents_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        self.0.post(WM_AUDIO, 1, 0);
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        self.0.post(WM_AUDIO, 1, 0);
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, _: EDataFlow, role: ERole, _: &PCWSTR) -> Result<()> {
        if role == eConsole {
            self.0.post(WM_AUDIO, 1, 0);
        }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

#[implement(IAudioEndpointVolumeCallback)]
struct VolumeEvents(Target);
impl IAudioEndpointVolumeCallback_Impl for VolumeEvents_Impl {
    fn OnNotify(&self, data: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        if data.is_null() || unsafe { (*data).guidEventContext } != OURS {
            self.0.post(WM_AUDIO, 0, 0);
        }
        Ok(())
    }
}

#[implement(IAudioSessionNotification)]
struct NewSessions(Target);
impl IAudioSessionNotification_Impl for NewSessions_Impl {
    fn OnSessionCreated(&self, _: Ref<IAudioSessionControl>) -> Result<()> {
        self.0.post(WM_AUDIO, 0, 0);
        Ok(())
    }
}

#[implement(IAudioSessionEvents)]
struct SessionEvents(Target);
impl IAudioSessionEvents_Impl for SessionEvents_Impl {
    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnSimpleVolumeChanged(&self, _: f32, _: BOOL, context: *const GUID) -> Result<()> {
        if context.is_null() || unsafe { *context } != OURS {
            self.0.post(WM_AUDIO, 0, 0);
        }
        Ok(())
    }
    fn OnChannelVolumeChanged(&self, _: u32, _: *const f32, _: u32, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnStateChanged(&self, _: AudioSessionState) -> Result<()> {
        self.0.post(WM_AUDIO, 0, 0);
        Ok(())
    }
    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> Result<()> {
        self.0.post(WM_AUDIO, 0, 0);
        Ok(())
    }
}

struct Endpoint {
    volume: Option<IAudioEndpointVolume>,
    on_volume: IAudioEndpointVolumeCallback,
    manager: Option<IAudioSessionManager2>,
    on_session: IAudioSessionNotification,
    meter: Option<IAudioMeterInformation>,
}
impl Drop for Endpoint {
    fn drop(&mut self) {
        unsafe {
            if let Some(v) = &self.volume {
                v.UnregisterControlChangeNotify(&self.on_volume).ok();
            }
            if let Some(m) = &self.manager {
                m.UnregisterSessionNotification(&self.on_session).ok();
            }
        }
    }
}

pub struct Audio {
    target: Target,
    enumerator: IMMDeviceEnumerator,
    events: IMMNotificationClient,
    endpoints: RefCell<HashMap<String, Endpoint>>,
    watched: RefCell<HashMap<String, (IAudioSessionControl, IAudioSessionEvents)>>,
    paths: RefCell<HashMap<u32, String>>,
    routes: Option<Routes>,
    /// What was last routed where, so nothing is asked twice.
    routed: RefCell<HashMap<u32, Option<String>>>,
}

impl Drop for Audio {
    fn drop(&mut self) {
        unsafe {
            self.enumerator.UnregisterEndpointNotificationCallback(&self.events).ok();
            for (c, e) in self.watched.borrow().values() {
                c.UnregisterAudioSessionNotification(e).ok();
            }
        }
    }
}

impl Audio {
    pub fn new(target: Target) -> Result<Self> {
        unsafe {
            let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let events: IMMNotificationClient = DeviceEvents(target).into();
            enumerator.RegisterEndpointNotificationCallback(&events)?;
            Ok(Self {
                target, enumerator, events, endpoints: Default::default(), watched: Default::default(), paths: Default::default(), routes: Routes::new(),
                routed: Default::default(),
            })
        }
    }

    fn list(&self, flow: EDataFlow) -> Result<Vec<IMMDevice>> {
        unsafe {
            let all = self.enumerator.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
            Ok((0..all.GetCount()?).filter_map(|i| all.Item(i).ok()).collect())
        }
    }

    fn with<T>(&self, id: &str, device: Option<&IMMDevice>, f: impl FnOnce(&Endpoint) -> Option<T>) -> Option<T> {
        let mut all = self.endpoints.borrow_mut();
        if !all.contains_key(id) {
            let d = match device {
                Some(d) => d.clone(),
                None => unsafe { self.enumerator.GetDevice(&HSTRING::from(id)).ok()? },
            };
            let e = Endpoint {
                volume: unsafe { d.Activate(CLSCTX_ALL, None).ok() },
                on_volume: VolumeEvents(self.target).into(),
                manager: unsafe { d.Activate(CLSCTX_ALL, None).ok() },
                on_session: NewSessions(self.target).into(),
                meter: unsafe { d.Activate(CLSCTX_ALL, None).ok() },
            };
            unsafe {
                if let Some(v) = &e.volume {
                    v.RegisterControlChangeNotify(&e.on_volume).ok();
                }
                if let Some(m) = &e.manager {
                    m.RegisterSessionNotification(&e.on_session).ok();
                }
            }
            all.insert(id.into(), e);
        }
        f(&all[id])
    }

    fn path(&self, pid: u32) -> String {
        self.paths.borrow_mut().entry(pid).or_insert_with(|| process_path(pid)).clone()
    }
}

impl Sound for Audio {
    /// Whether Windows lets an app be sent to another output.
    fn can_route(&self) -> bool {
        self.routes.is_some()
    }

    fn devices(&self, input: bool) -> Vec<Device> {
        let list = self.list(if input { eCapture } else { eRender }).unwrap_or_default();
        let out: Vec<Device> = list
            .iter()
            .filter_map(|d| unsafe {
                let id = take(d.GetId().ok()?);
                let store = d.OpenPropertyStore(STGM_READ).ok()?;
                let text = |k: &PROPERTYKEY| store.GetValue(k).ok().and_then(|v| PropVariantToStringAlloc(&v).ok()).map(|s| take(s)).unwrap_or_default();
                let name = text(&PKEY_Device_FriendlyName);
                let form = store.GetValue(&PKEY_AudioEndpoint_FormFactor).ok().and_then(|v| u32::try_from(&v).ok()).unwrap_or(99);
                // Which bus it's on: BTHENUM, HDAUDIO, USB, ROOT for software ones.
                let bus = text(&PROPERTYKEY { fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 24 }).to_uppercase();
                let lower = name.to_lowercase();
                let look = if input {
                    Look::Microphone
                } else if bus == "ROOT" || ["virtual", "cable input", "voicemeeter", "steam streaming"].iter().any(|v| lower.contains(v)) {
                    Look::Virtual
                } else if form == Headphones.0 as u32 || form == Headset.0 as u32 {
                    Look::Headphones
                } else if form == DigitalAudioDisplayDevice.0 as u32 {
                    Look::Monitor
                } else {
                    Look::Speakers
                };
                let (volume, muted, down) = self
                    .with(&id, Some(d), |e| {
                        let v = e.volume.as_ref()?;
                        let level = v.GetMasterVolumeLevelScalar().unwrap_or(1.0);
                        let (mut low, mut high, mut step) = (0.0, 0.0, 0.0);
                        v.GetVolumeRange(&mut low, &mut high, &mut step).ok();
                        Some((level, v.GetMute().is_ok_and(|m| m.as_bool()), high - v.GetMasterVolumeLevel().unwrap_or(high)))
                    })
                    .unwrap_or((1.0, false, 0.0));
                Some(Device { id, name, look, bluetooth: bus.starts_with("BTH"), volume, muted, down })
            })
            .collect();
        if !input {
            // What's unplugged is let go of.
            let inputs = self.list(eCapture).unwrap_or_default().iter().filter_map(|d| unsafe { d.GetId().ok().map(|i| take(i)) }).collect::<Vec<_>>();
            self.endpoints.borrow_mut().retain(|id, _| out.iter().any(|d| d.id == *id) || inputs.contains(id));
        }
        out
    }

    fn default(&self, input: bool) -> Option<String> {
        unsafe { self.enumerator.GetDefaultAudioEndpoint(if input { eCapture } else { eRender }, eConsole).ok()?.GetId().ok().map(|i| take(i)) }
    }

    fn set_default(&self, id: &str) {
        unsafe {
            let Ok(p) = CoCreateInstance::<_, IUnknown>(&GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9), None, CLSCTX_ALL) else { return };
            let Ok(p) = p.cast::<IPolicyConfig>() else { return };
            let id = HSTRING::from(id);
            for role in [eConsole, eMultimedia, eCommunications] {
                p.set_default_endpoint(PCWSTR(id.as_ptr()), role).ok().ok();
            }
        }
    }

    fn set_volume(&self, id: &str, v: f32) {
        self.with(id, None, |e| unsafe { e.volume.as_ref()?.SetMasterVolumeLevelScalar(v.clamp(0.0, 1.0), &OURS).ok() });
    }

    fn set_mute(&self, id: &str, m: bool) {
        self.with(id, None, |e| unsafe { e.volume.as_ref()?.SetMute(m, &OURS).ok() });
    }

    fn peak(&self, id: &str) -> f32 {
        self.with(id, None, |e| unsafe { e.meter.as_ref()?.GetPeakValue().ok() }).unwrap_or(0.0)
    }

    /// Everything that plays, or records with `input`.
    fn sessions(&self, devices: &[Device], input: bool) -> Vec<Session> {
        let mut out = vec![];
        let mut seen = vec![];
        for d in devices {
            self.with(&d.id, None, |e| unsafe {
                let all = e.manager.as_ref()?.GetSessionEnumerator().ok()?;
                for i in 0..all.GetCount().ok()? {
                    let Ok(c) = all.GetSession(i) else { continue };
                    let Ok(c2) = c.cast::<IAudioSessionControl2>() else { continue };
                    let state = c2.GetState().unwrap_or(AudioSessionStateExpired);
                    if state == AudioSessionStateExpired {
                        continue;
                    }
                    let system = c2.IsSystemSoundsSession() == S_OK;
                    let pid = c2.GetProcessId().unwrap_or(0);
                    let key = if system { "system".into() } else { self.path(pid).to_lowercase() };
                    if key.is_empty() || (!system && pid == GetCurrentProcessId()) {
                        continue;
                    }
                    if let Ok(id) = c2.GetSessionInstanceIdentifier().map(|i| take(i)) {
                        let mut watched = self.watched.borrow_mut();
                        if !watched.contains_key(&id) {
                            let events: IAudioSessionEvents = SessionEvents(self.target).into();
                            if c.RegisterAudioSessionNotification(&events).is_ok() {
                                watched.insert(id.clone(), (c.clone(), events));
                            }
                        }
                        seen.push(id);
                    }
                    let Ok(vol) = c.cast::<ISimpleAudioVolume>() else { continue };
                    out.push(Session {
                        pid, key,
                        device: d.id.clone(),
                        active: state == AudioSessionStateActive,
                        volume: vol.GetMasterVolume().unwrap_or(1.0),
                        muted: vol.GetMute().is_ok_and(|m| m.as_bool()),
                        meter: c.cast().ok(),
                        control: Control::Windows(vol),
                    });
                }
                Some(())
            });
        }
        if !input {
            self.watched.borrow_mut().retain(|id, (c, e)| {
                let keep = seen.contains(id) || unsafe { c.GetState() }.is_ok_and(|s| s != AudioSessionStateExpired);
                if !keep {
                    unsafe { c.UnregisterAudioSessionNotification(&*e).ok() };
                }
                keep
            });
            let live: Vec<u32> = out.iter().map(|s| s.pid).collect();
            self.paths.borrow_mut().retain(|p, _| live.contains(p));
            self.routed.borrow_mut().retain(|p, _| live.contains(p));
        }
        out
    }

    /// The program's path as it's written, for its name and icon.
    fn program(&self, key: &str) -> Option<String> {
        self.paths.borrow().values().find(|p| p.to_lowercase() == key).cloned()
    }

    /// Where Windows sends this process; None for the PC's output.
    fn route(&self, pid: u32) -> Option<String> {
        self.routes.as_ref()?.get(pid)
    }

    /// Sends a process to an output, or back to the PC's with None. Windows remembers it for the program.
    fn set_route(&self, pid: u32, to: Option<&str>) {
        let Some(r) = &self.routes else { return };
        let mut routed = self.routed.borrow_mut();
        let known = routed.entry(pid).or_insert_with(|| r.get(pid));
        if known.as_deref() != to && r.set(pid, to) {
            *known = to.map(Into::into);
        }
    }

    /// Every program plays on the PC's output again, also those that aren't running.
    fn clear_routes(&self) {
        if let Some(r) = &self.routes {
            r.clear();
            self.routed.borrow_mut().clear();
        }
    }
}

/// Takes over a string that Windows allocated.
pub fn take(p: PWSTR) -> String {
    unsafe {
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const c_void));
        s
    }
}

pub fn process_path(pid: u32) -> String {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let mut b = [0u16; 1024];
        let mut n = b.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok();
        CloseHandle(h).ok();
        if ok { String::from_utf16_lossy(&b[..n as usize]) } else { String::new() }
    }
}

/// The name a program gives itself, such as "Google Chrome", or else its file's.
pub fn program_name(path: &str) -> String {
    let name = own_name(path);
    // "spotify" looks better as "Spotify"; "iTunes" is meant that way.
    let mut c = name.chars();
    match c.next() {
        Some(f) if !name.contains(char::is_uppercase) => f.to_uppercase().chain(c).collect(),
        _ => name,
    }
}
fn own_name(path: &str) -> String {
    let file = path.rsplit(['\\', '/']).next().unwrap_or(path);
    let stem = file.strip_suffix(".exe").or(file.strip_suffix(".EXE")).unwrap_or(file).to_string();
    let described = unsafe {
        (|| {
            let p = HSTRING::from(path);
            let n = GetFileVersionInfoSizeW(&p, None);
            let mut data = vec![0u8; n as usize];
            if n == 0 || GetFileVersionInfoW(&p, None, n, data.as_mut_ptr() as *mut c_void).is_err() {
                return None;
            }
            let (mut at, mut len) = (std::ptr::null_mut(), 0u32);
            if !VerQueryValueW(data.as_ptr() as *const c_void, w!("\\VarFileInfo\\Translation"), &mut at, &mut len).as_bool() || len < 4 {
                return None;
            }
            let lang = std::slice::from_raw_parts(at as *const u16, 2);
            let q = HSTRING::from(format!("\\StringFileInfo\\{:04x}{:04x}\\FileDescription", lang[0], lang[1]));
            if !VerQueryValueW(data.as_ptr() as *const c_void, &q, &mut at, &mut len).as_bool() || len < 2 {
                return None;
            }
            Some(String::from_utf16_lossy(std::slice::from_raw_parts(at as *const u16, len as usize - 1)))
        })()
    };
    described.map(|s| s.trim_matches(['\0', ' ']).to_string()).filter(|s| !s.is_empty() && s.len() < 60).unwrap_or(stem)
}

// Windows' Settings changes the default output through this interface; it isn't documented, but has
// been the same since Windows 7. Only the last two calls matter, the rest keep their places.
#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn a(&self) -> HRESULT;
    fn b(&self) -> HRESULT;
    fn c(&self) -> HRESULT;
    fn d(&self) -> HRESULT;
    fn e(&self) -> HRESULT;
    fn f(&self) -> HRESULT;
    fn g(&self) -> HRESULT;
    fn h(&self) -> HRESULT;
    fn i(&self) -> HRESULT;
    fn j(&self) -> HRESULT;
    fn set_default_endpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
}

/// Sends each app to its own output, as "App volume and device preferences" in Windows' Settings
/// does. Undocumented as well: the two IDs are the ones known from EarTrumpet, for Windows 10 up to
/// 21H1 and for everything since. If neither answers, the outputs of apps can't be changed.
struct Routes(IInspectable);

impl Routes {
    fn new() -> Option<Self> {
        let class = HSTRING::from("Windows.Media.Internal.AudioPolicyConfig");
        let ids = [GUID::from_u128(0xab3d4648_e242_459f_b02f_541c70306324), GUID::from_u128(0x2a59116d_6c4f_45e0_a74f_707e3fef9258)];
        let factory: IInspectable = unsafe { RoGetActivationFactory(&class).ok()? };
        ids.iter().find_map(|id| unsafe {
            let mut p = std::ptr::null_mut();
            factory.query(id, &mut p).is_ok().then(|| Self(IInspectable::from_raw(p)))
        })
    }

    /// The method at a place in the interface's table: 6 of IInspectable, then 19 about other things.
    unsafe fn method(&self, i: usize) -> *const c_void {
        *(*(self.0.as_raw() as *const *const *const c_void)).add(i)
    }

    fn set(&self, pid: u32, device: Option<&str>) -> bool {
        // An empty name puts it back on the PC's output.
        let name = device.map(|d| HSTRING::from(format!("\\\\?\\SWD#MMDEVAPI#{d}#{{e6327cad-dcec-4949-ae8a-991e976a79d2}}"))).unwrap_or_default();
        unsafe {
            type F = unsafe extern "system" fn(*mut c_void, u32, EDataFlow, ERole, *mut c_void) -> HRESULT;
            let f: F = std::mem::transmute(self.method(25));
            let raw: *mut c_void = std::mem::transmute_copy(&name);
            [eConsole, eMultimedia].into_iter().all(|role| f(self.0.as_raw(), pid, eRender, role, raw).is_ok())
        }
    }

    fn get(&self, pid: u32) -> Option<String> {
        unsafe {
            type F = unsafe extern "system" fn(*mut c_void, u32, EDataFlow, ERole, *mut *mut c_void) -> HRESULT;
            let f: F = std::mem::transmute(self.method(26));
            let mut raw = std::ptr::null_mut();
            f(self.0.as_raw(), pid, eRender, eConsole, &mut raw).ok().ok()?;
            let s: HSTRING = std::mem::transmute(raw);
            let s = s.to_string();
            let id = s.strip_prefix("\\\\?\\SWD#MMDEVAPI#")?;
            Some(id.split_once('#').map_or(id, |x| x.0).to_string())
        }
    }

    fn clear(&self) {
        unsafe {
            type F = unsafe extern "system" fn(*mut c_void) -> HRESULT;
            let f: F = std::mem::transmute(self.method(27));
            f(self.0.as_raw()).ok().ok();
        }
    }
}
