# Installing and releasing

## Installing

Download `LunarShell-Setup-<version>.exe` from the
[releases](https://github.com/mr-henr/lunar-shell/releases) and run it.

- **No administrator rights.** Lunar installs for the current user only,
  in `%LOCALAPPDATA%\Programs\Lunar Shell`, without a UAC prompt.
- **Starting at sign-in** is an option on the installer's tasks page,
  ticked by default. It is made the same way as Settings > Start with
  Windows and `lunar.exe --install-autostart`: a Task Scheduler task for
  the current user, which starts right at sign-in, or the `Run` key where
  tasks are not allowed. Only one of the two is kept. No services.
- **Start menu:** *Lunar Shell*, and *Lunar Shell - Restore taskbar*, which
  gives the native taskbar back if anything goes wrong.
- **Updating:** run the new installer. A running Lunar is closed first and
  started again at the end; settings are kept.
- **Uninstalling** (Settings > Apps): Lunar is asked to close, the native
  taskbar is restored, and the files, the sign-in start (when it starts
  this install) and the wallpaper cache are removed. The screen saver and
  the lock screen's picture from before Lunar come back. Settings in
  `%APPDATA%\Lunar` and the logs in `%LOCALAPPDATA%\Lunar\logs` are kept,
  so a reinstall finds them; delete those folders to remove them too.

A portable zip is published as well: unzip anywhere and run `lunar.exe`.

These choices are deliberate. An earlier experiment with self-elevation, a
copy to Program Files and a scheduled task was flagged by Microsoft
Defender as a persistence behavior; a per-user install with a `Run` key is
what ordinary desktop apps do.

## Releasing

1. Update `CHANGELOG.md` (move *Unreleased* under the new version) and the
   version in `Cargo.toml`.
2. Tag and push: `git tag v0.2.0 && git push origin v0.2.0`. A tag with a
   suffix (`v0.2.0-preview.1`) is published as a pre-release.
3. The [Release workflow](../.github/workflows/release.yml) runs the tests,
   builds the release binaries, compiles `installer/lunar-shell.iss` with
   Inno Setup and publishes the installer, the portable zip and
   `SHA256SUMS.txt` as a GitHub release.

To test an installer before tagging, run the Release workflow by hand
(Actions > Release > Run workflow). It publishes nothing: the installer,
the portable zip and `SHA256SUMS.txt`, versioned `0.0.0-dev`, go to the
`installer-test` branch, where a test PC downloads them without signing in.

To build the installer locally on Windows, install
[Inno Setup 6](https://jrsoftware.org/isinfo.php), then:

```powershell
cargo build --release -p lunar -p lunar-ui
& "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" /DAppVersion=0.2.0 installer\lunar-shell.iss
```

## Code signing and auto-update

Decided: until a complete release is validated as stable, builds stay
unsigned and Lunar has no auto-update; updates are done by running the new
installer. Both are revisited after the stable release (auto-update also
needs releases that can be downloaded without signing in to GitHub).

Builds are not signed yet. Unsigned installers show a SmartScreen warning
("Windows protected your PC") until they gain reputation. Signing needs a
certificate, which has a yearly cost (for example Azure Trusted Signing,
or an OV or EV certificate); it is the maintainer's decision. When a
certificate is available, signing slots into the Release workflow after
the build step, for both executables and the installer.
