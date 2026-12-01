//! The factory presets (ADR 0012).
//!
//! A preset is a list of parameter values by ID, in plain units (Attack and Sustain in %, times
//! in ms, Clip 0 or 1). Any parameter a preset leaves out goes back to its default, so applying
//! a preset always lands on the same sound. The editor applies them through the host like any
//! other knob move, so they're undoable and automatable, and it shows a preset's name for as
//! long as every parameter still matches it.

use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;

pub struct Preset {
    pub name: &'static str,
    pub description: &'static str,
    pub values: &'static [(&'static str, f32)],
}

pub const PRESETS: [Preset; 7] = [
    Preset {
        name: "Punchy Kick",
        description: "Pushes the beater's click up and trims the boom's ring a little, with 1 ms of lookahead so the very first cycle is caught",
        values: &[
            ("attack", 60.0),
            ("sustain", -20.0),
            ("attack_time", 15.0),
            ("sustain_time", 150.0),
            ("lookahead", 1.0),
        ],
    },
    Preset {
        name: "Snappy Snare",
        description: "A short, strong boost on the stick hit for more crack, leaving the body and the wires mostly alone",
        values: &[
            ("attack", 65.0),
            ("sustain", -10.0),
            ("attack_time", 8.0),
            ("sustain_time", 120.0),
            ("lookahead", 0.5),
        ],
    },
    Preset {
        name: "Tight Drums",
        description: "Pulls the room and the ringing down between hits so close mics or a loop sound drier and tighter",
        values: &[
            ("attack", 10.0),
            ("sustain", -60.0),
            ("attack_time", 20.0),
            ("sustain_time", 250.0),
        ],
    },
    Preset {
        name: "Drum Bus Snap",
        description: "A moderate lift on every hit across a whole kit, with the soft clipper on to keep the boosted peaks under 0 dBFS",
        values: &[
            ("attack", 30.0),
            ("sustain", -10.0),
            ("attack_time", 25.0),
            ("sustain_time", 200.0),
            ("clip", 1.0),
        ],
    },
    Preset {
        name: "Softer Pick",
        description: "Rounds off a sharp pick or slap attack on guitar or bass and brings the note's body up a touch; lookahead lets the cut land on the first edge",
        values: &[
            ("attack", -45.0),
            ("sustain", 10.0),
            ("attack_time", 10.0),
            ("sustain_time", 300.0),
            ("lookahead", 1.5),
        ],
    },
    Preset {
        name: "Plucky Bass",
        description: "More definition at the start of each bass note and a shorter tail, so lines sit tighter against the kick",
        values: &[
            ("attack", 40.0),
            ("sustain", -30.0),
            ("attack_time", 30.0),
            ("sustain_time", 250.0),
        ],
    },
    Preset {
        name: "More Room",
        description: "Holds the decay of each hit up so the room, the reverb or a cymbal's wash rings on longer",
        values: &[
            ("sustain", 60.0),
            ("attack_time", 20.0),
            ("sustain_time", 600.0),
        ],
    },
];

/// The parameters a preset doesn't set itself: input and output gain and mix, which belong to
/// how the plugin sits in the session, and stereo link, which depends on the source.
pub const KEPT: [&str; 4] = ["input", "output", "mix", "link"];

impl Preset {
    /// The normalized value this preset gives the parameter, or `None` for one it keeps.
    ///
    /// # Safety
    ///
    /// `param` must point into parameters that are still alive.
    pub unsafe fn target(&self, id: &str, param: ParamPtr) -> Option<f32> {
        if KEPT.contains(&id) {
            return None;
        }
        unsafe {
            Some(match self.values.iter().find(|(i, _)| *i == id) {
                Some(&(_, plain)) => param.preview_normalized(plain),
                None => param.default_normalized_value(),
            })
        }
    }

    /// Whether every parameter matches this preset.
    pub fn matches(&self, params: &dyn Params) -> bool {
        params.param_map().into_iter().all(|(id, ptr, _)| unsafe {
            self.target(&id, ptr)
                .is_none_or(|t| (ptr.unmodulated_normalized_value() - t).abs() < 1e-4)
        })
    }

    /// Sets every parameter through the host, as one gesture per parameter.
    pub fn apply(&self, params: &dyn Params, gui: &GuiContext) {
        for (id, ptr, _) in params.param_map() {
            unsafe {
                if let Some(t) = self.target(&id, ptr) {
                    gui.raw_begin_set_parameter(ptr);
                    gui.raw_set_parameter_normalized(ptr, t);
                    gui.raw_end_set_parameter(ptr);
                }
            }
        }
    }
}

/// The preset the parameters match, if any.
pub fn current(params: &dyn Params) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.matches(params))
}
