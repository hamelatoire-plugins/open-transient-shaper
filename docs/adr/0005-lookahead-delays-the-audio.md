---
status: accepted (built)
---

# Optional lookahead delays the audio

With no lookahead the detector sees a hit on its first sample, but the gain can only follow from there, and the first fraction of a millisecond of the hit gets through unchanged. Cutting the attack of a snare leaves that click.

**Lookahead** (0 to 5 ms, off by default) delays the audio, not the detector, so the gain is already moving when the hit reaches the output. The dry signal for the Mix is taken from the same delay line, so dry and shaped stay aligned. The delay lines are sized for 5 ms when the shaper is created, and whenever the lookahead in samples changes, `process` calls `set_latency_samples` so the host keeps the track in time.

## Considered Options

- **Always on:** better attack cuts, but every instance would add latency, which matters when tracking.
- **No lookahead:** simpler, and enough for boosting transients, which is the common use.

## Consequences

- Changing Lookahead while playing makes the host re-align the track, which can click once.
- The 5 ms limit covers the attack pair's reaction; more would only add latency.
