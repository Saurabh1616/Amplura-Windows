//! The app's own line icons, programs' icons, and the one in the notification area.

use std::ffi::c_void;
use windows::core::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[rustfmt::skip]
pub fn path(name: &str) -> &'static str {
    match name {
        "speaker" => "M 4 9 L 7 9 L 12 5 L 12 19 L 7 15 L 4 15 Z M 15.5 9 A 4.5 1 15.5 15 M 18.5 6.5 A 8 1 18.5 17.5",
        "mute" => "M 4 9 L 7 9 L 12 5 L 12 19 L 7 15 L 4 15 Z M 16 9.5 L 21 14.5 M 21 9.5 L 16 14.5",
        "speakers" => "M 7 3 L 17 3 L 17 21 L 7 21 Z O 12 14.5 3.2 O 12 7 1",
        "headphones" => "M 4 17 L 4 12 A 8 1 20 12 L 20 17 M 4 14 L 7 14 L 7 20 L 5 20 L 4 19 Z M 20 14 L 17 14 L 17 20 L 19 20 L 20 19 Z",
        "earbuds" => "M 9.5 11 L 9.5 19.5 M 6.5 11.5 L 6.5 19.5 L 9.5 19.5 O 7 8 3.4 M 14.5 11 L 14.5 19.5 M 17.5 11.5 L 17.5 19.5 L 14.5 19.5 O 17 8 3.4",
        "bud" => "O 11 8 3.6 M 13.8 10.5 L 13.8 20 L 10.6 20 L 10.6 11.6",
        "case" => "M 7 4 L 17 4 A 3 1 20 7 L 20 17 A 3 1 17 20 L 7 20 A 3 1 4 17 L 4 7 A 3 1 7 4 M 4 10 L 20 10 M 11 14 L 13 14",
        "monitor" => "M 3 4 L 21 4 L 21 16 L 3 16 Z M 8 20 L 16 20 M 12 16 L 12 20",
        "virtual" => "M 4 12 L 8 12 L 8 7 L 16 7 L 16 17 L 20 17 M 8 12 L 8 17 L 12 17",
        "group" => "M 12 3 L 21 8 L 12 13 L 3 8 Z M 3 12 L 12 17 L 21 12 M 3 16 L 12 21 L 21 16",
        "mic" => "M 9 6 A 3 1 15 6 L 15 11 A 3 1 9 11 Z M 5.5 11 A 6.5 0 18.5 11 M 12 17.5 L 12 21 M 9 21 L 15 21",
        "bell" => "M 6 16 L 6 11 A 6 1 18 11 L 18 16 L 20 18 L 4 18 Z M 10 21 L 14 21",
        "apps" => "M 4 4 L 10 4 L 10 10 L 4 10 Z M 14 4 L 20 4 L 20 10 L 14 10 Z M 4 14 L 10 14 L 10 20 L 4 20 Z M 14 14 L 20 14 L 20 20 L 14 20 Z",
        "app" => "M 4 5 L 20 5 L 20 19 L 4 19 Z M 4 9 L 20 9",
        "boost" => "M 6 12 L 12 6 L 18 12 M 6 18 L 12 12 L 18 18",
        "right" => "M 9 6 L 15 12 L 9 18",
        "down" => "M 6 9 L 12 15 L 18 9",
        "updown" => "M 7 10 L 12 5 L 17 10 M 7 14 L 12 19 L 17 14",
        "follow" => "M 5 6 L 5 13 L 19 13 M 14 8 L 19 13 L 14 18",
        "grow" => "M 3 12 L 21 12 M 7 8 L 3 12 L 7 16 M 17 8 L 21 12 L 17 16",
        "shrink" => "M 2 12 L 9 12 M 6 9 L 9 12 L 6 15 M 22 12 L 15 12 M 18 9 L 15 12 L 18 15 M 12 5 L 12 19",
        "min" => "M 6 12 L 18 12",
        "more" => "O 5 12 0.8 O 12 12 0.8 O 19 12 0.8",
        "pin" => "M 9 4 L 15 4 L 14 11 L 18 14 L 6 14 L 10 11 Z M 12 14 L 12 21",
        "sliders" => "M 6 4 L 6 20 M 12 4 L 12 20 M 18 4 L 18 20 O 6 9 2 O 12 15 2 O 18 8 2",
        "cube" => "M 12 3 L 20 7.5 L 20 16.5 L 12 21 L 4 16.5 L 4 7.5 Z M 4 7.5 L 12 12 L 20 7.5 M 12 12 L 12 21",
        "person" => "O 10 8 3.5 M 3.5 20 A 6.5 1 16.5 20 M 17 6 A 5 1 17 12",
        "record" => "O 12 12 8 O 12 12 3 O 12 12 1.5",
        "stop" => "M 7 7 L 17 7 L 17 17 L 7 17 Z",
        "x" => "M 7 7 L 17 17 M 17 7 L 7 17",
        "plus" => "M 12 5 L 12 19 M 5 12 L 19 12",
        "timer" => "O 12 13 7.5 M 12 13 L 9 9 M 10 3 L 14 3",
        "gear" => "O 12 12 3.2 O 12 12 7 M 12 2.5 L 12 5 M 12 19 L 12 21.5 M 2.5 12 L 5 12 M 19 12 L 21.5 12 M 5.3 5.3 L 7 7 M 17 17 L 18.7 18.7 M 5.3 18.7 L 7 17 M 17 7 L 18.7 5.3",
        "off" => "O 12 12 8 M 6.5 6.5 L 17.5 17.5",
        "ear" => "M 7 10 A 5.5 1 17.5 10 C 17.5 14 13.5 14.5 13.5 18 A 3 1 8.5 19 M 10 10.5 A 2.3 1 14.5 10.5 C 14.5 12.5 12 12.5 12 14.5",
        "anc" => "M 4 10 L 4 14 M 8 7 L 8 17 M 12 4 L 12 20 M 16 7 L 16 17 M 20 10 L 20 14 M 4 4 L 20 20",
        "game" => "M 7 8 L 17 8 A 5 1 21 15 A 2.5 1 17 17 L 15 15 L 9 15 L 7 17 A 2.5 1 3 15 A 5 1 7 8 M 8.5 10 L 8.5 13 M 7 11.5 L 10 11.5 O 15.5 11.5 0.8",
        "pause" => "M 4 6 L 13 12 L 4 18 Z M 17 6 L 17 18 M 21 6 L 21 18",
        "find" => "O 12 12 2 M 8 8 A 5.6 0 8 16 M 16 8 A 5.6 1 16 16 M 5 5 A 10 0 5 19 M 19 5 A 10 1 19 19",
        "hand" => "M 9 12 L 9 5 A 1.5 1 12 5 L 12 10 L 17 11.5 A 2 1 18.5 14 L 17 20 L 10 20 L 6 14.5 A 1.4 1 9 13",
        "phone" => "M 8 3 L 17 3 L 17 21 L 8 21 L 8 16 M 8 8 L 8 3 M 3 12 L 12 12 M 9 9 L 12 12 L 9 15",
        "bass" => "M 6 3 L 18 3 L 18 21 L 6 21 Z O 12 14 3.5 O 12 7 1.2",
        "voice" => "M 4 5 L 20 5 L 20 16 L 11 16 L 7 20 L 7 16 L 4 16 Z M 8 9 L 16 9 M 8 12 L 13 12",
        "two" => "M 3 5 L 15 5 L 15 14 L 3 14 Z M 2 17 L 13 17 M 17 9 L 22 9 L 22 20 L 17 20 Z",
        "star" => "M 12 3 L 14.6 9 L 21 9.6 L 16.2 14 L 17.6 20.4 L 12 17 L 6.4 20.4 L 7.8 14 L 3 9.6 L 9.4 9 Z",
        "config" => "M 3 4 L 11 4 L 11 11 L 3 11 Z M 14 4 L 21 4 L 21 11 L 14 11 Z M 3 17 L 21 17 O 9 17 2",
        "list" => "O 5 6 1.5 M 10 6 L 20 6 O 5 12 1.5 M 10 12 L 20 12 O 5 18 1.5 M 10 18 L 20 18",
        "back" => "M 15 6 L 9 12 L 15 18",
        "up" => "M 6 15 L 12 9 L 18 15",
        "warn" => "M 12 4 L 21 19 L 3 19 Z M 12 10 L 12 14 M 12 16.5 L 12 16.6",
        "search" => "O 11 11 6 M 15.5 15.5 L 20 20",
        "pencil" => "M 5 19 L 6 15 L 16 5 L 19 8 L 9 18 Z",
        _ => "O 12 12 4",
    }
}

/// A program's icon, 48 pixels wide, as BGRA with the colours multiplied by their opacity.
pub fn program(path: &str) -> Option<(u32, Vec<u8>)> {
    unsafe {
        let mut info = SHFILEINFOW::default();
        SHGetFileInfoW(&HSTRING::from(path), FILE_ATTRIBUTE_NORMAL, Some(&mut info), size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LARGEICON);
        if info.hIcon.is_invalid() {
            return None;
        }
        const N: i32 = 48;
        let screen = CreateCompatibleDC(None);
        let head = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: N, biHeight: -N, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bitmap = CreateDIBSection(Some(screen), &head, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        let old = SelectObject(screen, bitmap.into());
        DrawIconEx(screen, 0, 0, info.hIcon, N, N, 0, None, DI_NORMAL).ok();
        let _ = GdiFlush();
        let mut data = std::slice::from_raw_parts(bits as *const u8, (N * N * 4) as usize).to_vec();
        SelectObject(screen, old);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(screen);
        DestroyIcon(info.hIcon).ok();
        // Old icons have no opacity at all: then everything that's drawn is solid.
        if data.chunks_exact(4).all(|p| p[3] == 0) {
            data.chunks_exact_mut(4).filter(|p| p[..3] != [0; 3]).for_each(|p| p[3] = 255);
        }
        Some((N as u32, data))
    }
}

/// The bars of the A, or the earbuds' battery as a ring around them.
pub fn tray(size: i32, dark: bool, battery: Option<u8>, muted: bool) -> Option<HICON> {
    let ink: [f32; 3] = if dark { [1.0; 3] } else { [0.08; 3] };
    let n = size as usize;
    let k = size as f32 / 32.0;
    // x, top and bottom of each bar on a grid of 32
    let bars: &[(f32, f32, f32)] = if battery.is_some() {
        &[(10.0, 17.0, 21.0), (13.0, 13.0, 21.0), (16.0, 9.5, 17.0), (19.0, 13.0, 21.0), (22.0, 17.0, 21.0)]
    } else {
        &[(4.0, 20.0, 27.0), (10.0, 13.0, 27.0), (16.0, 5.0, 19.0), (22.0, 13.0, 27.0), (28.0, 20.0, 27.0)]
    };
    let half = if battery.is_some() { 1.0 } else { 2.0 };
    let mut data = vec![0u8; n * n * 4];
    for y in 0..n {
        for x in 0..n {
            let (px, py) = ((x as f32 + 0.5) / k, (y as f32 + 0.5) / k);
            let mut a = 0f32;
            for (bx, top, bottom) in bars {
                let d = ((px - bx).powi(2) + (py - py.clamp(top + half, bottom - half)).powi(2)).sqrt() - half;
                a = a.max((0.5 - d * k).clamp(0.0, 1.0));
            }
            let mut c = ink;
            if let Some(b) = battery {
                let (dx, dy) = (px - 16.0, py - 16.0);
                let on_ring = (0.5 - (((dx * dx + dy * dy).sqrt() - 13.5).abs() - 1.6) * k).clamp(0.0, 1.0);
                let turn = (dx.atan2(-dy) / std::f32::consts::TAU).rem_euclid(1.0);
                let lit = turn <= b as f32 / 100.0;
                if on_ring > 0.0 {
                    a = a.max(on_ring * if lit { 1.0 } else { 0.28 });
                    if lit && b <= 20 {
                        c = [1.0, 0.35, 0.32];
                    }
                }
            }
            if muted {
                let d = ((px - py).abs() / 1.414 - 1.6) * k;
                if (4.0..28.0).contains(&px) {
                    a = a.max((0.5 - d).clamp(0.0, 1.0));
                }
            }
            let i = (y * n + x) * 4;
            for j in 0..3 {
                data[i + j] = (c[2 - j] * 255.0) as u8;
            }
            data[i + 3] = (a * 255.0) as u8;
        }
    }
    unsafe {
        let head = BITMAPV5HEADER {
            bV5Size: size_of::<BITMAPV5HEADER>() as u32, bV5Width: size, bV5Height: -size, bV5Planes: 1, bV5BitCount: 32, bV5Compression: BI_BITFIELDS,
            bV5RedMask: 0xFF0000, bV5GreenMask: 0xFF00, bV5BlueMask: 0xFF, bV5AlphaMask: 0xFF000000, ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let color = CreateDIBSection(None, &head as *const _ as *const BITMAPINFO, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        std::ptr::copy_nonoverlapping(data.as_ptr(), bits as *mut u8, data.len());
        let mask = CreateBitmap(size, size, 1, 1, None);
        let icon = CreateIconIndirect(&ICONINFO { fIcon: true.into(), xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color }).ok();
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        icon
    }
}
