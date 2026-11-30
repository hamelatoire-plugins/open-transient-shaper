---
status: accepted (built)
---

# Stereo link on the detected level

On a stereo bus, shaping each side on its own moves the image: a snare panned left gets its attack boosted on the left only. **Stereo Link** (0 to 100 %, 100 % by default) blends each channel's held level towards the louder channel's before the followers, the same way Open Gate does. At 100 % both channels follow the louder one and get the same gain; at 0 % each is shaped on its own.

## Considered Options

- **Link the gains instead of the levels:** needs a rule for combining a boost on one side with a cut on the other; linking the levels gives one consistent gain for free.
- **Mid/side processing:** useful, but a different feature.

## Consequences

- A mono layout ignores the control.
- At 100 % a transient on one side only shapes both sides, which is what keeps the image still.
