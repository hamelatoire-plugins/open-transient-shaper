---
status: accepted (built)
---

# A 10 ms peak hold before the followers

Envelope followers fed with the rectified waveform ripple on every cycle, and two followers with different attack times ripple by different amounts, so they settle at different levels on a steady tone. That shows up as a gain change on sounds with no transient in them, and it changes with the frequency.

Each channel's level is first held at the highest peak of the last 10 ms (kept as four 2.5 ms blocks, so the maximum is cheap), the same detector as Open Gate's. On anything above about 100 Hz the held level is flat on a steady tone, so both followers of each pair settle to exactly the same value and the gain is 0 dB. A rise in level still reaches the followers on the very sample it happens.

## Considered Options

- **RMS or a smoothing filter on the rectified signal:** reduces the ripple but doesn't remove it, and the smoothing delays the onset the attack pair needs to see.
- **No pre-detector:** simplest, but a steady low note would be shaped as if it were a stream of small transients.

## Consequences

- The level falls in 2.5 ms steps, up to 10 ms after the signal does, so the sustain pair starts seeing a decay a little late. Its release times (15 ms and up) smooth the steps out.
- Below about 100 Hz a cycle is longer than the window, so steady bass notes still ripple a little.
