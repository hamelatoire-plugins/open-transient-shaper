use nice_plug::prelude::*;
use nice_plug_egui::EguiEditorState;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, RwLock};

pub mod dsp;
mod editor;
pub mod presets;
pub mod user_presets;

use dsp::{gain_of_db, Amounts, Settings, Shaper, MAX_CHANNELS, MAX_LOOKAHEAD_MS};

/// The display's history is made of columns, this many per second.
pub const COLUMNS_PER_SECOND: f32 = 200.0;
/// How many columns the history keeps: a little more than the widest display shows.
pub const HISTORY_COLUMNS: usize = 2048;
/// Columns the audio thread can hold while the editor has the history locked.
const PENDING_COLUMNS: usize = 512;
/// How long the smoothed controls take to reach a new value.
const SMOOTHING_MS: f32 = 20.0;

/// A slice of time on the display.
#[derive(Debug, Clone, Copy, Default)]
pub struct Column {
    /// The highest input sample, after the input gain, delayed by the lookahead like the output.
    pub input: f32,
    /// The highest output sample.
    pub output: f32,
    /// The highest and lowest gain change, in dB.
    pub boost_db: f32,
    pub cut_db: f32,
}

/// A ring of columns, oldest overwritten first.
pub struct History {
    pub columns: Vec<Column>,
    /// Where the next column goes.
    pub next: usize,
    /// How many columns were ever written, so the editor knows how many are new.
    pub written: u64,
}

/// What the audio thread hands to the editor.
pub struct Shared {
    /// The audio thread only ever `try_lock`s this.
    pub history: Mutex<History>,
    pub latency: AtomicU32,
    pub sample_rate: AtomicF32,
}

#[derive(Params)]
pub struct ShaperParams {
    /// Transient boost or cut.
    #[id = "attack"]
    pub attack: FloatParam,

    /// Sustain boost or cut.
    #[id = "sustain"]
    pub sustain: FloatParam,

    /// How long a transient counts as a transient.
    #[id = "attack_time"]
    pub attack_time: FloatParam,

    /// How long a tail is followed.
    #[id = "sustain_time"]
    pub sustain_time: FloatParam,

    #[id = "lookahead"]
    pub lookahead: FloatParam,

    #[id = "input"]
    pub input: FloatParam,

    #[id = "output"]
    pub output: FloatParam,

    #[id = "mix"]
    pub mix: FloatParam,

    #[id = "link"]
    pub link: FloatParam,

    /// Soft-clip the output below 0 dBFS.
    #[id = "clip"]
    pub clip: BoolParam,

    /// The name of the user preset last loaded or saved, shown in the menu. Not a parameter.
    #[persist = "user-preset"]
    pub user_preset: Arc<RwLock<String>>,
}

fn format_ms(ms: f32) -> String {
    if ms < 10.0 {
        format!("{ms:.2} ms")
    } else if ms < 100.0 {
        format!("{ms:.1} ms")
    } else {
        format!("{ms:.0} ms")
    }
}

fn time(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(
        name,
        default,
        FloatRange::Skewed {
            min,
            max,
            factor: FloatRange::skew_factor(-2.0),
        },
    )
    .with_value_to_string(Arc::new(format_ms))
    .with_string_to_value(Arc::new(|s| {
        s.trim().trim_end_matches("ms").trim().parse().ok()
    }))
}

/// A −100 % to +100 % boost/cut control.
fn amount(name: &str) -> FloatParam {
    FloatParam::new(
        name,
        0.0,
        FloatRange::Linear {
            min: -100.0,
            max: 100.0,
        },
    )
    .with_step_size(0.1)
    .with_smoother(SmoothingStyle::Linear(SMOOTHING_MS))
    .with_value_to_string(Arc::new(|v| {
        if v > 0.0 {
            format!("+{v:.1} %")
        } else {
            format!("{v:.1} %")
        }
    }))
    .with_string_to_value(Arc::new(|s| {
        s.trim().trim_end_matches('%').trim().parse().ok()
    }))
}

fn gain(name: &str) -> FloatParam {
    FloatParam::new(
        name,
        0.0,
        FloatRange::Linear {
            min: -24.0,
            max: 24.0,
        },
    )
    .with_step_size(0.1)
    .with_smoother(SmoothingStyle::Linear(SMOOTHING_MS))
    .with_unit(" dB")
}

impl Default for ShaperParams {
    fn default() -> Self {
        Self {
            attack: amount("Attack"),
            sustain: amount("Sustain"),
            attack_time: time("Attack Time", 20.0, 1.0, 100.0),
            sustain_time: time("Sustain Time", 200.0, 20.0, 2000.0),
            lookahead: FloatParam::new(
                "Lookahead",
                0.0,
                FloatRange::Linear {
                    min: 0.0,
                    max: MAX_LOOKAHEAD_MS,
                },
            )
            .with_step_size(0.1)
            .with_unit(" ms"),
            input: gain("Input"),
            output: gain("Output"),
            mix: FloatParam::new("Mix", 1.0, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_smoother(SmoothingStyle::Linear(SMOOTHING_MS))
                .with_unit(" %")
                .with_value_to_string(formatters::v2s_f32_percentage(0))
                .with_string_to_value(formatters::s2v_f32_percentage()),
            link: FloatParam::new(
                "Stereo Link",
                1.0,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            )
            .with_unit(" %")
            .with_value_to_string(formatters::v2s_f32_percentage(0))
            .with_string_to_value(formatters::s2v_f32_percentage()),
            clip: BoolParam::new("Clip", false),
            user_preset: Arc::new(RwLock::new(String::new())),
        }
    }
}

impl ShaperParams {
    /// The once-per-block parameters as the shaper takes them.
    pub fn settings(&self) -> Settings {
        Settings {
            attack_time_ms: self.attack_time.value(),
            sustain_time_ms: self.sustain_time.value(),
            lookahead_ms: self.lookahead.value(),
            link: self.link.value(),
            clip: self.clip.value(),
        }
    }

    /// The next sample's smoothed controls.
    fn next_amounts(&self) -> Amounts {
        let input = self.input.smoothed.next();
        let output = self.output.smoothed.next();
        Amounts {
            attack: self.attack.smoothed.next() / 100.0,
            sustain: self.sustain.smoothed.next() / 100.0,
            input_gain: if input == 0.0 { 1.0 } else { gain_of_db(input) },
            output_gain: if output == 0.0 {
                1.0
            } else {
                gain_of_db(output)
            },
            mix: self.mix.smoothed.next(),
        }
    }
}

pub struct TransientShaperPlugin {
    params: Arc<ShaperParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,

    /// Created in `activate()`, once the sample rate is known.
    shaper: Option<Shaper>,
    column_len: usize,
    /// The column being filled, and how many samples it has.
    column: Column,
    column_filled: usize,
    /// Columns waiting for the editor to let go of the history.
    pending: Vec<Column>,
}

impl Default for TransientShaperPlugin {
    fn default() -> Self {
        Self {
            params: Arc::new(ShaperParams::default()),
            shared: Arc::new(Shared {
                history: Mutex::new(History {
                    columns: vec![Column::default(); HISTORY_COLUMNS],
                    next: 0,
                    written: 0,
                }),
                latency: AtomicU32::new(0),
                sample_rate: AtomicF32::new(48_000.0),
            }),
            editor_state: editor::default_state(),
            shaper: None,
            column_len: 240,
            column: Column::default(),
            column_filled: 0,
            pending: Vec::with_capacity(PENDING_COLUMNS),
        }
    }
}

impl TransientShaperPlugin {
    /// Hands the pending columns to the editor, unless it's reading them right now.
    fn publish(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        if let Ok(mut history) = self.shared.history.try_lock() {
            for column in self.pending.drain(..) {
                let next = history.next;
                history.columns[next] = column;
                history.next = (next + 1) % HISTORY_COLUMNS;
                history.written += 1;
            }
        }
    }
}

impl Plugin for TransientShaperPlugin {
    const NAME: &'static str = "Open Transient Shaper";
    const VENDOR: &'static str = "hamelatoire";
    const URL: &'static str = "https://github.com/hamelatoire-plugins/open-transient-shaper";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            names: PortNames::const_default(),
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            ..AudioIOLayout::const_default()
        },
    ];

    type Editor = editor::Editor;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        editor::create(
            self.editor_state.clone(),
            self.params.clone(),
            self.shared.clone(),
        )
    }

    fn activate(
        &mut self,
        _audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        context: &mut impl ActivateContext<Self>,
    ) -> bool {
        let sample_rate = buffer_config.sample_rate;
        let mut shaper = Shaper::new(sample_rate);
        shaper.set(&self.params.settings());
        shaper.reset();
        context.set_latency_samples(shaper.latency() as u32);
        self.shared
            .latency
            .store(shaper.latency() as u32, Ordering::Relaxed);
        self.shared
            .sample_rate
            .store(sample_rate, Ordering::Relaxed);
        self.shaper = Some(shaper);
        self.column_len = (sample_rate / COLUMNS_PER_SECOND).round().max(1.0) as usize;
        self.column = Column::default();
        self.column_filled = 0;
        true
    }

    fn reset(&mut self) {
        if let Some(shaper) = self.shaper.as_mut() {
            shaper.reset();
        }
        self.pending.clear();
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let Some(mut shaper) = self.shaper.take() else {
            return ProcessStatus::Normal;
        };
        let latency = shaper.latency();
        shaper.set(&self.params.settings());
        if shaper.latency() != latency {
            context.set_latency_samples(shaper.latency() as u32);
            self.shared
                .latency
                .store(shaper.latency() as u32, Ordering::Relaxed);
        }

        let drawing = self.editor_state.is_open();
        let channels = buffer.channels().min(MAX_CHANNELS);
        let samples = buffer.as_slice();
        for i in 0..samples.first().map_or(0, |c| c.len()) {
            let mut audio = [0.0; MAX_CHANNELS];
            for (c, sample) in audio.iter_mut().enumerate().take(channels) {
                *sample = samples[c][i];
            }
            let amounts = self.params.next_amounts();
            let f = shaper.process(&mut audio[..channels], &amounts);
            for (c, &sample) in audio.iter().enumerate().take(channels) {
                samples[c][i] = sample;
            }

            if drawing {
                let column = &mut self.column;
                column.input = column.input.max(f.input);
                column.output = column.output.max(f.output);
                column.boost_db = column.boost_db.max(f.gain_db);
                column.cut_db = column.cut_db.min(f.gain_db);
                self.column_filled += 1;
                if self.column_filled >= self.column_len {
                    if self.pending.len() < PENDING_COLUMNS {
                        self.pending.push(self.column);
                    }
                    self.column = Column::default();
                    self.column_filled = 0;
                }
            }
        }
        if drawing {
            self.publish();
        }
        self.shaper = Some(shaper);
        ProcessStatus::Normal
    }
}

impl ClapPlugin for TransientShaperPlugin {
    const CLAP_ID: &'static str = "com.hamelatoire.transient-shaper";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("A level-independent transient shaper: boost or cut attack and sustain, no threshold");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::TransientShaper,
        ClapFeature::Mono,
        ClapFeature::Stereo,
    ];
}

impl Vst3Plugin for TransientShaperPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"HamelatoireTrns1";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sets a parameter's plain value the way a host does.
    fn set_plain<P: Param>(param: &P, plain: P::Plain) {
        let ptr = param.as_ptr();
        // SAFETY: the parameter outlives the call, and nothing else reads it meanwhile.
        unsafe { ptr._internal_set_normalized_value(param.preview_normalized(plain)) };
    }

    /// Sets every parameter a preset sets, the way a host does.
    fn load(params: &ShaperParams, preset: &presets::Preset) {
        for (id, ptr, _) in params.param_map() {
            // SAFETY: the parameters outlive the call, and nothing else reads them meanwhile.
            unsafe {
                if let Some(t) = preset.target(&id, ptr) {
                    ptr._internal_set_normalized_value(t);
                }
            }
        }
    }

    #[test]
    fn nan_free_through_every_preset() {
        for preset in &presets::PRESETS {
            let params = ShaperParams::default();
            load(&params, preset);
            for p in [
                &params.attack,
                &params.sustain,
                &params.input,
                &params.output,
                &params.mix,
            ] {
                p.smoothed.reset(p.value());
            }
            let mut shaper = Shaper::new(48_000.0);
            shaper.set(&params.settings());
            shaper.reset();
            let mut furthest = 0.0f32;
            // Plucked tones that decay, then silence, so every preset shapes a hit and a tail.
            for i in 0..96_000 {
                let t = i % 12_000;
                let x = if t < 9_000 {
                    (-(t as f32) / 2_000.0).exp() * (i as f32 * 0.03).sin()
                } else {
                    0.0
                };
                let mut audio = [x, -0.5 * x];
                let frame = shaper.process(&mut audio, &params.next_amounts());
                assert!(
                    audio.iter().all(|v| v.is_finite()),
                    "{}: {audio:?} at {i}",
                    preset.name
                );
                if frame.gain_db.abs() > furthest.abs() {
                    furthest = frame.gain_db;
                }
            }
            assert!(
                furthest.abs() > 1.0,
                "{} never shapes: {furthest} dB",
                preset.name
            );
        }
    }

    #[test]
    fn presets_name_real_parameters_in_range() {
        let params = ShaperParams::default();
        let map = params.param_map();
        let names: Vec<_> = presets::PRESETS.iter().map(|p| p.name).collect();
        let unique: std::collections::BTreeSet<_> = names.iter().collect();
        assert_eq!(names.len(), unique.len(), "{names:?}");
        for preset in &presets::PRESETS {
            for &(id, plain) in preset.values {
                assert!(
                    !presets::KEPT.contains(&id),
                    "{}: sets kept {id}",
                    preset.name
                );
                let (_, ptr, _) = map
                    .iter()
                    .find(|(i, _, _)| i == id)
                    .unwrap_or_else(|| panic!("{}: no parameter {id}", preset.name));
                let back = unsafe { ptr.preview_plain(ptr.preview_normalized(plain)) };
                assert!(
                    (back - plain).abs() <= plain.abs() * 1e-3 + 1e-3,
                    "{}: {id} = {plain} comes back as {back}",
                    preset.name
                );
            }
        }
    }

    #[test]
    fn an_applied_preset_is_recognised_until_a_knob_moves() {
        let params = ShaperParams::default();
        assert!(presets::current(&params).is_none());
        for preset in &presets::PRESETS {
            load(&params, preset);
            assert_eq!(presets::current(&params).map(|p| p.name), Some(preset.name));
            // The kept controls don't count.
            set_plain(&params.input, 3.0);
            set_plain(&params.output, -3.0);
            set_plain(&params.mix, 0.5);
            set_plain(&params.link, 0.25);
            assert_eq!(presets::current(&params).map(|p| p.name), Some(preset.name));
        }
        set_plain(&params.attack, 33.3);
        assert!(presets::current(&params).is_none());
    }
}

nice_export_clap!(TransientShaperPlugin);
nice_export_vst3!(TransientShaperPlugin);
