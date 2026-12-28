//! Everything that needs Windows.

mod app;
mod audio;
mod bt;
mod check;
mod engine;
mod gfx;
mod icons;
mod menus;
mod net;
mod updater;
mod view;
mod window;

use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;

pub fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let first = args.first().map(String::as_str);
    match first {
        Some("--guard") => return guard(args.get(1).and_then(|p| p.parse().ok()).unwrap_or(0)),
        Some("--tone") => return drop(check::tone(args.get(1).and_then(|s| s.parse().ok()).unwrap_or(4))),
        Some("--check") => {
            let (ok, text) = check::run(None);
            let icon = if ok { windows::Win32::UI::WindowsAndMessaging::MB_ICONINFORMATION } else { windows::Win32::UI::WindowsAndMessaging::MB_ICONWARNING };
            println!("{text}");
            unsafe { windows::Win32::UI::WindowsAndMessaging::MessageBoxW(None, &HSTRING::from(text), w!("Amplura"), icon) };
            return;
        }
        _ => {}
    }
    let demo = first == Some("--demo");
    let updated = first == Some("--updated");
    let link = args.iter().find(|a| a.starts_with("amplura:")).cloned();
    // One Amplura at a time; the second one only passes on what it was asked.
    let _one = unsafe { CreateMutexW(None, false, w!("Local\\Amplura")) };
    let exists = !demo && unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    // Opening another version's file means that one is wanted.
    let replaced = exists && args.is_empty() && window::replace_other();
    if exists && !replaced {
        window::tell_other(link.as_deref().unwrap_or(""));
        return;
    }
    unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED | windows::Win32::System::Com::COINIT_DISABLE_OLE1DDE).ok().ok() };
    if let Err(e) = window::run(link, demo, args.get(1).map(String::as_str), replaced || updated) {
        unsafe { windows::Win32::UI::WindowsAndMessaging::MessageBoxW(None, &HSTRING::from(format!("Amplura couldn't start: {e}")), w!("Amplura"), windows::Win32::UI::WindowsAndMessaging::MB_ICONERROR) };
    }
}

/// Runs only while Amplura plays an app itself. If Amplura crashes, this gives the app its output back.
fn guard(pid: u32) {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else { return };
        WaitForSingleObject(h, INFINITE);
        CloseHandle(h).ok();
    }
    let _com = engine::Com::new();
    if let Ok(a) = audio::Audio::new(audio::Target(0)) {
        app::recover(&a);
    }
}
