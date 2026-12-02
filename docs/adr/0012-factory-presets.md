---
status: accepted (built)
---

# Factory presets

A PRESET menu in the header, next to the Clip switch, offers starting points: Punchy Kick, Snappy Snare, Tight Drums, Drum Bus Snap, Softer Pick, Plucky Bass and More Room. They live in `src/presets.rs` as lists of parameter values by ID, in plain units (Attack and Sustain in %, times in ms, Clip 0 or 1).

- **A preset sets every parameter except the kept ones.** Any parameter a preset doesn't list goes back to its default, so a preset always lands on the same sound whatever was set before. The kept ones (`KEPT`) are Input, Output and Mix, which belong to how the plugin sits in the session, and Stereo Link, which depends on the source. The shaper doesn't depend on level (ADR 0003), so a preset sounds the same whatever the Input gain. Lookahead and Clip are part of the sound, so presets set them.
- **Presets go through the host.** Applying one sets each parameter with a begin/set/end gesture through the `GuiContext`, like a knob move, so the host can undo it and records it as automation. A preset that changes Lookahead changes the latency, which `process` reports as usual (ADR 0005).
- **The menu shows "Custom" once a knob moves.** It shows the name of the preset every parameter still matches, or "Custom" when none does. Moving a kept control doesn't count. Hovering a preset shows what it's for.

## Considered Options

- **Host presets only (CLAP/VST3 preset files):** each host shows them differently and some not at all; the menu is the same everywhere. Hosts can still save their own presets as usual.
- **Leave unlisted parameters alone:** a preset would sound different depending on what was set before, and the menu couldn't tell whether it still applies.
- **Set the parameters directly instead of through the host:** the host wouldn't know they changed, so undo, automation and the host's display would be out of step.
- **Keep Mix out of `KEPT` for parallel presets:** none of these presets needs parallel shaping, and keeping Mix lets a preset be auditioned at a blend the user already chose.

## Consequences

- A new parameter goes back to its default whenever a preset is applied. Give it a value in the presets that need one, or add it to `KEPT`.
- `nan_free_through_every_preset`, `presets_name_real_parameters_in_range` and `an_applied_preset_is_recognised_until_a_knob_moves` cover the presets; how they sound still needs listening to.
- The menu isn't saved for factory presets: it's worked out from the parameters, so a session reopens on the preset it still matches. The selected user preset's name is saved with the project (ADR 0013), since a user preset can't be recognised from the parameters alone.
