# Development

## Prerequisites

- Windows 10 1903+ or Windows 11
- Rust stable via [rustup](https://rustup.rs) with the MSVC toolchain
  (`rust-toolchain.toml` pins the channel and components)
- Visual Studio Build Tools with the "Desktop development with C++" workload

## Everyday commands

```powershell
cargo build                     # debug build
cargo run -p lunar-ui           # run dock, top bar and launcher directly (no supervisor)
cargo test --workspace          # unit tests
cargo fmt --all                 # format
cargo clippy --workspace --all-targets -- -D warnings
cargo build --release           # optimized build (LTO, stripped)
```

Debug builds also print log lines to stderr. Logs always go to
`%LOCALAPPDATA%\Lunar\logs`.

## Cross-checking from Linux or macOS

The platform-independent crate builds and tests anywhere:

```bash
cargo test -p lunar-core
```

The Windows crates can be type-checked and linked with the GNU target:

```bash
rustup target add x86_64-pc-windows-gnu
cargo clippy --workspace --target x86_64-pc-windows-gnu -- -D warnings
cargo build --release --target x86_64-pc-windows-gnu   # needs mingw-w64
```

These GNU builds run on Windows and are fine for trying changes; measured
at rest they use about as much memory and CPU as the MSVC build that CI and
the release workflow make (about 25 MB private for `lunar-ui.exe`). Releases
are still built with MSVC.

## Smoke test on Windows

After installing a build on a real desktop, run
[`scripts/check-install.ps1`](../scripts/check-install.ps1) about 30 seconds
after Lunar starts. It fails when maximized windows would cover the top bar
(the working area does not start below it), when the log lacks "top bar:
space reserved", on an ERROR or panic in `ui.log`, or on a crash event. Every
test build goes through it before it is handed over.

When the tray in the top bar is empty,
[`scripts/check-tray.ps1`](../scripts/check-tray.ps1) repeats Lunar's steps
to read Explorer's tray and shows which one fails, without changing anything.

`lunar-ui --smoke <seconds>` starts Lunar as usual, then on a schedule
opens and closes the launcher, the settings window, the control center and
the widgets, writes a diagnostics report into the log folder, stays idle
for the rest of the run, and exits. It records its own private memory
(now and peak), working set and idle CPU in
`%LOCALAPPDATA%\Lunar\logs\smoke.txt`. CI runs it on a GitHub Windows
runner after every push (job *Smoke test on a Windows desktop*): the job
fails on a panic, a fatal error, a timeout or a non-zero exit, shows the
measurements in its summary and uploads the logs. The job runs
[`.github/scripts/smoke.ps1`](../.github/scripts/smoke.ps1) once per
scenario, among them dark mode in English, the Luar and Eclipse looks, light mode in Portuguese (*Integrated with Windows*
on) and the dock on the left. Each run captures the screen at start, with
each surface open (the launcher also with a typed query), with a notice in
the island and when idle. The runs named
`island-*` use `--music` instead: with the clock in the middle of the bar they
pretend to play a song, change the volume and plug in a charger, to capture
the island around the clock. The scenarios are split over three machines. The
JPEGs go into `logs\shots` in the artifact and are printed to the job log
as base64 between `SHOT-BEGIN` and `SHOT-END`, so the look on a real
Windows desktop can be checked from the log alone. It proves Lunar starts
and closes cleanly on a real Windows desktop; it does not replace testing
on hardware (no real GPU, apps, media or notifications there).

**Settings, one by one.** The *Settings check* workflow runs when the
settings change. `lunar-ui --check <seconds>` runs Lunar as usual, writes
where each control of the settings window is
(`logs\settings-map.txt`) and opens panels when asked through
`logs\check-command.txt`.
[`.github/scripts/settings_check.py`](../.github/scripts/settings_check.py)
then clicks every value of every option with the mouse, checks that it
reached `config.toml` and that its effect shows (captures that differ,
windows, the registry, the work area or the log), and puts the default back.
A new option without a check fails the run. The table goes to the job summary
and the captures to the artifact. Options that need hardware the runner lacks
(a second monitor, a battery) are marked `pc`. Started by hand, the workflow takes
`only`, such as `widgets.`, to check just some options.

**Notification clicks.** The *Notification check* workflow runs when their code
changes. [`.github/scripts/notification_check.py`](../.github/scripts/notification_check.py)
has pages in Chrome and Edge send notifications from a background tab, clicks
them on the island, and checks that the page got the click, its tab came
forward and no window was added; then it does the same with an app that has no
callback.

## Recovering during development

If you stop `lunar-ui` with a debugger, the native taskbar stays hidden. Run
`cargo run -p lunar-ui -- --restore-taskbar` or press
Ctrl + Alt + Shift + Esc while Lunar is running.

## Package identity (notifications)

Recent Windows 11 builds let Lunar read other apps' notifications as a plain
executable (validated on hardware). Older builds require package identity:
there Lunar stays a plain set of executables and gets identity from a
**sparse package** (`packaging/AppxManifest.xml`) whose name and
publisher match the manifest embedded in `lunar-ui.exe`
(`apps/lunar-ui/res`). Without it, everything works except notifications in
the island. `ui.log` says which case applies at startup
("notification access granted" or "notifications unavailable").

When needed, to register it on a development machine (elevated PowerShell, Windows SDK
installed):

```powershell
powershell -ExecutionPolicy Bypass -File scripts\register-identity.ps1 -ExeDir .\target\release
# undo:
powershell -ExecutionPolicy Bypass -File scripts\register-identity.ps1 -Unregister
```

The script creates a local self-signed certificate (`CN=Lunar Shell Dev`),
trusts it in `LocalMachine\TrustedPeople`, packs and signs the package and
registers it with the executables' folder as its external location. On the
next start Windows asks once to allow notification access. Release builds
will use a real code-signing certificate.

## Coding standards

- Rust 2021, `rustfmt.toml` formatting, clippy clean with `-D warnings`.
- Keep platform-independent logic in `lunar-core`, with unit tests.
- Every `unsafe` block wraps a single Win32/WinRT call or a clearly bounded
  sequence; document invariants that are not obvious.
- The UI thread never blocks: no file or network I/O on hot paths.
- Public items have doc comments.

## Releasing

1. Update `CHANGELOG.md` (move items from *Unreleased* to the new version).
2. Bump `version` in the root `Cargo.toml`.
3. Tag `vX.Y.Z` on `main`; CI builds the release artifacts.
