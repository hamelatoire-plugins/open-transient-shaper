---
status: accepted (built)
---

# Mix, output gain and an optional soft clipper

Boosting transients makes peaks louder: at +100 % Attack a drum hit can rise by 20 dB or more. The signal path after the gain is: Mix between the dry (input-gained, delayed) and shaped signal, then the **Output** gain, then, if **Clip** is on, a soft clipper.

The clipper is linear up to 0.8 (−1.9 dBFS) and bends through a tanh curve towards 1.0 above that, with a slope of 1 at the knee so there is no kink. Its output never reaches 0 dBFS.

## Considered Options

- **A lookahead limiter:** cleaner on big overs, but it adds latency of its own and duplicates Open Limiter. Users who need one can put it after.
- **A hard clip at 0 dBFS:** harsher, and it changes the sound abruptly the moment a peak crosses it.
- **Clipper before the mix:** would clip only the shaped part, and the dry part could still go over.

## Consequences

- Clip is off by default, so the defaults stay transparent. With it on, anything above −1.9 dBFS is changed a little, even without a boost.
- The clipper runs at the sample rate with no oversampling, so heavy clipping aliases. It's meant to catch the occasional boosted peak, not to drive.
- Attack, Sustain, Input, Output and Mix are smoothed over 20 ms, so automating them doesn't zipper.
