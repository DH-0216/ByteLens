<div align="center">

<img src="assets/icon.png" alt="" width="96">

# ByteLens

A Windows desktop app that shows where your disk space and network data go.

[![Latest version](https://img.shields.io/github/v/release/DH-0216/ByteLens?label=version)](https://github.com/DH-0216/ByteLens/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/DH-0216/ByteLens/total)](https://github.com/DH-0216/ByteLens/releases)
[![CI](https://github.com/DH-0216/ByteLens/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/DH-0216/ByteLens/actions/workflows/ci.yml)
![Platform: Windows](https://img.shields.io/badge/platform-Windows-0078D4)
[![Written in Rust](https://img.shields.io/badge/written_in-Rust-B7410E)](https://www.rust-lang.org)

<br>

[![Download for Windows](assets/download-button.svg)](https://github.com/DH-0216/ByteLens/releases/latest/download/ByteLens-setup.exe)

[Preview](#preview) · [Features](#features) · [Updates](#updates) · [Administrator rights](#administrator-rights) · [Build](#build) · [Release notes](https://github.com/DH-0216/ByteLens/releases)

<img src="assets/screenshots/drives.png" alt="Disk page in the Acrylic theme: the size of each personal folder, and a card for each drive with its free space, health and temperature" width="900">

</div>

ByteLens never deletes, moves or changes the files it scans. It writes only its own settings, the installer of an update you download, a Task Scheduler task if you turn on Start with Windows, and a temporary 1 GB file while you run a disk speed test.

## Download

[Download the latest version](https://github.com/DH-0216/ByteLens/releases/latest/download/ByteLens-setup.exe) and run the installer. It asks for administrator rights, because it installs ByteLens in Program Files. [Older versions and release notes](https://github.com/DH-0216/ByteLens/releases) are on the releases page.

## Preview

The screenshots use sample data.

| Large files | Network use by app |
| --- | --- |
| ![Custom scan results: the largest files with their path, size, date and type](assets/screenshots/files.png) | ![Network page: live speeds, a 60 second chart and data used by each app](assets/screenshots/network.png) |
| **30-day history** | **Settings** |
| ![Network history: a bar for each of the last 30 days and totals for each app](assets/screenshots/history.png) | ![Settings page: dark or light mode, a preview of each theme, startup, tray and scan defaults](assets/screenshots/settings.png) |
| **Acrylic theme, light mode** | **Mica theme, dark mode** |
| ![Disk page in the Acrylic theme and light mode: the colors behind the window show through](assets/screenshots/acrylic-light.png) | ![Disk page in the Mica theme and dark mode](assets/screenshots/mica-dark.png) |

## Features

**Disk**

- See the used and free space of each drive, with a warning when less than 10% is free.
- See the size of your Downloads, Desktop, Documents, Videos and Pictures folders. Click one to list its 10 largest files.
- Or switch to file types: the total size of the videos, pictures, documents and audio on a drive, wherever they are. Click one to list its 10 largest files.
- Press the round **Scan** button to list the files on any drive or folder at or above a minimum size: all of them, or one type. From a list of largest files, open it with **Custom scan**.
- Filter and sort the results, and show a file in its folder.
- Skip folders you choose in Settings.
- Disk health in percent, temperature and hours powered on, where the disk reports them.
- Total data read and written, power cycles, unsafe shutdowns, spare blocks (NVMe) and data errors, where the disk and its USB adapter report them.
- Read and write speed test, with the four default tests of CrystalDiskMark.
- Drives, health, folder sizes and file types update by themselves while the page is open. On USB drives and memory cards, count the file types again with a click.

**Network**

- Live download and upload speeds.
- Active connections, grouped by app.
- Data used by each app, and in total since the PC or ByteLens started, or on this connection.
- Network adapters and their totals.
- Data use for today, the last 24 hours, 7 days or 30 days, taken from the records Windows keeps, for all networks or a single one, such as your home Wi-Fi. Today and the last 24 hours update about once a minute.

**Settings**

- Dark, light or system mode.
- Solid, Mica or Acrylic theme, each with a small preview. Mica and Acrylic need Windows 11 version 22H2 or newer.
- Start with Windows, as administrator and without a prompt. Needs the installed copy in Program Files.
- Keep running in the system tray when the window is closed.
- Default minimum file size.
- Folders to ignore.
- Check for updates.

Settings are saved to `%APPDATA%\ByteLens\settings.txt`.

## Updates

ByteLens asks GitHub for the latest release each time it starts. If there is a newer one, a window shows what is new and offers to download it. Nothing is downloaded or installed until you choose to. The download is checked against the SHA-256 that GitHub publishes for it.

## Administrator rights

If **Start with Windows** is on, ByteLens gets them when you sign in, without asking. Otherwise it asks each time it starts, but not when it is already running, for example in the tray. If you decline, it still runs, but it cannot:

- measure how much data each app is using right now;
- scan folders that a standard account cannot read.

## Build

ByteLens is written in Rust with [egui](https://github.com/emilk/egui). You need Windows and a recent stable [Rust](https://rustup.rs) toolchain.

```powershell
cargo run --release
```

The program is built at `target\release\bytelens.exe`.

## Test

```powershell
cargo test
```

Some tests are skipped by default because they read this computer's usage records, or need administrator rights and internet access. Each one has a comment that says how to run it.

## License

Copyright (C) 2026 Dulaj Hashmika

ByteLens is free software under the [GNU General Public License version 3](LICENSE). You may use, change and share it. If you distribute a changed version, you must share its source code under the same license. It comes with no warranty.

The fonts and libraries in ByteLens keep their own licenses. They are listed in `THIRD-PARTY-LICENSES.txt`, which is installed next to `bytelens.exe`.
