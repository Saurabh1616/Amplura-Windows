<p align="center"><img src="docs/images/icon.png" width="112" alt="Amplura icon: sound bars that form the letter A"></p>

<h1 align="center">Amplura for Windows</h1>

<p align="center"><b>A volume, output and effects for each app, and control of your earbuds.</b><br>
From one icon in the notification area. Free and open source.</p>

<p align="center">
<img src="https://img.shields.io/badge/Windows-10%202004%2B%20%C2%B7%2011-5b4bf0" alt="Windows 10 version 2004 or later, and Windows 11">
<img src="https://img.shields.io/badge/Rust-one%201.5%20MB%20exe-5b4bf0" alt="Written in Rust, one exe of 1.5 MB">
<a href="https://github.com/Saurabh1616/Amplura-Windows/releases/latest"><img src="https://img.shields.io/github/v/release/Saurabh1616/Amplura-Windows?color=5b4bf0" alt="Latest release"></a>
<a href="https://github.com/Saurabh1616/Amplura-Windows/releases"><img src="https://img.shields.io/github/downloads/Saurabh1616/Amplura-Windows/total?color=5b4bf0" alt="Total downloads"></a>
<a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-5b4bf0" alt="MIT licence"></a>
<a href="#support-development"><img src="https://img.shields.io/badge/Sponsor-UPI%20%7C%20PayPal%20%7C%20GitHub-ea4aaa?logo=githubsponsors&logoColor=white" alt="Sponsor via UPI, PayPal, or GitHub Sponsors"></a>
</p>

<p align="center">
<a href="https://saurabh1616.github.io/Amplura-Windows/"><b>Website &amp; Demo</b></a> ·
<a href="https://github.com/Saurabh1616/Amplura-Windows/releases/latest/download/Amplura-x64.exe"><b>Download x64</b></a> ·
<a href="https://github.com/Saurabh1616/Amplura-Windows/releases/latest/download/Amplura-arm64.exe"><b>Download ARM64</b></a> ·
<a href="#install">Install</a> · <a href="#what-it-does">Features</a> · <a href="#effects-need-a-spare-output">Effects</a> ·
<a href="#earbuds">Earbuds</a> · <a href="#build-it">Build</a> · <a href="#support-development">Sponsor</a> · <a href="#credits">Credits</a>
</p>

<p align="center">
  <a href="https://saurabh1616.github.io/Amplura-Windows/#demo">
    <img src="docs/assets/01-amplura-hero.png" width="840" alt="Amplura for Windows overview — click to watch the demo video">
  </a>
</p>

<p align="center"><sub>▶ <a href="https://saurabh1616.github.io/Amplura-Windows/#demo"><b>Watch the demo video</b></a> · or open <a href="docs/assets/amplura-windows-demo.mp4">amplura-windows-demo.mp4</a></sub></p>

This is an unofficial port of [Amplura for Mac](https://github.com/amarsakore/Amplura) by
[amarsakore](https://github.com/amarsakore), written anew in Rust on Windows' own interfaces. There's no installer, driver or
runtime.

> [!IMPORTANT]
> Tested on multiple real Windows PCs and with real earbuds — everything works smoothly so far. Start with *Settings › Advanced › Check effects on this PC*, and please open an issue if you hit a quirk on a specific PC or earbud model.

## Install

Visit the [Amplura download page](https://saurabh1616.github.io/Amplura-Windows/) or grab the latest exe directly:

- **Intel / AMD (most PCs):** [Amplura-x64.exe](https://github.com/Saurabh1616/Amplura-Windows/releases/latest/download/Amplura-x64.exe)
- **Windows on ARM (Snapdragon):** [Amplura-arm64.exe](https://github.com/Saurabh1616/Amplura-Windows/releases/latest/download/Amplura-arm64.exe)
- Or browse [all releases](../../releases) / [Actions](../../actions) (signed in to GitHub), or [build it yourself](#build-it).

1. Put the exe where it can stay, such as a folder of its own, and open it. It isn't signed, so Windows may warn you: choose
   *More info › Run anyway*.
2. The panel opens the first time. After that, click the icon by the clock; it may be behind the **^** arrow.
3. To start it with Windows, switch on *••• › Settings › General › Open at startup*.

To update, use *Settings › Advanced › Updates* (checks GitHub Releases, verifies `SHA256SUMS.txt`, and uses the small `amplura-updater` helper to safely swap and roll back if needed), or open the new exe manually—it takes over from the one that's running, with all your settings.

## What it does

- **Mixer:** volume, mute and output of each app, output groups, the microphone, Windows' own sounds, level meters
- **Effects** for one app or everything: Boost, Extra loud up to 4×, a 10-band equalizer with 23 presets (Flat plus 22 others) and your own, 3D
  Sound, even volume, stereo width, mono, balance, crossfeed, headphone corrections from AutoEq, and full sound at low volume
- **Earbuds:** noise control, battery, equalizer, gestures, switches, find and fit check, as far as the model has them
- **Automation:** quick configs that can start with an output or an app, shortcuts in every app, a preferred order of
  outputs, mute for a while, quieter during calls, and `amplura://` links
- **Recording** of an output or one app to *Music\Amplura*

Click the icon for the panel, right-click it for the menu, and middle-click it to mute. The panel's **–** button puts it away,
and the icon brings it back as you left it.

| Dark panel | Light panel |
|:---:|:---:|
| <img src="docs/assets/04-amplura-native-panel.png" width="380" alt="The full panel in dark mode"> | <img src="docs/images/light.png" width="380" alt="The full panel in light mode"> |
| **Compact panel** | **Outputs &amp; groups** |
| <img src="docs/images/small.png" width="230" alt="The small panel"> | <img src="docs/images/settings.png" width="380" alt="Settings for outputs, the spare output and groups"> |

## Effects need a spare output

Windows has no way to change an app's sound on its way to the speakers without a driver. So when an app has effects, Amplura:

1. sends the app to an output nobody listens to, and mutes that output
2. picks up the app's sound there
3. works on it and plays the result where you want it

So a PC needs a **second output** for effects and groups. With headphones or earbuds connected, the PC's speakers do; a monitor
or a free virtual output such as [VB-CABLE](https://vb-audio.com/Cable/) does too. *Settings › Outputs* shows which one is
used. Volume, mute and choosing outputs work without it: Windows does those itself.

Effects delay the sound a little, which you may notice in games. Apps that choose their output themselves don't move, and
sound that's protected against copying can't be picked up.

If Amplura crashes, a small second process gives the apps their outputs back. It only runs while an app has effects.

<p align="center"><img src="docs/assets/02-amplura-effects-eq.png" width="840" alt="Per-app audio effects and 10-band equalizer with 23 presets and AutoEq"></p>
<p align="center"><sub>Per-app effects, Extra loud up to 4×, 10-band EQ with 23 presets, and AutoEq headphone corrections.</sub></p>

## Earbuds

| Brand | Control |
|---|---|
| OnePlus, Oppo, Realme, Dizo | Full |
| Samsung Galaxy Buds | Full |
| Sony | Full |
| Nothing, CMF | Full |
| All others | Battery, connect and disconnect |

"Full" means what the Mac app's driver does for that model, except for the gaps below.

<p align="center"><img src="docs/assets/03-amplura-earbuds-automation.png" width="840" alt="Earbuds settings, output priority and groups, global shortcuts, and compact mode"></p>
<p align="center"><sub>Earbud gestures and ANC, output priority &amp; groups, global shortcuts, and compact tray mode.</sub></p>

## Not in the Windows version yet

- The other brands of the Mac app, such as AirPods, Soundcore, Huawei, Xiaomi, Bose, Jabra and JBL. For AirPods, Windows
  would need a driver.
- Slide gestures, and moving the earbuds to the phone automatically
- Audio Units, which are a Mac format
- Screen readers. The panel can be used with the keyboard (Tab, arrows, Enter), but doesn't describe itself.

## Links

`amplura://panel`, `amplura://mute`, `amplura://mute/Spotify`, `amplura://volume/50`, `amplura://volume/Spotify/50`,
`amplura://output/Speakers`, `amplura://config/Movie%20night`

## If something's wrong

| | |
|---|---|
| Effects do nothing | Run *Settings › Advanced › Check effects on this PC*. If it fails, choose another output under *Settings › Outputs › Spare output* |
| An app says "Restart it to hear its effects" | It holds on to its output. Close it and open it again |
| An app is silent, or plays on the wrong output | *Settings › Advanced › Reset every app and output*. Without Amplura: Windows' *Settings › System › Sound › Volume mixer › Reset*, and check that your speakers aren't muted |
| The earbuds' controls are missing | Close the maker's app on your phone, then *Settings › Earbuds › Reconnect* |

## Light on your PC

- Plain volumes, mutes and outputs are Windows' own. Apps without effects aren't processed at all.
- Nothing is drawn unless something changed, and the panel's graphics memory is given back when it closes.
- With the panel closed and no effects on, it used no measurable processor time over 8 seconds and about 12 MB of private
  memory. That was measured in Wine, not on Windows.

## Build it

With [Rust](https://rustup.rs) on Windows:

```
cargo build --release
```

On Linux or a Mac, with mingw-w64 installed, add `--target x86_64-pc-windows-gnu`.

| Command | |
|---|---|
| `cargo test` | On any system: the sound, the settings and the earbud protocols. On Windows also the mixer |
| `Amplura.exe --demo` | The panel with made-up devices. Add `small`, `effects`, `bands`, or a settings tab such as `outputs` |
| `Amplura.exe --check` | Whether effects work on this PC |

Every push is built and tested on Windows by [GitHub Actions](.github/workflows/build.yml), for Intel, AMD and ARM. A tag such
as `v0.1.0` also publishes a release.

## Tested

| | |
|---|---|
| 35 tests on any system | Sound processing, 3D Sound, settings, links, AutoEq files, and each earbud driver, also with garbage as input |
| 18 tests on Windows | Which app plays where, with a made-up PC: effects, groups, calls, timed mutes, quick configs, quitting, and a crash. Also the output engine and the recorder |
| By hand, in Wine | The panel with simulated devices: clicks, sliders, menus, typing, keyboard, light and dark |
| On real PCs &amp; earbuds | Tested by the author and friends across multiple Windows PCs and with real earbuds: panel, tray icon, mixer, effects check, and earbud controls working smoothly |

## How it's made

| File | |
|---|---|
| `src/dsp.rs`, `src/spatial.rs` | The sound processing |
| `src/settings.rs` | What's saved, and how it becomes numbers for the sound |
| `src/buds/` | The earbuds' protocols. `catalog.rs` comes from the Mac app: `tools/generate_catalog.py` |
| `src/win/audio.rs` | Outputs, volumes and routes in Windows |
| `src/win/engine.rs` | Picks up apps, works on them, plays them |
| `src/win/app.rs` | Decides what plays where. `plan()` is the heart of it |
| [`docs/PROTOCOLS.md`](docs/PROTOCOLS.md) | The earbuds' protocols, from the Mac app |
| `src/win/bt.rs` | Bluetooth |
| `src/win/view.rs`, `gfx.rs`, `menus.rs`, `window.rs` | The panel, drawn with Direct2D |
| `src/update.rs`, `src/win/updater.rs`, `src/bin/updater.rs` | Update checking, SHA-256 verification, rollback-safe helper exe, and opt-in telemetry |
| `dashboard/index.html`, `telemetry/` | Standalone admin analytics dashboard and optional Cloudflare Worker + D1 telemetry backend |

Two interfaces of Windows that Amplura uses aren't documented: the ones that set the PC's output and an app's output, as
Windows' Settings do. If Microsoft changes them, choosing outputs stops working until Amplura is adapted.

## Privacy and removal

- **No account or personal data:** Amplura never collects names, emails, IP addresses, audio data, device names or file paths.
- **Update checks (on by default, toggleable):** Queries the public GitHub Releases API to notify you of new versions, even when telemetry is off. Updates are verified with SHA-256 (`SHA256SUMS.txt`) and never replace the running app without your click.
- **Anonymous usage stats (off by default, strictly opt-in):** Under *Settings › Advanced › Privacy*, you may opt in to sending a random UUID v4 install ID, app version, CPU architecture (`x64`/`arm64`) and Windows major version (`win10`/`win11`) once a day. Turning it off immediately deletes the ID from your settings.
- **Headphone corrections:** Only contacts GitHub when you search for a headphone model in AutoEq.

Settings are in `%APPDATA%\Amplura`. To remove Amplura, choose *Settings › Advanced › Reset*, switch off *Open at startup*,
quit it, and delete the exe and that folder. Links leave the registry key `HKEY_CURRENT_USER\Software\Classes\amplura`.

## Support development

Amplura for Windows is free and open source. If you find it useful, you can support ongoing development directly:

- **UPI (India · 0% fee):** `dinosaur08@slc` — or scan the QR below (also on the [support section](https://saurabh1616.github.io/Amplura-Windows/#support) with one-tap copy and mobile app link)
- **PayPal (International):** [Support via PayPal](https://www.paypal.com/ncp/payment/PFAQUDGC3TBXA)
- **GitHub:** use the **Sponsor** button at the top of this repository

<p align="center"><img src="docs/images/upi-qr.png" width="160" alt="UPI QR code for dinosaur08@slc"></p>

## Credits

- [Amplura for Mac](https://github.com/amarsakore/Amplura) by [amarsakore](https://github.com/amarsakore): the idea, design, icon,
  sound processing and earbud protocols. If you like this app, that's the project to [support](https://buymeacoffee.com/amarsakore).
- [AutoEq](https://github.com/jaakkopasanen/AutoEq) for the headphone corrections, and
  [EarTrumpet](https://github.com/File-New-Project/EarTrumpet) for showing how Windows sets an app's output
- The projects that documented the earbuds' protocols, listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)

The earbud makers have nothing to do with this app. Their names are only used to say what it works with.

## License

[MIT](LICENSE), as the original.
