//! The transient shaper itself, with no plugin framework in it, so the tests can drive it sample
//! by sample.
//!
//! It has no threshold: it compares envelope followers of the same signal, in dB, so it reacts to
//! how the level *moves* rather than to how loud it is. Each sample goes through these stages:
//!
//! 1. The input gain, then a **peak detector** per channel that holds the highest level of the
//!    last [`DETECTOR_MS`]. On anything above about 100 Hz this is flat on a steady tone, so the
//!    followers below settle to exactly the same level and a steady tone is left alone.
//! 2. **Stereo link** blends each channel's level towards the loudest channel's.
//! 3. Four one-pole **envelope followers** on that level, in two pairs:
//!    - the *attack pair* share a release; one attacks almost at once, the other over the
//!      Attack Time. Their difference in dB is how far the level has just jumped: the transient.
//!    - the *sustain pair* share an almost instant attack; one releases over [`FAST_RELEASE_MS`],
//!      the other over the Sustain Time. Their difference in dB is how far the level has fallen
//!      away from where it was: the tail.
//! 4. The **gain** in dB is `attack × transient + sustain × tail`, each difference capped at
//!    [`MAX_DIFF_DB`]. At +100 % Attack a transient's rise is doubled; at −100 % it is flattened.
//!    At +100 % Sustain a decay is held up; at −100 % it falls twice as fast.
//! 5. The gain multiplies the audio delayed by the lookahead, then the dry signal (delayed the
//!    same) is mixed back in, the output gain applied and, if it's on, the soft clipper.

/// The most channels the plugin processes.
pub const MAX_CHANNELS: usize = 2;
/// The longest lookahead, which sizes the delay lines.
pub const MAX_LOOKAHEAD_MS: f32 = 5.0;
/// The peak detector reports the highest level of this much past signal.
pub const DETECTOR_MS: f32 = 10.0;
/// The detector's window is kept as this many blocks, so its maximum is cheap to update.
const DETECTOR_BLOCKS: usize = 4;
/// The attack time of the fast followers.
pub const FAST_ATTACK_MS: f32 = 0.1;
/// The release time of the attack pair, which decides how soon it is ready for the next hit.
pub const ATTACK_PAIR_RELEASE_MS: f32 = 60.0;
/// The release time of the sustain pair's fast follower.
pub const FAST_RELEASE_MS: f32 = 15.0;
/// Each envelope difference is capped at this, so a hit out of silence can't ask for 100 dB.
pub const MAX_DIFF_DB: f32 = 24.0;
/// The followers never fall below this level (−120 dBFS), which keeps them out of denormals and
/// keeps the dB maths finite.
const LEVEL_FLOOR: f32 = 1e-6;
/// The soft clipper is linear up to this level, then bends smoothly towards 0 dBFS.
pub const CLIP_KNEE: f32 = 0.8;

/// Everything the user sets that can change once per block, in plain units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    /// How long the slow follower of the attack pair takes to catch up, in ms: how long a
    /// transient is boosted or cut for.
    pub attack_time_ms: f32,
    /// The release of the sustain pair's slow follower, in ms: how long a tail is held up or cut.
    pub sustain_time_ms: f32,
    /// How far the audio is delayed behind the detector, in ms.
    pub lookahead_ms: f32,
    /// Stereo link, from 0 (each channel on its own) to 1 (both follow the louder one).
    pub link: f32,
    /// Soft-clip the output so it never goes over 0 dBFS.
    pub clip: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            attack_time_ms: 20.0,
            sustain_time_ms: 200.0,
            lookahead_ms: 0.0,
            link: 1.0,
            clip: false,
        }
    }
}

/// The controls that are smoothed and so can change every sample.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Amounts {
    /// Transient boost or cut, from −1 to +1.
    pub attack: f32,
    /// Sustain boost or cut, from −1 to +1.
    pub sustain: f32,
    /// Input gain, as a factor.
    pub input_gain: f32,
    /// Output gain, as a factor.
    pub output_gain: f32,
    /// How much of the shaped signal is heard, from 0 (dry) to 1 (all shaped).
    pub mix: f32,
}

impl Default for Amounts {
    fn default() -> Self {
        Self {
            attack: 0.0,
            sustain: 0.0,
            input_gain: 1.0,
            output_gain: 1.0,
            mix: 1.0,
        }
    }
}

pub fn gain_of_db(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

pub fn db_of_gain(gain: f32) -> f32 {
    20.0 * gain.max(LEVEL_FLOOR).log10()
}

/// The one-pole coefficient that gets 63 % of the way in `ms`.
fn coefficient(ms: f32, sample_rate: f32) -> f32 {
    let samples = ms.max(0.0) / 1000.0 * sample_rate;
    if samples < 1e-3 {
        0.0
    } else {
        (-1.0 / samples).exp()
    }
}

/// A smooth clipper: linear below [`CLIP_KNEE`], then a tanh curve that reaches 1.0 only at
/// infinity, with no kink at the knee.
pub fn soft_clip(x: f32) -> f32 {
    let a = x.abs();
    if a <= CLIP_KNEE {
        x
    } else {
        let room = 1.0 - CLIP_KNEE;
        (CLIP_KNEE + room * ((a - CLIP_KNEE) / room).tanh()).copysign(x)
    }
}

/// Holds the highest level of the last [`DETECTOR_MS`], kept as a few blocks.
#[derive(Debug, Clone, Copy, Default)]
struct PeakDetector {
    blocks: [f32; DETECTOR_BLOCKS],
    current: f32,
    filled: usize,
    next: usize,
}

impl PeakDetector {
    fn push(&mut self, x: f32, block_len: usize) -> f32 {
        self.current = self.current.max(x.abs());
        self.filled += 1;
        let level = self.blocks.iter().fold(self.current, |a, &b| a.max(b));
        if self.filled >= block_len {
            self.blocks[self.next] = self.current;
            self.next = (self.next + 1) % DETECTOR_BLOCKS;
            self.current = 0.0;
            self.filled = 0;
        }
        level
    }
}

/// A one-pole follower with separate attack and release coefficients.
#[derive(Debug, Clone, Copy)]
struct Follower {
    level: f32,
}

impl Follower {
    fn push(&mut self, x: f32, attack: f32, release: f32) -> f32 {
        let c = if x > self.level { attack } else { release };
        self.level = (x + c * (self.level - x)).max(LEVEL_FLOOR);
        self.level
    }
}

const SILENT: Follower = Follower { level: LEVEL_FLOOR };

/// One channel's state.
#[derive(Debug, Clone)]
struct Channel {
    detector: PeakDetector,
    attack_fast: Follower,
    attack_slow: Follower,
    sustain_fast: Follower,
    sustain_slow: Follower,
    delay: Vec<f32>,
}

/// What one sample did, for the display.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    /// The highest input of the channels, after the input gain and delayed like the output.
    pub input: f32,
    /// The highest output of the channels.
    pub output: f32,
    /// The gain change of the channel furthest from 0 dB, in dB, before the mix.
    pub gain_db: f32,
}

pub struct Shaper {
    sample_rate: f32,
    settings: Settings,
    channels: [Channel; MAX_CHANNELS],
    write: usize,
    // Derived from the settings in `set()`.
    lookahead: usize,
    fast_attack: f32,
    slow_attack: f32,
    attack_pair_release: f32,
    fast_release: f32,
    slow_release: f32,
    block_len: usize,
}

impl Shaper {
    /// Allocates everything, so nothing later does.
    pub fn new(sample_rate: f32) -> Self {
        let delay_len = (MAX_LOOKAHEAD_MS / 1000.0 * sample_rate).ceil() as usize + 1;
        let channel = Channel {
            detector: PeakDetector::default(),
            attack_fast: SILENT,
            attack_slow: SILENT,
            sustain_fast: SILENT,
            sustain_slow: SILENT,
            delay: vec![0.0; delay_len],
        };
        let mut shaper = Self {
            sample_rate,
            settings: Settings::default(),
            channels: [channel.clone(), channel],
            write: 0,
            lookahead: 0,
            fast_attack: 0.0,
            slow_attack: 0.0,
            attack_pair_release: 0.0,
            fast_release: 0.0,
            slow_release: 0.0,
            block_len: ((DETECTOR_MS / 1000.0 * sample_rate) / DETECTOR_BLOCKS as f32)
                .round()
                .max(1.0) as usize,
        };
        let settings = shaper.settings;
        shaper.settings.attack_time_ms = f32::NAN; // forces everything to be computed
        shaper.set(&settings);
        shaper.reset();
        shaper
    }

    /// The lookahead in samples for these settings: the latency to report.
    pub fn latency_for(&self, settings: &Settings) -> usize {
        let max = self.channels[0].delay.len() - 1;
        ((settings.lookahead_ms.clamp(0.0, MAX_LOOKAHEAD_MS) / 1000.0 * self.sample_rate).round()
            as usize)
            .min(max)
    }

    pub fn latency(&self) -> usize {
        self.lookahead
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Takes new settings. Cheap when nothing changed, so call it every block.
    pub fn set(&mut self, settings: &Settings) {
        if *settings == self.settings {
            return;
        }
        self.settings = *settings;
        let sr = self.sample_rate;
        self.lookahead = self.latency_for(settings);
        self.fast_attack = coefficient(FAST_ATTACK_MS, sr);
        self.slow_attack = coefficient(settings.attack_time_ms.max(FAST_ATTACK_MS), sr);
        self.attack_pair_release = coefficient(ATTACK_PAIR_RELEASE_MS, sr);
        self.fast_release = coefficient(FAST_RELEASE_MS, sr);
        self.slow_release = coefficient(settings.sustain_time_ms.max(FAST_RELEASE_MS), sr);
    }

    pub fn reset(&mut self) {
        for channel in &mut self.channels {
            channel.detector = PeakDetector::default();
            channel.attack_fast = SILENT;
            channel.attack_slow = SILENT;
            channel.sustain_fast = SILENT;
            channel.sustain_slow = SILENT;
            channel.delay.fill(0.0);
        }
        self.write = 0;
    }

    /// Processes one sample of each channel in place.
    pub fn process(&mut self, audio: &mut [f32], amounts: &Amounts) -> Frame {
        let n = audio.len().min(MAX_CHANNELS);
        let s = self.settings;

        let mut levels = [0.0f32; MAX_CHANNELS];
        for c in 0..n {
            audio[c] *= amounts.input_gain;
            levels[c] = self.channels[c].detector.push(audio[c], self.block_len);
        }
        let loudest = levels[..n].iter().fold(0.0f32, |a, &b| a.max(b));
        let link = s.link.clamp(0.0, 1.0);
        let attack = amounts.attack.clamp(-1.0, 1.0);
        let sustain = amounts.sustain.clamp(-1.0, 1.0);
        let mix = amounts.mix.clamp(0.0, 1.0);

        let len = self.channels[0].delay.len();
        let read = (self.write + len - self.lookahead) % len;
        let mut frame = Frame {
            input: 0.0,
            output: 0.0,
            gain_db: 0.0,
        };
        for c in 0..n {
            let channel = &mut self.channels[c];
            let level = levels[c] + link * (loudest - levels[c]);

            let af = channel
                .attack_fast
                .push(level, self.fast_attack, self.attack_pair_release);
            let as_ = channel
                .attack_slow
                .push(level, self.slow_attack, self.attack_pair_release);
            let sf = channel
                .sustain_fast
                .push(level, self.fast_attack, self.fast_release);
            let ss = channel
                .sustain_slow
                .push(level, self.fast_attack, self.slow_release);
            let transient = (db_of_gain(af) - db_of_gain(as_)).clamp(0.0, MAX_DIFF_DB);
            let tail = (db_of_gain(ss) - db_of_gain(sf)).clamp(0.0, MAX_DIFF_DB);
            let gain_db = attack * transient + sustain * tail;

            channel.delay[self.write] = audio[c];
            let dry = channel.delay[read];
            let wet = if gain_db == 0.0 {
                dry
            } else {
                dry * gain_of_db(gain_db)
            };
            let mut out = (dry + mix * (wet - dry)) * amounts.output_gain;
            if s.clip {
                out = soft_clip(out);
            }
            audio[c] = out;

            frame.input = frame.input.max(dry.abs());
            frame.output = frame.output.max(out.abs());
            if gain_db.abs() > frame.gain_db.abs() {
                frame.gain_db = gain_db;
            }
        }
        self.write = (self.write + 1) % len;
        frame
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn ms(ms: f32) -> usize {
        (ms / 1000.0 * SR) as usize
    }

    fn sine(i: usize, hz: f32, amp: f32) -> f32 {
        amp * (std::f32::consts::TAU * hz * i as f32 / SR).sin()
    }

    /// Runs a mono signal through, returning the output and the gain per sample.
    fn run(shaper: &mut Shaper, input: &[f32], amounts: &Amounts) -> (Vec<f32>, Vec<f32>) {
        let mut out = Vec::with_capacity(input.len());
        let mut gains = Vec::with_capacity(input.len());
        for &x in input {
            let mut a = [x];
            let f = shaper.process(&mut a, amounts);
            out.push(a[0]);
            gains.push(f.gain_db);
        }
        (out, gains)
    }

    fn peak(x: &[f32]) -> f32 {
        x.iter().fold(0.0f32, |a, &b| a.max(b.abs()))
    }

    /// 200 ms of silence, then a 1 kHz sine at `amp` for 400 ms, then 200 ms of silence.
    fn gated_sine(amp: f32) -> Vec<f32> {
        (0..ms(800.0))
            .map(|i| {
                if (ms(200.0)..ms(600.0)).contains(&i) {
                    sine(i - ms(200.0), 1000.0, amp)
                } else {
                    0.0
                }
            })
            .collect()
    }

    fn shaped(attack: f32, sustain: f32) -> Amounts {
        Amounts {
            attack,
            sustain,
            ..Amounts::default()
        }
    }

    #[test]
    fn neutral_settings_pass_audio_untouched() {
        let mut shaper = Shaper::new(SR);
        let input: Vec<f32> = (0..ms(500.0))
            .map(|i| sine(i, 440.0, 0.5) + sine(i, 3000.0, 0.2))
            .collect();
        let (out, gains) = run(&mut shaper, &input, &Amounts::default());
        assert_eq!(out, input);
        assert!(gains.iter().all(|&g| g == 0.0));
    }

    #[test]
    fn steady_tone_is_left_alone_at_any_setting() {
        for (attack, sustain) in [(1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)] {
            let mut shaper = Shaper::new(SR);
            let input: Vec<f32> = (0..ms(2000.0)).map(|i| sine(i, 1000.0, 0.5)).collect();
            let (_, gains) = run(&mut shaper, &input, &shaped(attack, sustain));
            // After the onset has passed, the followers agree and the gain is 0 dB.
            let settled = &gains[ms(1000.0)..];
            let worst = settled.iter().fold(0.0f32, |a, &b| a.max(b.abs()));
            assert!(
                worst < 0.01,
                "attack {attack} sustain {sustain}: {worst} dB on a steady tone"
            );
        }
    }

    #[test]
    fn attack_boost_raises_the_onset() {
        let input = gated_sine(0.25);
        let steady = 0.25;
        let mut shaper = Shaper::new(SR);
        let (out, gains) = run(&mut shaper, &input, &shaped(1.0, 0.0));
        let onset = peak(&out[ms(200.0)..ms(210.0)]);
        let late = peak(&out[ms(500.0)..ms(600.0)]);
        assert!(
            db_of_gain(onset / steady) > 6.0,
            "onset only {} dB up",
            db_of_gain(onset / steady)
        );
        assert!(
            (db_of_gain(late / steady)).abs() < 0.05,
            "late part moved {} dB",
            db_of_gain(late / steady)
        );
        assert!(
            gains.iter().all(|&g| g >= 0.0),
            "a positive attack only ever boosts"
        );
    }

    #[test]
    fn attack_cut_lowers_the_onset() {
        let input = gated_sine(0.25);
        let mut shaper = Shaper::new(SR);
        let (out, gains) = run(&mut shaper, &input, &shaped(-1.0, 0.0));
        // Skip the very first cycle: without lookahead the detector needs a moment to see it.
        let onset = peak(&out[ms(201.0)..ms(205.0)]);
        assert!(
            db_of_gain(onset / 0.25) < -6.0,
            "onset only {} dB down",
            db_of_gain(onset / 0.25)
        );
        assert!(gains.iter().all(|&g| g <= 0.0));
        let late = peak(&out[ms(500.0)..ms(600.0)]);
        assert!((db_of_gain(late / 0.25)).abs() < 0.05);
    }

    #[test]
    fn lookahead_catches_the_first_cycle() {
        let input = gated_sine(0.25);
        let mut shaper = Shaper::new(SR);
        shaper.set(&Settings {
            lookahead_ms: 2.0,
            ..Settings::default()
        });
        let latency = shaper.latency();
        assert_eq!(latency, ms(2.0));
        let (out, _) = run(&mut shaper, &input, &shaped(-1.0, 0.0));
        let onset = peak(&out[ms(200.0) + latency..ms(201.0) + latency]);
        assert!(
            db_of_gain(onset / 0.25) < -10.0,
            "first cycle {} dB",
            db_of_gain(onset / 0.25)
        );
    }

    #[test]
    fn lookahead_delays_the_audio_by_the_reported_latency() {
        let mut shaper = Shaper::new(SR);
        shaper.set(&Settings {
            lookahead_ms: 3.0,
            ..Settings::default()
        });
        let latency = shaper.latency();
        let mut input = vec![0.0; 1000];
        input[10] = 1.0;
        let (out, _) = run(&mut shaper, &input, &Amounts::default());
        assert_eq!(out[10 + latency], 1.0);
        assert_eq!(peak(&out[..10 + latency]), 0.0);
    }

    #[test]
    fn shaping_does_not_depend_on_level() {
        let mut loud = Shaper::new(SR);
        let mut quiet = Shaper::new(SR);
        let amounts = shaped(0.7, -0.5);
        let (_, g_loud) = run(&mut loud, &gated_sine(0.5), &amounts);
        let (_, g_quiet) = run(&mut quiet, &gated_sine(0.005), &amounts);
        // 40 dB apart, but the hit rises out of the floor by more than the cap either way, so the
        // gain curves match.
        for (i, (a, b)) in g_loud.iter().zip(&g_quiet).enumerate() {
            assert!(
                (a - b).abs() < 0.05,
                "sample {i}: {a} dB loud vs {b} dB quiet"
            );
        }
    }

    /// A plucked note: a 500 Hz sine that decays by 40 dB a second.
    fn pluck() -> Vec<f32> {
        (0..ms(1000.0))
            .map(|i| {
                if i < ms(100.0) {
                    0.0
                } else {
                    let t = (i - ms(100.0)) as f32 / SR;
                    sine(i, 500.0, 0.5 * gain_of_db(-40.0 * t))
                }
            })
            .collect()
    }

    #[test]
    fn sustain_boost_holds_the_tail_up_and_cut_pulls_it_down() {
        let input = pluck();
        let dry = peak(&input[ms(500.0)..ms(520.0)]);
        let mut up = Shaper::new(SR);
        let (out_up, _) = run(&mut up, &input, &shaped(0.0, 1.0));
        let mut down = Shaper::new(SR);
        let (out_down, _) = run(&mut down, &input, &shaped(0.0, -1.0));
        let up_db = db_of_gain(peak(&out_up[ms(500.0)..ms(520.0)]) / dry);
        let down_db = db_of_gain(peak(&out_down[ms(500.0)..ms(520.0)]) / dry);
        assert!(up_db > 3.0, "tail only {up_db} dB up");
        assert!(down_db < -3.0, "tail only {down_db} dB down");
    }

    #[test]
    fn mix_at_zero_is_dry() {
        let input = gated_sine(0.3);
        let mut shaper = Shaper::new(SR);
        let (out, _) = run(
            &mut shaper,
            &input,
            &Amounts {
                attack: 1.0,
                sustain: -1.0,
                mix: 0.0,
                ..Amounts::default()
            },
        );
        assert_eq!(out, input);
    }

    #[test]
    fn input_and_output_gain_cancel_at_neutral() {
        let input = gated_sine(0.3);
        let mut shaper = Shaper::new(SR);
        let amounts = Amounts {
            input_gain: gain_of_db(12.0),
            output_gain: gain_of_db(-12.0),
            ..Amounts::default()
        };
        let (out, _) = run(&mut shaper, &input, &amounts);
        for (a, b) in out.iter().zip(&input) {
            assert!((a - b).abs() < 1e-5);
        }
    }

    #[test]
    fn clipper_keeps_boosted_peaks_under_full_scale() {
        let input = gated_sine(0.9);
        let mut shaper = Shaper::new(SR);
        shaper.set(&Settings {
            clip: true,
            ..Settings::default()
        });
        let (out, _) = run(
            &mut shaper,
            &input,
            &Amounts {
                attack: 1.0,
                output_gain: gain_of_db(6.0),
                ..Amounts::default()
            },
        );
        assert!(peak(&out) <= 1.0);
        // Under the knee it's transparent.
        assert_eq!(soft_clip(0.5), 0.5);
        assert_eq!(soft_clip(-CLIP_KNEE), -CLIP_KNEE);
        assert!(soft_clip(100.0) <= 1.0 && soft_clip(100.0) > 0.99);
        // No kink: the slope just above the knee is still about 1.
        let slope = (soft_clip(CLIP_KNEE + 1e-3) - CLIP_KNEE) / 1e-3;
        assert!((slope - 1.0).abs() < 0.01);
    }

    #[test]
    fn linked_channels_get_the_same_gain() {
        let mut shaper = Shaper::new(SR);
        let amounts = shaped(1.0, 0.0);
        let mut max_diff = 0.0f32;
        for i in 0..ms(400.0) {
            // A hit on the left only, with a steady tone on the right.
            let left = if i >= ms(200.0) {
                sine(i, 1000.0, 0.5)
            } else {
                0.0
            };
            let right = sine(i, 1000.0, 0.05);
            let mut a = [left, right];
            shaper.process(&mut a, &amounts);
            if left != 0.0 {
                max_diff = max_diff.max((a[0] / left - a[1] / right).abs());
            }
        }
        assert!(max_diff < 1e-3, "linked gains differ by {max_diff}");

        // Unlinked, the right channel's steady tone is left alone.
        let mut shaper = Shaper::new(SR);
        shaper.set(&Settings {
            link: 0.0,
            ..Settings::default()
        });
        let mut right_out = Vec::new();
        for i in 0..ms(400.0) {
            let left = if i >= ms(200.0) {
                sine(i, 1000.0, 0.5)
            } else {
                0.0
            };
            let mut a = [left, sine(i, 1000.0, 0.05)];
            shaper.process(&mut a, &amounts);
            if i >= ms(200.0) {
                right_out.push(a[1]);
            }
        }
        assert!(peak(&right_out) <= 0.0501);
    }

    #[test]
    fn no_nans_or_denormals_after_long_silence() {
        let mut shaper = Shaper::new(SR);
        shaper.set(&Settings {
            attack_time_ms: 100.0,
            sustain_time_ms: 2000.0,
            lookahead_ms: 5.0,
            link: 0.5,
            clip: true,
        });
        let amounts = Amounts {
            attack: 1.0,
            sustain: -1.0,
            input_gain: gain_of_db(24.0),
            output_gain: gain_of_db(24.0),
            mix: 0.5,
        };
        let mut input = gated_sine(1.0);
        input.extend(std::iter::repeat_n(0.0, ms(20_000.0)));
        input.extend((0..ms(100.0)).map(|i| 1e-30 * sine(i, 100.0, 1.0)));
        for &x in &input {
            let mut a = [x, -x];
            let f = shaper.process(&mut a, &amounts);
            for v in a.into_iter().chain([f.gain_db, f.input, f.output]) {
                assert!(v.is_finite(), "non-finite value");
                assert!(v == 0.0 || v.is_normal(), "denormal output {v}");
            }
        }
        for channel in &shaper.channels {
            for f in [
                channel.attack_fast,
                channel.attack_slow,
                channel.sustain_fast,
                channel.sustain_slow,
            ] {
                assert!(f.level.is_normal() && f.level >= LEVEL_FLOOR);
            }
        }
    }

    #[test]
    fn gain_is_capped() {
        let mut shaper = Shaper::new(SR);
        let mut input = vec![0.0; ms(100.0)];
        input.extend((0..ms(100.0)).map(|i| sine(i, 1000.0, 1.0)));
        let (_, gains) = run(&mut shaper, &input, &shaped(1.0, 1.0));
        assert!(gains.iter().all(|&g| g <= 2.0 * MAX_DIFF_DB + 1e-3));
    }
}
