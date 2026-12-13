# WardenFi

A menu-bar app for macOS (and a system-tray app for Windows and Linux) that
logs in to your router's admin panel, shows who is connected, and blocks
devices: by hand, by usage rules, or automatically during meetings.

> **Status: early.** One router family is supported so far (Huawei fiber
> modems such as the HG8546M). Adding your router is the most useful
> contribution. See [CONTRIBUTING.md](CONTRIBUTING.md).

## Download

Get the latest version from the [Releases page](../../releases/latest). You can
try it without installing anything:

| Your computer | File |
|---|---|
| Mac (Apple Silicon and Intel) | `.dmg`: open it and double-click WardenFi inside |
| Windows 10 / 11 | `_portable.exe`: double-click it (or use the `-setup.exe` / `.msi` installer) |
| Linux | `.AppImage`: `chmod +x` it and run it (or use the `.deb` / `.rpm`) |

The builds aren't signed with a paid certificate yet, so the first launch shows
a warning. The [release notes](CHANGELOG.md) explain how to get past it on each
system.

## Features

- **Menu-bar app.** A WiFi icon with the number of devices online. Click it
  for a panel with Block / Unblock buttons. There is no Dock icon.
- **Real device list** straight from your router: names, IPs, MACs and online
  status. Devices the router still calls "online" but that don't answer are
  shown as **Not responding**, because routers lag minutes behind.
- **Meeting mode.** Schedule meetings (for example Mon–Fri 10:00–10:30) or
  start one now. Online devices are blocked, and a panel pops up so you can
  **Allow** anyone who should stay online. Everything is unblocked when the
  meeting ends.
- **Usage rules**, for example "if a device downloads over 5 Mbps for a minute,
  block it for 10 minutes". This needs a router that reports per-device speed.
- **Trusted devices (★)** are never blocked automatically. Neither is the Mac
  the app runs on.
- **Stays logged in.** The login is kept in the system password store
  (Keychain on Mac), and the app logs back in when the router ends the session.
- **Safe by default.** A wrong password stops the app from retrying, so the
  router never locks you out. Blocks the app applied itself are lifted when it
  quits, or on the next launch after a crash.

## Supported routers

| Router | Device list | Block | Per-device speed |
|---|---|---|---|
| Huawei HG8546M (and similar Huawei ONTs) | ✅ | ✅ (MAC filter) | ❌ not reported by the firmware |

Not on the list? See [Adding a router](CONTRIBUTING.md#adding-a-router).

## Build and run

You need Rust (via [rustup](https://rustup.rs)) and the Tauri CLI.

```sh
cargo install tauri-cli --version "^2"
cd app/src-tauri
cargo tauri dev        # run the app
cargo tauri build      # build the app and installers for this system
cargo tauri build --target universal-apple-darwin --bundles dmg   # Mac .dmg for Apple Silicon + Intel
```

On Linux, install the webview, tray and keyring libraries first:

```sh
sudo apt install libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libdbus-1-dev libssl-dev pkg-config
```

Open the panel from the menu bar and log in with your router's admin address,
username and password.

There is also a command-line tool for testing adapters:

```sh
export WARDENFI_PASS='your-router-password'   # keeps it out of shell history
cargo run -p wardenfi-cli -- --user admin devices
cargo run -p wardenfi-cli -- --user admin block aa:bb:cc:dd:ee:ff
```

## How it works

```
router-core/        Rust library, no UI
  router.rs         Router trait and Device / Capabilities types
  huawei.rs         Huawei ONT adapter: login, device list, MAC-filter blocking
  detect.rs         Recognise the router brand from its admin page
  session.rs        Log back in when the router ends the session
  rules.rs          Usage rules engine (pure, time passed in)
  schedule.rs       Meeting schedules (pure)
  presence.rs       Check whether a device really answers on the network
  fake.rs           In-memory router for tests (feature "fake", never shipped)
cli/                wardenfi-cli, for testing adapters from a terminal
app/src-tauri/src/  The desktop app
  poll.rs           Background loop: poll, apply rules and meetings, back-off
  meeting.rs        Meeting mode
  store.rs          Keychain login, settings.json, runtime.json
  tray.rs           Menu-bar icon, panel and window handling
  commands.rs       Functions the UI calls
  app_state.rs      Shared state and the snapshot sent to the UI
app/ui/             Plain HTML/CSS/JS, no build step
  common.js         Helpers shared by both windows
  main.js           Full window
  panel.js          Menu-bar panel
  tests/            UI tests in a simulated browser (jsdom), fake backend
router-core/tests/  The Huawei adapter against an emulated router over real HTTP
```

Every router is an adapter implementing the `Router` trait. The app only talks
to the trait, so adding a router never touches the UI, rules or meetings.

### What the app stores

| What | Where |
|---|---|
| Router login | The system's password store, as `wardenfi` / `router-login`: macOS Keychain, Windows Credential Manager or the Linux Secret Service |
| Rules, trusted devices, meetings | `settings.json` in the app's data folder: `~/Library/Application Support/app.wardenfi.desktop/` on Mac, `%APPDATA%\app.wardenfi.desktop\` on Windows, `~/.local/share/app.wardenfi.desktop/` on Linux |
| Blocks the app applied itself | `…/runtime.json`, so they can be lifted after a crash |
| Device nicknames | the app's local storage |

Nothing is sent anywhere except to your router.

## Known limitations

- The app must be running for meetings and rules to take effect.
- Most routers allow one admin session at a time. If someone else uses the
  admin page, the app pauses for 2 minutes instead of logging them out.
- A phone that's asleep may briefly show as "Not responding".
- On Linux, clicking the tray icon opens its menu rather than the panel.
- Windows and Linux builds are tested automatically but not yet on real routers.

## Development

Rust:

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Web UI (needs Node.js 22+):

```sh
npm install
npm run check        # Prettier, ESLint and the UI tests
npm run format       # fix formatting
```

CI runs all of these on every pull request, and the Rust checks on macOS,
Linux and Windows. The Rust code follows the
[Google Rust style guide](https://google.github.io/styleguide/rustguide.html).

### Releasing

1. Bump the version in `Cargo.toml` and `app/src-tauri/tauri.conf.json`.
2. Add a section for it at the top of [CHANGELOG.md](CHANGELOG.md).
3. Tag and push: `git tag v0.1.0 && git push origin v0.1.0`.

GitHub Actions builds the Mac, Windows and Linux files and attaches them, with
checksums, to a draft release. Check it, then press **Publish**.

## License

[MIT](LICENSE)
