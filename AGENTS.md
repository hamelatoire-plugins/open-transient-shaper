# Open Transient Shaper

A level-independent transient shaper plugin (VST3 and CLAP, plus an Audio Unit on macOS) in Rust, built with nice-plug and egui: Attack and Sustain boost or cut from envelope differences, with no threshold, plus input and output gain, mix, an optional soft clipper, stereo link and optional lookahead. `README.md` covers the features, how to build it and the release process. `docs/adr/` records why things are the way they are: read the ADR before changing what it covers. An ADR marked `proposed` isn't built on `main`.

## Layout

- `src/dsp.rs`: the shaper itself, free of the plugin framework, and its tests.
- `src/lib.rs`: parameters and their smoothing, latency reporting, and the history the editor draws.
- `src/editor.rs`: the egui window: knobs, the preset menu, the scrolling waveform, the gain-change lane and the in/out/gain meters.
- `src/presets.rs`: the factory presets and the menu's logic (ADR 0012). A new parameter goes back to its default when a preset is applied; give it a value in the presets that need one, or add it to `KEPT` if presets should leave it alone.
- `src/user_presets.rs`: user presets, saved as JSON files in the Documents folder (ADR 0013, which copies ADR 0016 of Open Lo-fi). It's shared by every Hamelatoire plugin, so keep it free of anything specific to this one; a fix to it is copied to every plugin.
- `installer/`: the Windows wizard (`windows/`, ADR 0010), the macOS package (`macos/`, ADR 0013) and the Linux packages (`linux/build.sh`: .deb, .rpm and Arch, system-wide, ADR 0014).

## Commands

```sh
cargo test --lib                                  # shaper behaviour tests on synthetic signals
cargo xtask bundle transient_shaper --release     # target/bundled/OpenTransientShaper.vst3 and .clap
cargo run --release --bin transient-shaper-standalone -- --input-device ""
```

Check changes to the editor in a host or the standalone, since the tests only cover the DSP and the presets.

## Adding user presets to another plugin

`src/user_presets.rs` is copied unchanged into every plugin (ADR 0013, from Open Lo-fi's ADR 0016):

1. Copy the file and add `pub mod user_presets;` to `lib.rs`.
2. Add `serde = { version = "1", features = ["derive"] }`, `serde_json = "1"` and `dirs = "6"` to `Cargo.toml`.
3. Add `#[persist = "user-preset"] pub user_preset: Arc<RwLock<String>>` to the params (default empty).
4. In the editor: keep `PresetMenu::new(Plugin::NAME, CLAP_ID, &KEPT, params.user_preset.clone())`, call `refresh()` in `build`, and replace the preset `ComboBox` with `presets.ui(ui, params, gui, &factory, current_factory)`, applying the factory preset whose index it returns (see `top_bar` in `src/editor.rs`).
5. Add the ADR, the README's User presets bullet and this checklist, then `cargo test`.

## Rules the code depends on

- **Real-time safe `process`:** `Shaper::new` allocates the delay lines for the longest lookahead, and nothing on the audio thread allocates after that. The editor's history is only ever `try_lock`ed there. `assert_process_allocs` fails debug builds that allocate in `process`, so test with a debug build after touching that path.
- **Latency follows Lookahead:** whenever the lookahead in samples changes, `process` calls `set_latency_samples` (ADR 0005). Keep that if the delay changes in any other way.
- **Transparent at the defaults:** with Attack and Sustain at 0 % the gain is exactly 0 dB and the output is bit-identical to the input (ADR 0003); a test checks it.
- **Saved identities are permanent:** hosts save the parameter `#[id]`s, `CLAP_ID`, `VST3_CLASS_ID`, the AU's manufacturer and subtype codes (`Hmlt`, `Trns`) in `au/CMakeLists.txt` (ADR 0011), the installer's `AppId` (ADR 0010) and the macOS package identifiers (ADR 0013) and the Linux package names (ADR 0014). Renaming one breaks every saved session or install, so add new ones beside the old ones.
- **GPL-3.0-or-later:** the project's licence (ADR 0002). A new dependency needs a GPL-compatible licence.

## Pull requests

- `main` only accepts pull requests, and a ruleset requires the checks `Build windows`, `Build linux` and `Build macos-universal` by name. Renaming the build job in `.github/workflows/build.yml` means updating the ruleset.
- A merged pull request publishes a release only when it has a `release:patch`, `release:minor` or `release:major` label (ADR 0009). Leave the label to the user unless they name one.
- Commit with the GitHub noreply address. The repository is public, so personal email addresses, local paths and credentials stay out of commits.
- Stage files by exact path.
- Show visible changes with screenshots in the pull request description. For changes with nothing visible, say so instead.
- After a release, `/update-website` brings `site/` up to date with it.
