# ByteLens

A Windows desktop app that shows where your disk space and network data go. Written in Rust with [egui](https://github.com/emilk/egui).

ByteLens never deletes, moves or changes the files it scans. It writes only its own settings, the installer of an update you download, a Windows startup entry if you turn that on, and a temporary 1 GB file while you run a disk speed test.

## Download

[Download the latest version](https://github.com/DH-0216/ByteLens/releases/latest/download/ByteLens-setup.exe)

## Features

**Disk**

- Scan a drive or folder and list the files at or above a minimum size.
- Filter and sort the results, and show a file in its folder.
- Skip folders you choose in Settings.
- Disk health in percent, temperature and hours powered on, where the disk reports them.
- For NVMe disks: total data read and written, power cycles, unsafe shutdowns, spare blocks and data errors.
- Read and write speed test, with the four default tests of CrystalDiskMark.

**Network**

- Live download and upload speeds.
- Active connections, grouped by app.
- Data used by each app.
- Network adapters and their totals.
- Daily data use for the last 30 days, taken from the records Windows keeps.

**Settings**

- Dark, light or system theme.
- Start with Windows.
- Keep running in the system tray when the window is closed.
- Default minimum file size.
- Folders to ignore.
- Check for updates.

Settings are saved to `%APPDATA%\ByteLens\settings.txt`.

## Updates

ByteLens asks GitHub for the latest release each time it starts. If there is a newer one, a window shows what is new and offers to download it. Nothing is downloaded or installed until you choose to. The download is checked against the SHA-256 that GitHub publishes for it.

## Administrator rights

ByteLens asks for them each time it starts. If you decline, it still runs, but it cannot:

- measure how much data each app is using right now;
- scan folders that a standard account cannot read.

## Build

You need Windows and a recent stable [Rust](https://rustup.rs) toolchain.

```powershell
cargo run --release
```

The program is built at `target\release\bytelens.exe`.

## Test

```powershell
cargo test
```

Some tests are skipped by default because they read this computer's usage records, or need administrator rights and internet access. Each one has a comment that says how to run it.
