//! Small standalone helper executable that safely replaces `Amplura.exe` after it exits.
//! Always verifies SHA-256 before and after swapping, and rolls back on any failure.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use amplura::update::verify_sha256;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

struct Args {
    pid: u32,
    target: PathBuf,
    new_file: PathBuf,
    sha256: String,
    relaunch: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut args = std::env::args().skip(1);
    let (mut pid, mut target, mut new_file, mut sha256, mut relaunch) = (None, None, None, None, false);
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--pid" => pid = args.next().and_then(|v| v.parse().ok()),
            "--target" => target = args.next().map(PathBuf::from),
            "--new" => new_file = args.next().map(PathBuf::from),
            "--sha256" => sha256 = args.next(),
            "--relaunch" => relaunch = true,
            other => return Err(format!("Unknown argument: {other}")),
        }
    }
    Ok(Args {
        pid: pid.ok_or("Missing --pid")?,
        target: target.ok_or("Missing --target")?,
        new_file: new_file.ok_or("Missing --new")?,
        sha256: sha256.ok_or("Missing --sha256")?,
        relaunch,
    })
}

fn log(msg: &str) {
    let dir = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("Amplura");
    let _ = fs::create_dir_all(&dir);
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(dir.join("update.log")) {
        let _ = writeln!(f, "{msg}");
    }
}

#[cfg(windows)]
fn wait_for_pid(pid: u32, timeout_ms: u32) -> bool {
    use windows::Win32::Foundation::*;
    use windows::Win32::System::Threading::*;
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else {
            return true; // already exited
        };
        let r = WaitForSingleObject(h, timeout_ms);
        let _ = CloseHandle(h);
        r == WAIT_OBJECT_0
    }
}

#[cfg(not(windows))]
fn wait_for_pid(_pid: u32, _timeout_ms: u32) -> bool {
    true
}

#[cfg(windows)]
fn notify_error(msg: &str) {
    use windows::core::*;
    use windows::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        MessageBoxW(None, &HSTRING::from(msg), w!("Amplura Update"), MB_ICONERROR | MB_OK);
    }
}

#[cfg(not(windows))]
fn notify_error(msg: &str) {
    eprintln!("{msg}");
}

fn verify_file(path: &Path, expected_hex: &str) -> Result<(), String> {
    let bytes = fs::read(path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    if !verify_sha256(&bytes, expected_hex) {
        return Err(format!("SHA-256 verification failed for {}", path.display()));
    }
    Ok(())
}

fn backup_path(target: &Path) -> PathBuf {
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(".bak");
    target.with_file_name(name)
}

fn retry_until(timeout: Duration, mut op: impl FnMut() -> std::io::Result<()>) -> std::io::Result<()> {
    let deadline = Instant::now() + timeout;
    loop {
        match op() {
            Ok(()) => return Ok(()),
            Err(e) if Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(200));
                let _ = e;
            }
            Err(e) => return Err(e),
        }
    }
}

fn relaunch(target: &Path, updated: bool) {
    let mut cmd = Command::new(target);
    if updated {
        cmd.arg("--updated");
    }
    let _ = cmd.spawn();
}

fn install(args: &Args) -> Result<(), String> {
    // 1. Verify downloaded file before stopping/replacing anything.
    verify_file(&args.new_file, &args.sha256)?;

    // 2. Wait for the old process to exit cleanly.
    if !wait_for_pid(args.pid, 30_000) {
        return Err("Amplura did not exit in time; update aborted safely.".into());
    }

    let backup = backup_path(&args.target);
    let _ = fs::remove_file(&backup);

    // 3. Move running executable aside as backup (works atomically on the same volume).
    let moved_backup = if args.target.exists() {
        retry_until(Duration::from_secs(6), || fs::rename(&args.target, &backup))
            .map_err(|e| format!("Could not back up existing executable: {e}"))?;
        true
    } else {
        false
    };

    // 4. Copy the verified new executable into place (safe even across different drives) and re-verify.
    let copy_result = fs::copy(&args.new_file, &args.target)
        .map_err(|e| format!("Could not copy new executable into place: {e}"))
        .and_then(|_| verify_file(&args.target, &args.sha256));

    if let Err(err) = copy_result {
        log(&format!("Update failed, attempting rollback: {err}"));
        let _ = fs::remove_file(&args.target);
        if moved_backup {
            match retry_until(Duration::from_secs(4), || fs::rename(&backup, &args.target)) {
                Ok(()) => {
                    log("Rollback succeeded; previous executable restored.");
                    if args.relaunch {
                        relaunch(&args.target, false);
                    }
                    return Err(format!("{err}\n\nYour previous version was restored."));
                }
                Err(rb_err) => {
                    log(&format!("CRITICAL: rollback failed: {rb_err}"));
                    return Err(format!(
                        "{err}\n\nRollback failed: {rb_err}\nBackup kept at: {}",
                        backup.display()
                    ));
                }
            }
        }
        return Err(err);
    }

    // 5. Cleanup temporary files only after the new target passed verification.
    let _ = fs::remove_file(&backup);
    let _ = fs::remove_file(&args.new_file);
    log(&format!("Update installed and verified: {}", args.target.display()));

    if args.relaunch {
        relaunch(&args.target, true);
    }
    Ok(())
}

fn main() {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            log(&format!("Invalid updater invocation: {e}"));
            notify_error(&format!("Amplura update failed to start: {e}"));
            std::process::exit(1);
        }
    };

    if let Err(e) = install(&args) {
        log(&format!("Updater error: {e}"));
        notify_error(&format!("Amplura could not be updated.\n\n{e}"));
        std::process::exit(1);
    }
}
