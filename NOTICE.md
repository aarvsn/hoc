# NOTICE

Hoc is an independent, clean-room reimplementation in Rust of the
functionality popularized by these earlier projects. It contains no source
code from them, but it stands on their ideas and protocol documentation:

* **DS4Windows** — https://github.com/ds4windowsapp/DS4Windows
  (GPL-3.0) by Travis Nickles (Ryochan7), Jays2Kings and contributors.
  Hoc's input/output report handling, CRC-32 usage, ViGEmBus integration,
  DSUDP protocol implementation, mapping model and general feature set
  follow the behaviour documented by that codebase.

* **ScpToolkit / ScpServer** by Nefarius (Benjamin Höglinger-Stelzer) and
  the original ScpServer work by Scarlet.Crush — the DSUDP wire protocol
  used by PS4 Remote Play clients traces back to this lineage.

* **ds4drv** — https://github.com/foone/ds4drv (GPL) by Christine Dodrill
  and others, whose Python implementation documented the DualShock 4 HID
  protocol details (report layouts, calibration data) for the community.

Hoc additionally integrates with, but does not redistribute, these
Windows ecosystem components:

* **ViGEmBus / ViGEmClient** by Nefarius — the virtual controller bus
  driver and user-space client Hoc drives (`ViGEmClient.dll` is loaded at
  runtime, not linked).
* **hidapi** (https://github.com/libusb/hidapi, BSD) — used through the
  Rust `hidapi` crate for all HID device access.

The Hoc project is not affiliated with Sony, Nefarius or the DS4Windows
maintainers. "DualShock 4" and "PlayStation" are trademarks of Sony
Interactive Entertainment.
