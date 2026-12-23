# Hoc

Hoc is a Windows app that presents a Sony DualShock 4 as a virtual Xbox 360 controller. It also does keyboard/mouse output, motion data and PS4 Remote Play. It's a Rust reimplementation of [DS4Windows](https://github.com/ds4windowsapp/DS4Windows), released under the MIT license.

```
   ⌐ DualShock 4 ─ USB / BT ─┐
                             │  Hoc (Rust, Windows)
   Xbox 360 pad (ViGEmBus) ◄─┤─► DSUDP :26760 (Remote Play, gyro)
   Mouse & keyboard  ◄───────┤
   Rumble + lightbar ◄───────┘
```

## Features

* One virtual Xbox 360 controller per connected pad (via ViGEmBus), with rumble and light bar control sent back to the pad.
* DS4 input over USB (`0x01`) and Bluetooth (`0x11` with CRC-32), including touchpad contacts, battery/charge status and factory-calibrated gyro/accelerometer.
* TOML profiles in `%APPDATA%\Hoc\profiles`: button remapping, stick dead zones, trigger scaling, light bar mode (static / battery / off), rumble scaling, touchpad-as-mouse, gyro-as-mouse.
* Button combos that press keys, launch programs, load profiles or play macros.
* Automatic profile switching when a given process (e.g. `game.exe`) owns the foreground window.
* DSUDP server on `127.0.0.1:26760` using the DS4Windows/PS4 Remote Play protocol (`DSUC`/`DSUS`), for Remote Play and motion-aware clients.
* egui GUI with a controller list, live input tester, profile editor, settings and log.

## Requirements

* Windows 10 or newer, 64-bit.
* The [ViGEmBus driver](https://vigembusdriver.com/). Hoc loads `ViGEmClient.dll` from beside `hoc.exe` or from `System32`, where the ViGEmBus installer puts it.
* A genuine Sony DualShock 4 (v1/v2), wired or Bluetooth.

DualSense, Switch Pro and Joy-Con aren't supported yet. Their HID report layouts differ.

## Install

1. Install the [ViGEmBus driver](https://vigembusdriver.com/) if you don't have it.
2. From [Releases](https://github.com/aarvsn/hoc/releases), either run `Hoc-<version>-x64.msi`, or download the portable `hoc.exe` and put it anywhere.

## Build from source

Requires stable Rust 1.77+.

```
git clone https://github.com/aarvsn/hoc
cd hoc
cargo run --release
```

The project is a Cargo workspace:

```
crates/hoc-core   protocols, mapping, profiles, macros, DSUDP (no OS deps)
crates/hoc-win    ViGEm FFI, SendInput, foreground process (Windows only)
crates/hoc        the app: controller service + egui GUI
installer/hoc.wxs WiX v3 MSI definition
.github           CI: build+test on windows-latest, MSI release on tags
```

Run the tests with `cargo test --workspace`.

## Configuration

Everything lives in `%APPDATA%\Hoc`:

| Path | Purpose |
| --- | --- |
| `hoc.toml` | Global settings: DSUDP server, logging, auto-profiles |
| `profiles\*.toml` | Per-pad profiles, editable in the GUI or by hand |

Example profile:

```toml
name = "FPS"

[sticks]
left_deadzone = 12
right_deadzone = 10

[lightbar]
mode = "battery"

[touchpad]
as_mouse = true
sensitivity = 1.5

[[actions]]
triggers = ["Share", "L1"]
type = "press-key"
keys = ["VK_LSHIFT", "VK_F5"]

[[actions]]
triggers = ["Ps", "Cross"]
type = "macro"
macro_text = "down:VK_MEDIA_NEXT_TRACK up:VK_MEDIA_NEXT_TRACK"
```

Macro tokens: `down:<key> up:<key> wait:<ms> mouse:<dx>:<dy> wheel:<n> ldown lup rdown rup`. Keys are `VK_*` names or single characters.

## Roadmap

* DualSense / DualSense Edge input and output
* Axis-to-button bindings and gyro virtual buttons
* Light bar macros, output-slot pinning, per-window auto-profile rules
* Tray icon and startup shortcut
* Profile import from DS4Windows XML

## Contributing

Issues and pull requests are welcome at [aarvsn/hoc](https://github.com/aarvsn/hoc). Keep `cargo test --workspace` passing, match the existing style, and keep `unsafe` code inside `hoc-win`.

## Attribution and license

Hoc is a clean-room reimplementation of ideas from DS4Windows (Ryochan7, Jays2Kings, Travis Nickles and the community, GPL-3.0) and its ScpToolkit predecessors. See [NOTICE.md](NOTICE.md). Hoc is released under the [MIT license](LICENSE).
