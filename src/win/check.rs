//! Finds out whether effects work on this PC, which depends on how Windows treats a muted output. A
//! second Amplura plays a very quiet tone, is sent to the spare output, and this one listens for it.

use super::audio::*;
use super::engine::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

/// Whether they do, and a sentence about it. Not from the thread with the window.
pub fn run(spare: Option<&str>) -> (bool, String) {
    let _com = Com::new();
    let Ok(a) = Audio::new(Target(0)) else { return (false, "Windows Audio isn\u{2019}t running".into()) };
    if !a.can_route() {
        return (false, "This Windows can\u{2019}t send apps to another output".into());
    }
    let out = a.default(false);
    let devices = a.devices(false);
    let free = |id: &str| Some(id) != out.as_deref();
    let spare = spare.map(String::from).or(devices.iter().filter(|d| free(&d.id)).min_by_key(|d| (d.look != Look::Virtual, d.bluetooth)).map(|d| d.id.clone()));
    let Some(d) = devices.iter().find(|d| Some(&d.id) == spare.as_ref()) else { return (false, "There\u{2019}s no second output for effects".into()) };
    let Some(mut tone) = std::env::current_exe().ok().and_then(|e| std::process::Command::new(e).arg("--tone").spawn().ok()) else { return (false, "The check couldn\u{2019}t start".into()) };
    let pid = tone.id();
    let muted = d.look != Look::Virtual && !d.muted;
    if muted {
        a.set_mute(&d.id, true);
    }
    a.set_route(pid, Some(&d.id));
    let mut peak = 0f32;
    let mut landed = false;
    let opened = open_process(pid);
    if let (Ok(c), Ok(stop)) = (&opened, Event::new()) {
        let begin = std::time::Instant::now();
        let _ = listen(c, &stop, |s, _| {
            peak = s.unwrap_or_default().iter().fold(peak, |p, x| p.max(x[0].abs()));
            let t = begin.elapsed().as_secs_f32();
            if t > 2.0 && !landed {
                landed = a.sessions(&devices, false).iter().any(|s| s.pid == pid && s.active && s.device == d.id);
            }
            t < 3.0
        });
    }
    tone.kill().ok();
    tone.wait().ok();
    if muted {
        a.set_mute(&d.id, false);
    }
    match (opened.is_ok(), landed, peak > 0.001) {
        (false, ..) => (false, "Windows doesn\u{2019}t let Amplura listen to an app (it needs version 2004 or later)".into()),
        (_, false, _) => (false, format!("The test sound didn\u{2019}t move to {}", d.name)),
        (_, _, false) => (false, format!("{} is silent when it\u{2019}s muted: pick another spare output", d.name)),
        _ => (true, format!("Effects work, with {} as the spare output", d.name)),
    }
}

/// What the second one does: a second of nothing, to be sent elsewhere, then a tone at -46 dB.
pub fn tone(seconds: u32) -> windows::core::Result<()> {
    let _com = Com::new();
    std::thread::sleep(std::time::Duration::from_millis(1000));
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let c: IAudioClient = all.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)?;
        c.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY | AUDCLNT_STREAMFLAGS_NOPERSIST, 1_000_000, 0, &format(), None)?;
        let r: IAudioRenderClient = c.GetService()?;
        let size = c.GetBufferSize()?;
        c.Start()?;
        let mut t = 0u32;
        for _ in 0..seconds * 50 {
            let n = size - c.GetCurrentPadding()?;
            let out = std::slice::from_raw_parts_mut(r.GetBuffer(n)? as *mut [f32; 2], n as usize);
            for x in out {
                *x = [(t as f32 * 440.0 * std::f32::consts::TAU / RATE as f32).sin() * 0.005; 2];
                t = (t + 1) % (RATE * 11);
            }
            r.ReleaseBuffer(n, 0)?;
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
    Ok(())
}
