# Open Transient Shaper

A free transient shaper plugin, in VST3 and CLAP formats (plus Audio Unit on macOS), written in
Rust with [nice-plug](https://codeberg.org/RustAudio/nice-plug) and egui.

<img src="docs/screenshots/plugin-punch.png" alt="Open Transient Shaper on a drum loop with Attack at +70% and Sustain at -45%: the gain-change lane shows a green boost on every hit and an orange cut on every tail" width="720">

- **Factory presets** in the header: Punchy Kick, Snappy Snare, Tight Drums, Drum Bus Snap,
  Softer Pick, Plucky Bass and More Room. A preset sets every control except Input, Output,
  Mix and Stereo Link, goes through the host so it can be undone, and the menu shows "Custom"
  once you move a knob.
- **User presets**: **Save** the current settings under a name, pick them from the same menu
  under the factory presets, and **Delete** them. Each is a JSON file you can back up or
  share, in `Documents\Hamelatoire\Open Transient Shaper\Presets` on Windows,
  `~/Documents/Hamelatoire/Open Transient Shaper/Presets` on Linux and
  `~/Library/Audio/Presets/Hamelatoire/Open Transient Shaper/Presets` on macOS; **Folder**
  opens it. The menu remembers the preset with the project. See
  [ADR 0013](docs/adr/0013-user-presets.md).
- **Attack** from −100 % to +100 %: boost the start of every hit for more punch, or cut it to
  push drums back and soften plucks.
- **Sustain** from −100 % to +100 %: bring up the tail and the room, or tighten it like a gate
  would, without setting a threshold.
- **No threshold:** it compares fast and slow envelope followers of the signal in dB, so it
  shapes a quiet hit the same way as a loud one, and leaves steady sounds alone.
- **Attack Time** (1 to 100 ms) sets how long a hit counts as a transient; **Sustain Time**
  (20 ms to 2 s) sets how long a tail is followed.
- **Input** and **Output** gain (±24 dB) and **Mix** for parallel shaping.
- **Clip**: an optional soft clipper on the output, so boosted peaks never go over 0 dBFS.
- **Stereo Link** from 0% (each channel on its own) to 100% (both follow the louder one), so
  the stereo image stays put.
- **Lookahead** up to 5 ms, so an attack cut catches the very start of the hit. The plugin
  reports it to the host as latency, so the track stays in time. Off by default.
- A scrolling waveform of the last 4 seconds with the input in grey and the output in blue,
  over a gain-change lane with boosts in green and cuts in orange. Beside it, input, output and
  gain meters and the latency.
- Drag the corner to resize the window. Drag a knob up or down to turn it, hold Shift for fine
  steps, and double-click to reset it. Middle-click the graph to pause it.

<img src="docs/screenshots/plugin-soften.png" alt="Open Transient Shaper with Attack at -70% and Sustain at +60%: every hit is cut and every tail held up" width="720">

## How it works

`src/dsp.rs` holds each channel's level at the highest peak of the last 10 ms, then runs two
pairs of envelope followers on it. The attack pair differ only in their attack time, so the gap
between them in dB opens when the level jumps and closes over the Attack Time. The sustain pair
differ only in their release time, so the gap opens while a sound decays. The gain in dB is
Attack × the first gap + Sustain × the second, each gap capped at 24 dB. Because the gaps are
ratios, the result doesn't depend on the level, and on a steady tone both followers agree and
the gain is 0 dB. The audio is delayed by the lookahead before the gain is applied, then mixed
with the dry signal, turned up or down by the output gain and, if Clip is on, soft-clipped.
`src/editor.rs` draws from columns of 5 ms that the audio thread hands over without ever waiting
for the editor, and nothing on the audio thread allocates.

Decisions behind the design, and the alternatives that were turned down, are recorded in
[`docs/adr/`](docs/adr). Check there before changing how something works. An ADR marked
`proposed` isn't built on `main` yet.

## Building

```sh
cargo xtask bundle transient_shaper --release
```

This writes `target/bundled/OpenTransientShaper.vst3` and `OpenTransientShaper.clap`. On
Windows, copy them to `C:\Program Files\Common Files\VST3` and
`C:\Program Files\Common Files\CLAP`, or use the installer below.

Every push to `main` and every pull request is built for Windows, Linux and macOS (universal:
Apple Silicon and Intel) by `.github/workflows/build.yml`. The bundles are attached to each run
as artifacts. A pull request that only changes the website or documentation (`site/`, `docs/`,
`.claude/`, `.github/workflows/pages.yml` or any `.md` file) skips the build steps, so its
required checks pass at once.

The macOS build also has `OpenTransientShaper.component`, an Audio Unit for Logic, GarageBand
and other hosts that only load Audio Units. It's the CLAP wrapped with
[clap-wrapper](https://github.com/free-audio/clap-wrapper), with the CLAP inside it, so it works
on its own. To build it on a Mac, run `./au/build.sh` after
`cargo xtask bundle-universal transient_shaper --release`. CI checks it with Apple's `auval`.

The macOS builds aren't signed, so macOS blocks them at first. After copying them to
`~/Library/Audio/Plug-Ins/VST3`, `~/Library/Audio/Plug-Ins/CLAP` and
`~/Library/Audio/Plug-Ins/Components`, clear the quarantine flag with
`xattr -dr com.apple.quarantine` on each bundle.

There's also a standalone app:

```sh
cargo run --release --bin transient-shaper-standalone -- --input-device ""
```

An empty `--input-device` lists the available inputs. Pass one of the names to shape it. If
WASAPI complains about the buffer size, pass `--sample-rate` and `--period-size` to match the
interface, such as `--sample-rate 44100 --period-size 1024`.

### Installing on Windows with the wizard

Download `open-transient-shaper-<version>-windows-setup.exe` from the
[latest release](https://github.com/hamelatoire-plugins/open-transient-shaper/releases/latest)
and run it. It asks for administrator rights, then has a checkbox for each format: VST3 goes to
`C:\Program Files\Common Files\VST3` and CLAP to `C:\Program Files\Common Files\CLAP`. Run it
again to update. The installer isn't signed, so SmartScreen may warn about it. Choose
"More info", then "Run anyway".

To build the installer yourself, install [Inno Setup](https://jrsoftware.org/isinfo.php) 6,
bundle the plugin, then run `installer/windows/build.ps1`:

```powershell
cargo xtask bundle transient_shaper --release
./installer/windows/build.ps1
```

It writes the installer to `target/installer/`.

### Installing on macOS with the installer

Download `open-transient-shaper-<version>-macos.pkg` from the
[latest release](https://github.com/hamelatoire-plugins/open-transient-shaper/releases/latest) and open it.
Choose **Customize** to untick formats. The plugin (universal: Apple Silicon and Intel) goes to
`/Library/Audio/Plug-Ins/VST3`, `.../CLAP` and `.../Components` (the Audio Unit),
so the installer asks for an administrator password. Open a newer one to update.

The package isn't signed or notarized yet, so macOS refuses to open it at first:

- **macOS 15 Sequoia and later:** click **Done**, open **System Settings → Privacy & Security**,
  scroll down to the message about the package and click **Open Anyway**, then confirm with your
  password.
- **macOS 14 and earlier:** Control-click (or right-click) the package in Finder, choose
  **Open**, then **Open** again in the dialog.

Plugins installed by the package aren't quarantined, so they load without the `xattr` step the
zip needs. If you copied the plugin to `~/Library/Audio/Plug-Ins` before, delete that copy so
your host doesn't list it twice. macOS has no uninstaller for packages: to remove the plugin,
delete its bundles from the folders above, then forget its receipts:

```sh
pkgutil --pkgs | grep com.hamelatoire.open-transient-shaper
sudo pkgutil --forget com.hamelatoire.open-transient-shaper.vst3   # and .clap, .au
```

To build the package yourself on a Mac, bundle the plugin and the Audio Unit as above, then run
`./installer/macos/build.sh`. It writes the package to `target/installer/`. See
[ADR 0013](docs/adr/0013-macos-installer-with-pkgbuild.md).

### Installing on Linux with a package

Each release has a package for each distribution family, from the
[latest release](https://github.com/hamelatoire-plugins/open-transient-shaper/releases/latest):

- Debian and Ubuntu: `open-transient-shaper-<version>-linux-amd64.deb`, with `sudo apt install ./<file>`
- Fedora: `open-transient-shaper-<version>-linux-x86_64.rpm`, with `sudo dnf install ./<file>`
- Arch: `open-transient-shaper-<version>-linux-x86_64.pkg.tar.zst`, with `sudo pacman -U ./<file>`

The plugins go to `/usr/lib/vst3/OpenTransientShaper.vst3` and `/usr/lib/clap/OpenTransientShaper.clap`, where hosts
look by default. Installing needs root. Remove the plugin with the same package manager:
`sudo apt remove open-transient-shaper`, `sudo dnf remove open-transient-shaper` or `sudo pacman -R open-transient-shaper`.

Without root, copy the bundles into `~/.vst3` and `~/.clap` from the zip instead. Then your host
may list the plugin twice if the package is installed too.

To build the packages yourself, bundle the plugin, then run `./installer/linux/build.sh`. It
builds whichever of `dpkg-deb`, `rpmbuild` and `makepkg` is installed, and writes to
`target/installer/`. Run `makepkg` as a normal user. See
[ADR 0014](docs/adr/0014-linux-packages.md).


## Tests

```sh
cargo test --lib
```

The tests feed synthetic signals to the shaper and check that the defaults pass audio through
bit for bit, that a steady tone gets 0 dB at any Attack and Sustain, that a gated sine's onset
is boosted at +100 % Attack and cut at −100 % (and cut from the first cycle with lookahead),
that the same hit 40 dB quieter gets the same gain curve, that Sustain holds up or pulls down a
decaying pluck, that lookahead delays the audio by exactly the reported latency, that Mix at 0
is dry, that the clipper keeps boosted peaks under 0 dBFS without a kink at its knee, that
linked channels get the same gain, that nothing goes NaN or denormal after 20 seconds of
silence at extreme settings, that every factory preset names real parameters in range,
shapes plucked tones without NaNs and is recognised until a knob moves, and that user presets
round-trip through their files, survive unknown and missing parameters, skip bad files and get
safe file names.

## Releases

To publish a [release](https://github.com/hamelatoire-plugins/open-transient-shaper/releases),
add a label to the pull request before merging it:

| Label           | Example         |
| --------------- | --------------- |
| `release:patch` | 0.1.4 → 0.1.5   |
| `release:minor` | 0.1.4 → 0.2.0   |
| `release:major` | 0.1.4 → 1.0.0   |

A merge without one of these labels publishes nothing. The release has the VST3 and CLAP
bundles for Windows, Linux and macOS attached, the Audio Unit in the macOS zip, the Windows and macOS
installers, and the Linux packages (.deb, .rpm and Arch). To publish a specific version, push a tag such as `v0.2.0`. See
[ADR 0009](docs/adr/0009-release-label-on-the-pull-request.md).

After a release, run `/update-website` in Claude Code. The skill in
`.claude/skills/update-website/` compares the site in `site/` with what the release contains,
then opens a pull request for whatever is out of date.

## Licence

GPL-3.0-or-later; see `COPYING`.
