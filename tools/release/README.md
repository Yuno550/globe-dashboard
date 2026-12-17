# Releases and the Windows installer

## The files

| File | What it is |
|---|---|
| `installer.iss` | The Inno Setup script for both builds (per user, no administrator rights) |
| `build-installer.ps1` | Builds one installer from a folder with the program (finds or installs Inno Setup) |
| `test-installer.ps1` | Installs quietly, checks the program, icon, Start-menu shortcut and uninstall entry, starts it once, uninstalls (CI) |
| `make_icon.py` | Draws the app icon in code; the copy in use is `crates/server/assets/app.ico` |
| `probe-latest.sh` | Prints what the app's update check sees on GitHub now (CI, "Public camera catalogs" job) |

CI (`.github/workflows/ci.yml`) builds and tests both installers on every push and
keeps them as artifacts: `northern-lights-windows-installer` and
`northern-lights-windows-full-installer`, next to the portable folders
`northern-lights-windows` and `northern-lights-windows-full`.

Release file names (the app's update check looks for these exact names):

- `northern-lights-<version>-windows-x64-setup.exe` and `northern-lights-<version>-windows-x64.zip`
- `northern-lights-full-<version>-windows-x64-setup.exe` and `northern-lights-full-<version>-windows-x64.zip`
- `SHA256SUMS.txt`: one `<sha256>  <file name>` line per file

The installer puts the program in `%LOCALAPPDATA%\Programs\Northern Lights` (or
`Northern Lights Full`), adds it to the Start menu, and lists it in Settings > Apps.
Uninstalling removes the program and its `data` folder (saved feeds, map tiles,
downloaded models); a `.env` you made stays. The two builds install side by side.

The app was called Globe Dashboard before December 2026. The installers keep the same
AppId values, so a copy installed under the old name is updated in place: it stays in its
old folder (with its `data` folder, `settings.env` and `.env`), and the installer removes
the old `globe-dashboard.exe`, `globe-whisper.exe`, icon and Start-menu shortcut. Copies
older than the rename look for `globe-dashboard-*` release files, so they won't see a
release named `northern-lights-*`; there was no published release before the rename.

## Making a release (the owner)

1. Change the version in the top `Cargo.toml` (`[workspace.package] version`),
   for example to `0.3.0`, and merge that into `main`.
2. Tag that commit and push the tag:
   `git tag v0.3.0 && git push origin v0.3.0`
   (or make the tag on GitHub: Releases > Draft a new release > Choose a tag).
   The tag must be `v` plus the exact version in Cargo.toml, or the workflow stops.
3. The **Release** workflow builds both builds, makes and tests the installers and
   zips, writes `SHA256SUMS.txt`, and makes a **draft** release with them.
4. Open the draft under Releases, read it, add notes if you like (the app shows
   them as plain text), and press **Publish release**. Only then do installed copies
   see it, within a day.

To try the workflow without releasing anything: Actions > Release > Run workflow.
It builds everything and keeps the files as an artifact (`release-files-<version>`).

Pre-releases (`v0.3.0-rc.1`, marked "Set as a pre-release") are not offered by the
update check; GitHub's "latest release" skips them.

## How the update check works (crates/server/src/update.rs)

- About a minute after start, then at most once a day, the program asks
  `https://api.github.com/repos/<REPO>/releases/latest` (REPO is set in one place,
  at the top of update.rs). A 404 means no release yet: no note, no error.
- If the release's version is newer than the program's, the page shows a note with
  the release notes as plain text, a **Download** button (Windows, installer for
  this build present) and a link to the release page (https only).
- Download fetches `SHA256SUMS.txt`, then the installer over https, hashing it as it
  arrives; a file that doesn't match is deleted. GitHub's own `sha256:` digest for
  the file, when GitHub gives one, must agree too.
- **Install** checks the file's SHA-256 once more, opens the installer (its normal
  windows, nothing silent), and the program closes so it can be replaced.
- Off switches: `AUTO_UPDATE=false` in `.env`, or "Daily update check" in the menu.
  A recording (`PLAY_FROM`) never checks.
- If the repo is renamed, GitHub forwards the old address, so installed copies keep
  finding releases; change `REPO` in update.rs and `Repo` in installer.iss anyway.
