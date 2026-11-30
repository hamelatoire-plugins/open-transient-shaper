---
status: accepted (built)
---

# Envelope differences instead of a threshold

A transient shaper has to tell the attack of a sound from its body. A compressor-style design does that with a threshold, so it behaves differently on a quiet take and a loud one, and has to be re-set whenever the level in front of it changes. Open Transient Shaper has no threshold. It runs two pairs of envelope followers on the same level and compares them in dB:

- **Attack pair:** both release over 60 ms; one attacks in 0.1 ms, the other over the **Attack Time**. When the level jumps, the fast one gets there first, and the gap between them in dB is the transient. It closes again as the slow one catches up, so Attack Time sets how long a hit counts as a hit.
- **Sustain pair:** both attack in 0.1 ms; one releases over 15 ms, the other over the **Sustain Time**. While a sound decays, the slow one stays above the fast one, and the gap is how far the tail has fallen.

The gain in dB is `attack × transient gap + sustain × tail gap`, with Attack and Sustain from −100 % to +100 % (−1 to +1). Because both gaps are ratios of two followers of the same signal, a hit 40 dB quieter gets the same gain curve, and a steady tone, where the followers agree, gets 0 dB at any setting. At +100 % a transient's rise in dB is doubled and at −100 % it is flattened; at −100 % Sustain a tail falls twice as fast in dB, and at +100 % it is held up.

## Considered Options

- **Threshold and ratio, as in a compressor:** familiar, but level-dependent, which is what transient shapers exist to avoid.
- **A single "speed" knob:** simpler, but attack and sustain shaping want different time scales (a few ms against hundreds), so there are two time controls.
- **Differences in linear amplitude:** level-dependent again; dB keeps the gain the same at any level.

## Consequences

- Each gap is capped at 24 dB, so a hit out of silence, where the fast follower rises out of the floor by 100 dB or more, can't ask for an absurd gain. Both controls at +100 % can reach +48 dB, so the output gain and the clipper ([ADR 0006](0006-mix-output-gain-and-soft-clipper.md)) matter.
- The followers never fall below −120 dBFS. That keeps them out of denormals and keeps the dB maths finite, and it's where level independence ends: a signal down near the floor reads smaller gaps.
- At 0 % Attack and Sustain the gain is exactly 0 dB, so the plugin is bit-transparent at its defaults.
