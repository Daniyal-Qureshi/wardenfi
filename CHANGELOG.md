# Changelog

Each section below becomes the notes of its GitHub release.

## [Unreleased]

### Fixed

- Quitting WardenFi or logging out now logs out of the router too. Most
  routers allow one admin session at a time, so before this the router's admin
  page stayed locked for about 5 minutes after the app closed.

## [0.1.0]

First release of WardenFi: a small app that sits in your menu bar (or system
tray), logs in to your router's admin page, shows who is on your network and
lets you block devices with one click.

### Download and try it

You don't need to install anything to try it. Pick the file for your computer
from the **Assets** list below.

| Your computer | Try it without installing | Or install it |
|---|---|---|
| **Mac** (Apple Silicon and Intel, macOS 11+) | `WardenFi_0.1.0_universal.dmg`: open it and double-click **WardenFi** inside | Drag WardenFi to Applications |
| **Windows** 10 / 11 (64-bit) | `WardenFi_0.1.0_x64_portable.exe`: double-click it | `WardenFi_0.1.0_x64-setup.exe` or the `.msi` |
| **Linux** (64-bit) | `WardenFi_0.1.0_amd64.AppImage`: make it executable, then run it | The `.deb` (Ubuntu, Debian) or `.rpm` (Fedora) |

**The first time you open it**, your system will warn you, because this release
isn't signed with a paid Apple or Microsoft certificate yet:

- **Mac:** double-click WardenFi, close the warning, then go to **System
  Settings → Privacy & Security** and click **Open Anyway**. On macOS 14 and
  older you can instead right-click WardenFi and choose **Open**.
- **Windows:** if SmartScreen says "Windows protected your PC", click **More
  info → Run anyway**. WardenFi uses Microsoft Edge WebView2, which Windows
  10 and 11 already have.
- **Linux:** for the AppImage, run `chmod +x WardenFi_0.1.0_amd64.AppImage`,
  then open it. To install the `.deb`, run
  `sudo apt install ./WardenFi_0.1.0_amd64.deb` (the `./` matters) and remove
  it later with `sudo apt remove warden-fi`. For the `.rpm`, use
  `sudo dnf install ./WardenFi-0.1.0-1.x86_64.rpm`. Needs Ubuntu 22.04 or a
  distribution of the same age or newer, on a 64-bit Intel/AMD PC. Your desktop
  needs a system tray; on GNOME without one, install the "AppIndicator and
  KStatusNotifierItem Support" extension.

To check a download, compare its SHA-256 with `SHA256SUMS.txt` from the
same release (`shasum -a 256 <file>` on Mac, `sha256sum <file>` on Linux,
`Get-FileHash <file>` in Windows PowerShell).

"Without installing" means nothing is copied into Applications or Program
Files. WardenFi still saves your settings, and your router password if you tick
"Remember me", the same way the installed app does (see **What it stores** in
the README).

### Supported routers

- **Huawei HG8546M** and similar Huawei fiber modems with the same admin page
  (usually at `http://192.168.100.1`).

Blocking uses the router's MAC filter. Turn it on in blacklist mode first, in
the router's admin page under **Security → MAC Filter**.

Have a different router? See CONTRIBUTING.md for how to add one.

Found a security problem? Please report it privately, as described in
SECURITY.md.

### What's in it

- Every device on your network, with names you can change, its connection
  (2.4 GHz, 5 GHz or cable) and whether it's really online. The app checks
  devices itself, because routers keep turned-off devices "online" for minutes.
- One-click block and unblock from the menu-bar panel or the full window.
  WardenFi won't let you block the computer it runs on.
- Meeting mode: block everyone (or only chosen devices) at set times each week
  or right now for 30, 60 or 90 minutes, and allow people back with one click.
  Trusted devices (★) and the computer running WardenFi are never blocked.
- Stays logged in to the router, and steps aside for 2 minutes when someone else
  opens the router's admin page, instead of fighting over the single login.
- Lifts its own blocks when you quit, and after a crash on the next launch.

### Known limitations

- Only one router model is supported so far.
- The HG8546M doesn't report per-device speed or data use, so speeds show "—".
- **Windows and Linux builds are new.** Their tests pass and the Linux app
  installs and starts on a clean Ubuntu, but so far only the Mac app has been
  tried on a real router.
- On Linux, clicking the tray icon opens its menu instead of the panel (a
  limit of Linux tray icons). Choose **Open WardenFi** for the full window.
- Windows shows the number of online devices in the icon's tooltip rather than
  next to the icon.
