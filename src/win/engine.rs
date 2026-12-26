//! Works on the sound of apps. Windows can't change another app's sound, but it can send the app to a
//! spare output where nobody hears it and let Amplura listen to that one app. Amplura then plays the
//! result where it belongs.
//!
//!   app -> spare output (silent)
//!    \-> Source: process capture, effects -> Ring -> Bus: one per real output
//!
//! An app that nothing is changed about isn't touched: Windows itself does its volume and output.

use amplura::dsp::{Chain, ChainValues, Frame, Ring, RingReader};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;

pub const RATE: u32 = 48_000;
/// Frames waiting between an app and an output: 20 ms.
const QUEUE: usize = 960;

pub struct Event(pub HANDLE);
unsafe impl Send for Event {}
unsafe impl Sync for Event {}
impl Event {
    pub fn new() -> Result<Self> {
        unsafe { Ok(Self(CreateEventW(None, false, false, None)?)) }
    }
    pub fn set(&self) {
        unsafe { SetEvent(self.0).ok() };
    }
}
impl Drop for Event {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0).ok() };
    }
}

/// 32-bit float stereo at 48 kHz; Windows converts to and from what the device has.
pub fn format() -> WAVEFORMATEX {
    WAVEFORMATEX { wFormatTag: 3, nChannels: 2, nSamplesPerSec: RATE, nAvgBytesPerSec: RATE * 8, nBlockAlign: 8, wBitsPerSample: 32, cbSize: 0 }
}

pub struct Com;
impl Com {
    pub fn new() -> Self {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok() };
        Self
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

/// Audio threads go before everything else, or the sound stutters when the PC is busy.
struct Priority(HANDLE);
impl Priority {
    fn new() -> Self {
        let mut index = 0;
        Self(unsafe { AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut index).unwrap_or_default() })
    }
}
impl Drop for Priority {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe { AvRevertMmThreadCharacteristics(self.0).ok() };
        }
    }
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Activated(Arc<Event>);
impl IActivateAudioInterfaceCompletionHandler_Impl for Activated_Impl {
    fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> Result<()> {
        self.0.set();
        Ok(())
    }
}

/// Listens to one process and the ones it started. Needs Windows 10 2004 or later.
pub fn open_process(pid: u32) -> Result<IAudioClient> {
    unsafe {
        let params = AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                    TargetProcessId: pid,
                    ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
                },
            },
        };
        let mut v = std::mem::ManuallyDrop::new(PROPVARIANT::default()); // the blob is ours, so it mustn't be freed
        let inner = &mut *v.Anonymous.Anonymous;
        inner.vt = windows::Win32::System::Variant::VT_BLOB;
        inner.Anonymous.blob = BLOB { cbSize: size_of_val(&params) as u32, pBlobData: &params as *const _ as *mut u8 };
        let done = Arc::new(Event::new()?);
        let handler: IActivateAudioInterfaceCompletionHandler = Activated(done.clone()).into();
        let op = ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(&*v), &handler)?;
        if WaitForSingleObject(done.0, 5000) != WAIT_OBJECT_0 {
            // `params` has to live as long as Windows may read it.
            std::mem::forget((op, handler));
            return Err(E_FAIL.into());
        }
        let (mut hr, mut client) = (S_OK, None);
        op.GetActivateResult(&mut hr, &mut client)?;
        hr.ok()?;
        let client: IAudioClient = client.ok_or(E_POINTER)?.cast()?;
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
            200_000,
            0,
            &format(),
            None,
        )?;
        Ok(client)
    }
}

/// Hands on everything a capture client has, `None` for silence, until `stop` is set or it breaks.
pub fn listen(client: &IAudioClient, stop: &Event, mut heard: impl FnMut(Option<&[Frame]>, usize) -> bool) -> Result<()> {
    unsafe {
        let ready = Event::new()?;
        client.SetEventHandle(ready.0)?;
        let capture: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        let _priority = Priority::new();
        let result = (|| loop {
            match WaitForMultipleObjects(&[stop.0, ready.0], false, INFINITE) {
                WAIT_OBJECT_0 => return Ok(()),
                WAIT_FAILED => return Err(Error::from_thread()),
                _ => {}
            }
            while capture.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null();
                let go = heard(if silent { None } else { Some(std::slice::from_raw_parts(data as *const Frame, frames as usize)) }, frames as usize);
                capture.ReleaseBuffer(frames)?;
                if !go {
                    return Ok(());
                }
            }
        })();
        client.Stop().ok();
        result
    }
}

/// Outputs that went to sleep because nothing played, to be woken by the first sound.
static ASLEEP: AtomicU32 = AtomicU32::new(0);
static WAKE: Mutex<Vec<Arc<Event>>> = Mutex::new(vec![]);

struct Shared {
    ring: Arc<Ring>,
    values: Mutex<Option<ChainValues>>,
    peak: AtomicU32,
    /// Any sound at all arrived.
    heard: AtomicBool,
    failed: AtomicBool,
    stop: Event,
}

struct Source {
    shared: Arc<Shared>,
    values: ChainValues,
    thread: Option<JoinHandle<()>>,
}

impl Source {
    fn new(pid: u32, values: ChainValues) -> Result<Self> {
        let shared = Arc::new(Shared {
            ring: Arc::new(Ring::new()), values: Mutex::new(None), peak: AtomicU32::new(0), heard: AtomicBool::new(false), failed: AtomicBool::new(false),
            stop: Event::new()?,
        });
        let (s, v) = (shared.clone(), values.clone());
        let thread = std::thread::Builder::new().name("source".into()).spawn(move || {
            let _com = Com::new();
            if open_process(pid).and_then(|c| s.run(&c, v)).is_err() {
                s.failed.store(true, Release);
            }
        });
        Ok(Self { shared, values, thread: thread.ok() })
    }
}

impl Shared {
    fn run(&self, client: &IAudioClient, first: ChainValues) -> Result<()> {
        let mut chain = Chain::new(RATE as f64, first, true);
        let mut buffer = vec![[0f32; 2]; RATE as usize / 5];
        let mut quiet = usize::MAX / 2;
        listen(client, &self.stop, |sound, frames| {
            if let Ok(mut v) = self.values.try_lock() {
                if let Some(v) = v.take() {
                    chain.set(v);
                }
            }
            let frames = frames.min(buffer.len());
            let part = &mut buffer[..frames];
            match sound {
                Some(s) => part.copy_from_slice(&s[..frames]),
                None => part.fill([0.0; 2]),
            }
            if part.iter().any(|x| x[0] != 0.0 || x[1] != 0.0) {
                if quiet > 0 && ASLEEP.load(Acquire) > 0 {
                    WAKE.lock().unwrap().iter().for_each(|e| e.set());
                }
                quiet = 0;
                self.heard.store(true, Relaxed);
            } else {
                quiet = quiet.saturating_add(frames);
                if quiet > 3 * RATE as usize {
                    return true; // long silence costs nothing, and lets the outputs sleep
                }
            }
            chain.process(part);
            self.peak.fetch_max(chain.peak.to_bits(), Relaxed); // the bits of positive floats sort like the floats
            chain.peak = 0.0;
            self.ring.push(part);
            true
        })
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        self.shared.stop.set();
        self.thread.take().map(|t| t.join());
    }
}

struct BusShared {
    readers: Mutex<Vec<(u32, RingReader)>>,
    values: Mutex<Option<ChainValues>>,
    peak: AtomicU32,
    /// Frames from here to the ear, as far as Windows knows.
    lag: AtomicU32,
    failed: AtomicBool,
    stop: Event,
    wake: Arc<Event>,
}

struct Bus {
    shared: Arc<BusShared>,
    values: ChainValues,
    /// Which sources it plays, and how much later than it could.
    plays: HashMap<u32, usize>,
    thread: Option<JoinHandle<()>>,
}

impl Bus {
    fn new(id: &str, values: ChainValues) -> Result<Self> {
        let shared = Arc::new(BusShared {
            readers: Default::default(), values: Default::default(), peak: AtomicU32::new(0), lag: AtomicU32::new(0), failed: AtomicBool::new(false),
            stop: Event::new()?, wake: Arc::new(Event::new()?),
        });
        WAKE.lock().unwrap().push(shared.wake.clone());
        let (s, v, id) = (shared.clone(), values.clone(), HSTRING::from(id));
        let thread = std::thread::Builder::new().name("output".into()).spawn(move || {
            let _com = Com::new();
            if s.run(&id, v).is_err() {
                s.failed.store(true, Release);
            }
        });
        Ok(Self { shared, values, plays: HashMap::new(), thread: thread.ok() })
    }
}

impl BusShared {
    fn run(&self, id: &HSTRING, first: ChainValues) -> Result<()> {
        unsafe {
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let client: IAudioClient = all.GetDevice(id)?.Activate(CLSCTX_ALL, None)?;
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY | AUDCLNT_STREAMFLAGS_NOPERSIST,
                200_000,
                0,
                &format(),
                None,
            )?;
            let ready = Event::new()?;
            client.SetEventHandle(ready.0)?;
            let size = client.GetBufferSize()?;
            let render: IAudioRenderClient = client.GetService()?;
            self.lag.store(size + (client.GetStreamLatency().unwrap_or(0) * RATE as i64 / 10_000_000) as u32, Relaxed);
            let mut chain = Chain::new(RATE as f64, first, false);
            let mut quiet = 0;
            let _priority = Priority::new();
            client.Start()?;
            loop {
                match WaitForMultipleObjects(&[self.stop.0, ready.0], false, 2000) {
                    WAIT_OBJECT_0 => break,
                    WAIT_FAILED => return Err(Error::from_thread()),
                    _ => {}
                }
                let room = size - client.GetCurrentPadding()?;
                if room == 0 {
                    continue;
                }
                let data = render.GetBuffer(room)?;
                let out = std::slice::from_raw_parts_mut(data as *mut Frame, room as usize);
                out.fill([0.0; 2]);
                let mut any = false;
                for (_, r) in self.readers.lock().unwrap().iter_mut() {
                    any |= r.mix(out);
                }
                if let Some(v) = self.values.try_lock().ok().and_then(|mut v| v.take()) {
                    chain.set(v);
                }
                chain.process(out);
                self.peak.fetch_max(chain.peak.to_bits(), Relaxed);
                chain.peak = 0.0;
                render.ReleaseBuffer(room, 0)?;
                quiet = if any { 0 } else { quiet + room };
                if quiet > 3 * RATE {
                    // Nothing plays: let the device rest until something does.
                    client.Stop()?;
                    ASLEEP.fetch_add(1, AcqRel);
                    let ready = self.readers.lock().unwrap().iter().any(|r| r.1.ready());
                    let woken = if ready { WAIT_OBJECT_0 } else { WaitForMultipleObjects(&[self.stop.0, self.wake.0], false, INFINITE) };
                    ASLEEP.fetch_sub(1, AcqRel);
                    if !ready && woken == WAIT_OBJECT_0 {
                        break;
                    }
                    quiet = 0;
                    client.Start()?;
                }
            }
            client.Stop().ok();
            Ok(())
        }
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        self.shared.stop.set();
        self.thread.take().map(|t| t.join());
        WAKE.lock().unwrap().retain(|e| !Arc::ptr_eq(e, &self.shared.wake));
    }
}

/// One process, how it should sound and where.
#[derive(Clone, Debug, PartialEq)]
pub struct Want {
    pub pid: u32,
    pub values: ChainValues,
    pub outputs: Vec<String>,
}

#[derive(Default)]
pub struct Engine {
    sources: HashMap<u32, Source>,
    buses: HashMap<String, Bus>,
}

impl Engine {
    /// Changes the sound to match. `outputs` has the effects for everything on an output.
    pub fn apply(&mut self, wants: &[Want], outputs: &HashMap<String, ChainValues>) {
        self.sources.retain(|pid, _| wants.iter().any(|w| w.pid == *pid));
        self.buses.retain(|id, _| wants.iter().any(|w| w.outputs.contains(id)));
        for w in wants {
            match self.sources.get_mut(&w.pid) {
                Some(s) if s.values != w.values => {
                    s.values = w.values.clone();
                    *s.shared.values.lock().unwrap() = Some(w.values.clone());
                }
                Some(_) => {}
                None => {
                    if let Ok(s) = Source::new(w.pid, w.values.clone()) {
                        self.sources.insert(w.pid, s);
                    }
                }
            }
            for id in &w.outputs {
                let v = outputs.get(id).cloned().unwrap_or_default();
                if let Some(b) = self.buses.get_mut(id) {
                    if b.values != v {
                        b.values = v.clone();
                        *b.shared.values.lock().unwrap() = Some(v);
                    }
                } else if let Ok(b) = Bus::new(id, v) {
                    self.buses.insert(id.clone(), b);
                }
            }
        }
        self.connect(wants);
    }

    /// Gives each output a reader for every source it plays. On several outputs at once the quicker
    /// ones wait for the slowest.
    pub fn connect(&mut self, wants: &[Want]) {
        let lags: HashMap<String, usize> = self.buses.iter().map(|(id, b)| (id.clone(), b.shared.lag.load(Relaxed) as usize)).collect();
        for (id, bus) in &mut self.buses {
            let mut plays = HashMap::new();
            for w in wants.iter().filter(|w| w.outputs.contains(id)) {
                let slowest = w.outputs.iter().filter_map(|o| lags.get(o)).max().copied().unwrap_or(0);
                plays.insert(w.pid, slowest - lags[id].min(slowest));
            }
            if plays == bus.plays {
                continue;
            }
            let made: Vec<_> = plays
                .iter()
                .filter(|(pid, delay)| bus.plays.get(pid) != Some(delay))
                .filter_map(|(pid, delay)| Some((*pid, RingReader::new(self.sources.get(pid)?.shared.ring.clone(), QUEUE, *delay))))
                .collect();
            let mut readers = bus.shared.readers.lock().unwrap();
            readers.retain(|(pid, _)| plays.contains_key(pid) && !made.iter().any(|m| m.0 == *pid));
            readers.extend(made);
            drop(readers);
            bus.plays = plays;
        }
    }

    pub fn is_idle(&self) -> bool {
        self.sources.is_empty()
    }
    /// The loudest since it was last asked.
    pub fn peak(&self, pid: u32) -> Option<f32> {
        Some(f32::from_bits(self.sources.get(&pid)?.shared.peak.swap(0, Relaxed)))
    }
    pub fn heard(&self, pid: u32) -> bool {
        self.sources.get(&pid).is_some_and(|s| s.shared.heard.load(Relaxed))
    }
    /// Processes Windows wouldn't let it listen to.
    pub fn failed(&self) -> Vec<u32> {
        self.sources.iter().filter(|(_, s)| s.shared.failed.load(Acquire)).map(|(p, _)| *p).collect()
    }
    /// Lets go of outputs that broke, so the next `apply` opens them again.
    pub fn drop_broken(&mut self) -> bool {
        let n = self.buses.len();
        self.buses.retain(|_, b| !b.shared.failed.load(Acquire));
        n != self.buses.len()
    }
}

/// Records an output or one app to a WAV file.
pub struct Recorder {
    stop: Arc<Event>,
    pub started: std::time::Instant,
    pub path: std::path::PathBuf,
    thread: Option<JoinHandle<Result<()>>>,
}

pub enum What {
    Output(String),
    App(u32),
}

impl Recorder {
    pub fn start(what: What, path: std::path::PathBuf) -> Result<Self> {
        let stop = Arc::new(Event::new()?);
        let (s, p) = (stop.clone(), path.clone());
        let thread = std::thread::spawn(move || {
            let _com = Com::new();
            let client = match what {
                What::App(pid) => open_process(pid)?,
                What::Output(id) => unsafe {
                    let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
                    let c: IAudioClient = all.GetDevice(&HSTRING::from(id))?.Activate(CLSCTX_ALL, None)?;
                    let flags = AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
                    c.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 2_000_000, 0, &format(), None)?;
                    c
                },
            };
            record(&client, &s, &p)
        });
        Ok(Self { stop, started: std::time::Instant::now(), path, thread: Some(thread) })
    }

    pub fn is_over(&self) -> bool {
        self.thread.as_ref().is_none_or(|t| t.is_finished())
    }

    /// Returns whether there's a recording.
    pub fn finish(mut self) -> bool {
        self.stop.set();
        self.thread.take().and_then(|t| t.join().ok()).is_some_and(|r| r.is_ok())
    }
}

fn record(client: &IAudioClient, stop: &Event, path: &std::path::Path) -> Result<()> {
    use std::io::{Seek, SeekFrom, Write};
    let mut file = std::io::BufWriter::with_capacity(1 << 16, std::fs::File::create(path).map_err(Error::from)?);
    let header = |bytes: u32| {
        let mut h = b"RIFF".to_vec();
        h.extend((bytes + 36).to_le_bytes());
        h.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
        h.extend(RATE.to_le_bytes());
        h.extend((RATE * 4).to_le_bytes());
        h.extend(b"\x04\0\x10\0data");
        h.extend(bytes.to_le_bytes());
        h
    };
    file.write_all(&header(0)).map_err(Error::from)?;
    let (mut bytes, mut broken) = (0u32, None);
    let result = listen(client, stop, |sound, frames| {
        let r = match sound {
            Some(s) => s.iter().try_for_each(|x| {
                let v = x.map(|v| (v.clamp(-1.0, 1.0) * 32767.0) as i16);
                file.write_all(&[v[0].to_le_bytes(), v[1].to_le_bytes()].concat())
            }),
            None => file.write_all(&vec![0; frames * 4]),
        };
        bytes += frames as u32 * 4;
        if let Err(e) = r {
            broken = Some(e);
        }
        broken.is_none() && bytes < 0xF000_0000 // a WAV file can't be larger than 4 GB
    });
    // What was recorded until then is kept, also when the device went away.
    file.seek(SeekFrom::Start(0)).and_then(|_| file.write_all(&header(bytes))).and_then(|_| file.flush()).map_err(Error::from)?;
    if let Some(e) = broken {
        return Err(e.into());
    }
    // Without a single sound there's nothing worth keeping.
    if bytes > 0 { Ok(()) } else { result.and(Err(E_FAIL.into())) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plays a tone through a real output, as far as there is one. Sources can't listen without
    /// Windows, so the test puts the sound in their ring itself.
    #[test]
    fn plays_and_sleeps_and_wakes() {
        let _com = Com::new();
        let id = unsafe {
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
            let Ok(d) = all.GetDefaultAudioEndpoint(eRender, eConsole) else { return eprintln!("no output here, not tested") };
            super::super::audio::take(d.GetId().unwrap())
        };
        let mut e = Engine::default();
        let w = [Want { pid: std::process::id(), values: Default::default(), outputs: vec![id.clone()] }];
        e.apply(&w, &HashMap::new());
        let ring = e.sources[&w[0].pid].shared.ring.clone();
        let mut t = 0f32;
        let mut play = |ms: u32| {
            for _ in 0..ms / 10 {
                let part: Vec<Frame> = (0..480).map(|_| { t += 0.06; [t.sin() * 0.01; 2] }).collect();
                ring.push(&part);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        };
        let peak = |e: &Engine| f32::from_bits(e.buses[&id].shared.peak.swap(0, Relaxed));
        play(600);
        assert!(!e.buses[&id].shared.failed.load(Acquire), "the output didn't open");
        assert!(peak(&e) > 0.005, "nothing was played");
        std::thread::sleep(std::time::Duration::from_millis(4000));
        assert_eq!(ASLEEP.load(Acquire), 1, "it goes to sleep when nothing plays");
        peak(&e);
        e.buses[&id].shared.wake.set();
        play(600);
        assert!(peak(&e) > 0.005, "it didn't wake up");
        let t = std::time::Instant::now();
        e.apply(&[], &HashMap::new());
        assert!(e.buses.is_empty() && t.elapsed().as_millis() < 500);
    }

    /// From a microphone, as that's the same to the recorder and every system has it.
    #[test]
    fn records() {
        let _com = Com::new();
        let path = std::env::temp_dir().join("amplura-test.wav");
        let client: IAudioClient = unsafe {
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
            let Ok(d) = all.GetDefaultAudioEndpoint(eCapture, eConsole) else { return eprintln!("no microphone here, not tested") };
            let c: IAudioClient = d.Activate(CLSCTX_ALL, None).unwrap();
            c.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, 2_000_000, 0, &format(), None).unwrap();
            c
        };
        let stop = Arc::new(Event::new().unwrap());
        let s = stop.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(1000));
            s.set();
        });
        record(&client, &stop, &path).unwrap();
        let b = std::fs::read(&path).unwrap();
        assert_eq!((&b[..4], &b[36..40]), (&b"RIFF"[..], &b"data"[..]));
        let bytes = u32::from_le_bytes(b[40..44].try_into().unwrap()) as usize;
        assert_eq!(bytes, b.len() - 44);
        assert!(bytes > RATE as usize * 4 / 2 && bytes < RATE as usize * 4 * 2, "{bytes} bytes in a second");
        std::fs::remove_file(path).ok();
    }
}
