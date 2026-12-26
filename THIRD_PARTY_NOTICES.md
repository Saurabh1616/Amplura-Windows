# Third-party notices

## Amplura for Mac

This is a port of [Amplura](https://github.com/amarsakore/Amplura) by amarsakore, MIT License, Copyright (c) 2026 amarsakore.
The design, the icon, the sound processing, the earbud protocols and `docs/PROTOCOLS.md` come from there. See
[LICENSE](LICENSE).

## Rust crates in the exe

Each is available under the MIT License or the Apache License 2.0, except memchr (MIT or the Unlicense) and zmij (MIT):

- [windows](https://github.com/microsoft/windows-rs) and its parts, Copyright (c) Microsoft Corporation
- [serde and serde_json](https://github.com/serde-rs), itoa, memchr and zmij

## Model catalog

`src/buds/catalog.rs` holds model facts (product IDs, names, noise-mode bit numbers, EQ preset numbers and feature flags) from the
Mac app's catalog, which derives them from RawS-Music, oppo-pods and QuickBuds below. No source code from them is included.

## RawS-Music

HeyMelody device profiles from `BluetoothOpoDeviceProfile.kt` and EQ preset titles from
`BluetoothOpoHeyMelodyUiStrings.kt`, in https://github.com/QFDY-GZC/RawS-Music.

Licensed under the Apache License, Version 2.0. You may obtain a copy of the License at
https://www.apache.org/licenses/LICENSE-2.0. Unless required by applicable law or agreed to in writing,
software distributed under the License is distributed on an "AS IS" BASIS, WITHOUT WARRANTIES OR
CONDITIONS OF ANY KIND, either express or implied.

## oppo-pods (Noctalia community plugin)

Noise-mode bit layouts and Realme product IDs from `scripts/oppo_ctl.py` in
https://github.com/noctalia-dev/community-plugins/tree/main/oppo-pods.

MIT License

Copyright (c) 2026 osp54

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

## QuickBuds, Gadgetbridge, buds4 and OpenBuds

Protocol facts for OnePlus, Oppo and Realme buds (push types, the fit check, Golden Sound, requests from the buds, feature
switches, and confirmation of the OnePlus Buds 4 commands) were also documented by these projects. No source code from them
is included.

- [QuickBuds](https://github.com/spizganed/QuickBuds) by spizganed, GNU GPL v3.0
- [Gadgetbridge](https://codeberg.org/Freeyourgadget/Gadgetbridge), GNU AGPL v3.0
- [buds4](https://github.com/kusznier/buds4) by kusznier, no licence stated
- [OpenBuds](https://github.com/Yashasewi/openbuds) by Yashasewi, GNU GPL v3.0

## Samsung, Sony and Nothing

The drivers use protocol facts (service IDs, frame layouts, command numbers, where a value sits in a message, and preset names)
documented by these projects. No source code from them is included.

- [GalaxyBudsClient](https://github.com/timschneeb/GalaxyBudsClient), GNU GPL v3.0
- [SonyHeadphonesClient](https://github.com/mos9527/SonyHeadphonesClient), MIT License, Copyright (c) 2026
  mos9527, Amr Satrio and other contributors; and the [original](https://github.com/Plutoberth/SonyHeadphonesClient),
  MIT License, Copyright (c) 2020 Nir Harel, Mor Gal, Sem Visscher, jimzrt, guilhermealbm, and other contributors
- [omarchy-nothing-ear](https://github.com/r-witz/omarchy-nothing-ear), MIT License, Copyright (c) 2026 Raphaël Witz
- [ear-web](https://github.com/radiance-project/ear-web), GNU AGPL v3.0
- [Gadgetbridge](https://codeberg.org/Freeyourgadget/Gadgetbridge), GNU AGPL v3.0

## AutoEq

Headphone profiles aren't part of Amplura. When you search for one, it's fetched from
[AutoEq](https://github.com/jaakkopasanen/AutoEq), MIT License, Copyright (c) 2018-2022 Jaakko Pasanen.

## Google Fast Pair

`src/buds/basic.rs` reads the battery message described in Google's public
[Fast Pair message stream specification](https://developers.google.com/nearby/fast-pair/specifications/extensions/messagestream).

## EarTrumpet

How Windows sets the output of an app isn't documented. The IDs and places of those calls were taken from
[EarTrumpet](https://github.com/File-New-Project/EarTrumpet), MIT License. No source code from it is included.
