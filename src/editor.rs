use crate::presets::{current, KEPT, PRESETS};
use crate::user_presets::{Factory, PresetMenu};
use crate::{Column, ShaperParams, Shared, TransientShaperPlugin, COLUMNS_PER_SECOND, HISTORY_COLUMNS};
use egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke, Vec2};
use nice_plug::{context::gui::GuiContext, editor::dpi::LogicalSize, prelude::*};
use nice_plug_egui::{
    create_egui_editor, resizable_window::ResizableWindow, EguiEditor, EguiEditorState,
    EguiNiceSettings, NiceEguiApp, RepaintNotifier,
};
use std::sync::atomic::Ordering;
use std::sync::Arc;

const BACKGROUND: Color32 = Color32::from_rgb(18, 22, 28);
const PANEL: Color32 = Color32::from_rgb(27, 34, 43);
const GRAPH: Color32 = Color32::from_rgb(13, 17, 23);
const GRID: Color32 = Color32::from_rgb(38, 46, 57);
const LABEL: Color32 = Color32::from_rgb(130, 142, 158);
const ACCENT: Color32 = Color32::from_rgb(72, 176, 235);
const INPUT: Color32 = Color32::from_rgb(70, 80, 94);
const BOOST: Color32 = Color32::from_rgb(90, 200, 120);
const CUT: Color32 = Color32::from_rgb(235, 120, 90);
const HOT: Color32 = Color32::from_rgb(230, 70, 60);

/// The waveform's dB scale runs from this at the centre line to 0 dBFS at the edges.
const WAVE_FLOOR_DB: f32 = -60.0;
/// The gain-change lane runs from +this at the top to −this at the bottom.
const GAIN_SPAN_DB: f32 = 24.0;
/// The level meters run from this to +6 dBFS.
const METER_FLOOR_DB: f32 = -60.0;
const METER_TOP_DB: f32 = 6.0;
/// How many seconds the display shows across its width.
const SPAN_SECONDS: f32 = 4.0;
/// The meters show the highest level of this many recent columns.
const METER_COLUMNS: usize = 10;
const SIDE_WIDTH: f32 = 170.0;

const WINDOW_SIZE: LogicalSize<f32> = LogicalSize::new(1000.0, 580.0);
const MIN_SIZE: LogicalSize<f32> = LogicalSize::new(800.0, 500.0);

pub type Editor = EguiEditor<ShaperEditor>;

pub fn default_state() -> Arc<EguiEditorState> {
    EguiEditorState::from_size(WINDOW_SIZE, 1.0)
}

pub fn create(
    editor_state: Arc<EguiEditorState>,
    params: Arc<ShaperParams>,
    shared: Arc<Shared>,
) -> Option<Editor> {
    create_egui_editor(
        editor_state,
        RepaintNotifier::new(),
        EguiNiceSettings::new()
            .with_resize_hint(ResizeHint::resizable().with_min_logical_size(MIN_SIZE)),
        ShaperEditor {
            presets: PresetMenu::new(
                TransientShaperPlugin::NAME,
                TransientShaperPlugin::CLAP_ID,
                &KEPT,
                params.user_preset.clone(),
            ),
            params,
            shared,
            gui: None,
            columns: vec![Column::default(); HISTORY_COLUMNS],
            written: 0,
            paused: false,
        },
    )
}

pub struct ShaperEditor {
    params: Arc<ShaperParams>,
    presets: PresetMenu,
    shared: Arc<Shared>,
    /// Only set while the window is open.
    gui: Option<GuiContext>,
    /// A copy of the history, oldest first.
    columns: Vec<Column>,
    written: u64,
    paused: bool,
}

impl ShaperEditor {
    fn take_history(&mut self) {
        if self.paused {
            return;
        }
        let Ok(history) = self.shared.history.lock() else {
            return;
        };
        if history.written == self.written {
            return;
        }
        self.written = history.written;
        let (newer, older) = history.columns.split_at(history.next);
        self.columns[..older.len()].copy_from_slice(older);
        self.columns[older.len()..].copy_from_slice(newer);
    }
}

impl NiceEguiApp for ShaperEditor {
    fn build(
        &mut self,
        ctx: egui::Context,
        gui: GuiContext,
        _frame: &mut nice_plug_egui::Frame,
    ) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        let mut style = (*ctx.global_style()).clone();
        style.visuals = egui::Visuals::dark();
        style.visuals.panel_fill = BACKGROUND;
        style.visuals.selection.bg_fill = ACCENT.gamma_multiply(0.6);
        ctx.set_global_style(style);
        self.presets.refresh();
        self.gui = Some(gui);
        Ok(())
    }

    fn editor_closed(&mut self) {
        self.gui = None;
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut nice_plug_egui::Frame) {
        let Some(gui) = self.gui.clone() else {
            return;
        };
        let setter = &gui.param_setter();
        ui.ctx().request_repaint();
        self.take_history();
        let params = self.params.clone();
        let params = &*params;

        ResizableWindow::new("resize")
            .min_size(Vec2::new(MIN_SIZE.width, MIN_SIZE.height))
            .show(ui, |ui| {
                egui::Frame::default().inner_margin(10.0).show(ui, |ui| {
                    top_bar(ui, &gui, setter, params, &mut self.paused, &mut self.presets);
                    ui.add_space(6.0);
                    knob_row(
                        ui,
                        setter,
                        &[
                            (&params.attack, "ATTACK", Knob::Bipolar),
                            (&params.sustain, "SUSTAIN", Knob::Bipolar),
                            (&params.attack_time, "ATTACK TIME", Knob::Plain),
                            (&params.sustain_time, "SUSTAIN TIME", Knob::Plain),
                            (&params.lookahead, "LOOKAHEAD", Knob::Plain),
                        ],
                    );
                    ui.add_space(6.0);
                    knob_row(
                        ui,
                        setter,
                        &[
                            (&params.input, "INPUT", Knob::Bipolar),
                            (&params.output, "OUTPUT", Knob::Bipolar),
                            (&params.mix, "MIX", Knob::Plain),
                            (&params.link, "LINK", Knob::Plain),
                        ],
                    );
                    ui.add_space(8.0);

                    let full = ui.available_rect_before_wrap();
                    let side = Rect::from_min_max(
                        Pos2::new(full.right() - SIDE_WIDTH, full.top()),
                        full.max,
                    );
                    let graph =
                        Rect::from_min_max(full.min, Pos2::new(side.left() - 10.0, full.bottom()));
                    if ui
                        .allocate_rect(graph, Sense::click())
                        .clicked_by(egui::PointerButton::Middle)
                    {
                        self.paused = !self.paused;
                    }
                    let split = graph.top() + graph.height() * 0.62;
                    let wave = Rect::from_min_max(graph.min, Pos2::new(graph.right(), split - 4.0));
                    let lane = Rect::from_min_max(Pos2::new(graph.left(), split + 4.0), graph.max);
                    let shown =
                        ((SPAN_SECONDS * COLUMNS_PER_SECOND) as usize).min(self.columns.len());
                    let recent = &self.columns[self.columns.len() - shown..];
                    waveform(ui, wave, recent);
                    gain_lane(ui, lane, recent);
                    meters(
                        ui,
                        side,
                        &self.columns[self.columns.len() - METER_COLUMNS..],
                        &self.shared,
                    );
                });
            });
    }
}

fn set<P: Param>(setter: &ParamSetter, param: &P, value: P::Plain) {
    setter.begin_set_parameter(param);
    setter.set_parameter(param, value);
    setter.end_set_parameter(param);
}

fn top_bar(
    ui: &mut egui::Ui,
    gui: &GuiContext,
    setter: &ParamSetter,
    params: &ShaperParams,
    paused: &mut bool,
    presets: &mut PresetMenu,
) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("OPEN TRANSIENT SHAPER")
                .size(17.0)
                .strong()
                .color(Color32::from_gray(225)),
        );
        ui.add_space(16.0);
        let clip = params.clip.value();
        if ui
            .selectable_label(clip, "Clip")
            .on_hover_text("Soft-clips the output so boosted peaks never go over 0 dBFS")
            .clicked()
        {
            set(setter, &params.clip, !clip);
        }
        ui.add_space(20.0);
        ui.label(RichText::new("PRESET").color(LABEL));
        let factory: Vec<Factory> = PRESETS
            .iter()
            .map(|p| Factory {
                name: p.name,
                description: p.description,
            })
            .collect();
        let selected = current(params).and_then(|c| PRESETS.iter().position(|p| p.name == c.name));
        if let Some(preset) = presets
            .ui(ui, params, gui, &factory, selected)
            .and_then(|i| PRESETS.get(i))
        {
            preset.apply(params, gui);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .selectable_label(*paused, if *paused { "▶ Resume" } else { "⏸ Pause" })
                .on_hover_text("Freezes the display. Middle-click the graph to do the same.")
                .clicked()
            {
                *paused = !*paused;
            }
        });
    });
}

#[derive(Clone, Copy, PartialEq)]
enum Knob {
    /// The arc starts at the left.
    Plain,
    /// The arc starts at the top, for controls whose default is in the middle.
    Bipolar,
}

fn knob_row(ui: &mut egui::Ui, setter: &ParamSetter, knobs: &[(&FloatParam, &str, Knob)]) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 58.0), Sense::hover());
    ui.painter().rect_filled(rect, 6.0, PANEL);
    let cell = rect.width() / knobs.len() as f32;
    for (i, &(param, label, kind)) in knobs.iter().enumerate() {
        let area = Rect::from_min_size(
            Pos2::new(rect.left() + cell * i as f32 + 10.0, rect.top() + 7.0),
            Vec2::new(cell - 20.0, 44.0),
        );
        knob(ui, setter, param, label, area, kind);
    }
}

/// A knob with its name and value beside it. Drag up and down to turn it (hold Shift for fine
/// steps), double-click to reset it.
fn knob(
    ui: &mut egui::Ui,
    setter: &ParamSetter,
    param: &FloatParam,
    label: &str,
    area: Rect,
    kind: Knob,
) {
    let knob_rect = Rect::from_min_size(area.min, Vec2::splat(area.height()));
    let id = ui.scope_id().with(label);
    let response = ui.interact(knob_rect, id, Sense::click_and_drag());

    if response.double_clicked() {
        set(setter, param, param.default_plain_value());
    } else if response.drag_started() {
        setter.begin_set_parameter(param);
        let start = param.unmodulated_normalized_value();
        ui.data_mut(|d| d.insert_temp(id, start));
    } else if response.dragged() {
        // Accumulate the drag separately, since the parameter rounds to its step size.
        let fine = ui.input(|i| i.modifiers.shift);
        let delta = -response.drag_delta().y / if fine { 1000.0 } else { 200.0 };
        let normalized = ui.data_mut(|d| {
            let value = d.get_temp_mut_or(id, param.unmodulated_normalized_value());
            *value = (*value + delta).clamp(0.0, 1.0);
            *value
        });
        setter.set_parameter_normalized(param, normalized);
    }
    if response.drag_stopped() {
        setter.end_set_parameter(param);
    }

    let painter = ui.painter();
    let center = knob_rect.center();
    let radius = knob_rect.width() / 2.0 - 3.0;
    let (start, sweep) = (0.75 * std::f32::consts::PI, 1.5 * std::f32::consts::PI);
    let arc = |from: f32, to: f32| -> Vec<Pos2> {
        (0..=32)
            .map(|i| {
                let a = start + sweep * (from + (to - from) * i as f32 / 32.0);
                center + Vec2::angled(a) * radius
            })
            .collect()
    };
    let value = param.unmodulated_normalized_value();
    let origin = if kind == Knob::Bipolar { 0.5 } else { 0.0 };
    let color = match kind {
        Knob::Bipolar if value > 0.5 => BOOST,
        Knob::Bipolar if value < 0.5 => CUT,
        _ => ACCENT,
    };
    painter.add(Shape::line(arc(0.0, 1.0), Stroke::new(4.0_f32, GRID)));
    painter.add(Shape::line(arc(origin, value), Stroke::new(4.0_f32, color)));
    let hovered = response.hovered() || response.dragged();
    painter.circle_filled(
        center,
        radius - 6.0,
        Color32::from_gray(if hovered { 70 } else { 55 }),
    );
    let angle = start + sweep * value;
    painter.line_segment(
        [
            center + Vec2::angled(angle) * (radius - 14.0),
            center + Vec2::angled(angle) * (radius - 7.0),
        ],
        Stroke::new(3.0_f32, Color32::WHITE),
    );

    let text_x = knob_rect.right() + 8.0;
    painter.text(
        Pos2::new(text_x, area.center().y - 2.0),
        Align2::LEFT_BOTTOM,
        label,
        FontId::proportional(13.0),
        Color32::from_gray(225),
    );
    painter.text(
        Pos2::new(text_x, area.center().y + 2.0),
        Align2::LEFT_TOP,
        param.to_string(),
        FontId::proportional(13.0),
        LABEL,
    );
}

fn db(gain: f32) -> f32 {
    if gain <= 0.0 {
        -200.0
    } else {
        20.0 * gain.log10()
    }
}

/// How far from the centre line a level sits, from 0 at the floor to 1 at 0 dBFS.
fn wave_height(db: f32) -> f32 {
    ((db - WAVE_FLOOR_DB) / -WAVE_FLOOR_DB).clamp(0.0, 1.0)
}

/// The scrolling waveform: input in grey, output over it, both on a dB scale mirrored about the
/// centre, so a boosted attack sticks out above the input and a cut one sits inside it.
fn waveform(ui: &mut egui::Ui, rect: Rect, columns: &[Column]) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, GRAPH);
    let plot = rect.shrink2(Vec2::new(38.0, 6.0));
    let mid = plot.center().y;
    let half = plot.height() / 2.0;

    for level in [-48.0, -36.0, -24.0, -12.0, 0.0] {
        let h = wave_height(level) * half;
        for y in [mid - h, mid + h] {
            painter.line_segment(
                [Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
                Stroke::new(1.0, GRID),
            );
        }
        painter.text(
            Pos2::new(rect.left() + 4.0, mid - h),
            Align2::LEFT_CENTER,
            format!("{level:.0}"),
            FontId::proportional(11.0),
            LABEL,
        );
    }
    painter.line_segment(
        [Pos2::new(plot.left(), mid), Pos2::new(plot.right(), mid)],
        Stroke::new(1.0, GRID),
    );
    let dx = plot.width() / columns.len().max(1) as f32;
    let width = dx.max(1.0);
    for (i, column) in columns.iter().enumerate() {
        let x = plot.left() + (i as f32 + 0.5) * dx;
        let input = wave_height(db(column.input)) * half;
        let output = wave_height(db(column.output)) * half;
        // Draw the bigger one first, so both show.
        let mut bars = [(input, INPUT), (output, ACCENT)];
        if output > input {
            bars.swap(0, 1);
        }
        for (h, color) in bars {
            if h > 0.0 {
                painter.line_segment(
                    [Pos2::new(x, mid - h), Pos2::new(x, mid + h)],
                    Stroke::new(width, color),
                );
            }
        }
    }

    // The legend, over the bars on a backing box.
    let legend = Rect::from_min_max(
        Pos2::new(plot.right() - 104.0, rect.top() + 4.0),
        Pos2::new(plot.right(), rect.top() + 22.0),
    );
    painter.rect_filled(legend, 3.0, GRAPH.gamma_multiply(0.9));
    for (x, text, color) in [
        (legend.left() + 6.0, "input", INPUT.gamma_multiply(1.8)),
        (legend.left() + 50.0, "output", ACCENT),
    ] {
        painter.text(
            Pos2::new(x, legend.center().y),
            Align2::LEFT_CENTER,
            text,
            FontId::proportional(11.0),
            color,
        );
    }
}

/// The gain change over time: boosts up in green, cuts down in orange, about a 0 dB line.
fn gain_lane(ui: &mut egui::Ui, rect: Rect, columns: &[Column]) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, GRAPH);
    let plot = rect.shrink2(Vec2::new(38.0, 6.0));
    let mid = plot.center().y;
    let half = plot.height() / 2.0;
    let y_of = |gain_db: f32| mid - (gain_db / GAIN_SPAN_DB).clamp(-1.0, 1.0) * half;

    for level in [-GAIN_SPAN_DB, -12.0, 0.0, 12.0, GAIN_SPAN_DB] {
        let y = y_of(level);
        painter.line_segment(
            [Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
            Stroke::new(
                1.0,
                if level == 0.0 {
                    LABEL.gamma_multiply(0.6)
                } else {
                    GRID
                },
            ),
        );
        painter.text(
            Pos2::new(rect.left() + 4.0, y),
            Align2::LEFT_CENTER,
            if level > 0.0 {
                format!("+{level:.0}")
            } else {
                format!("{level:.0}")
            },
            FontId::proportional(11.0),
            LABEL,
        );
    }
    painter.text(
        Pos2::new(plot.right(), rect.top() + 4.0),
        Align2::RIGHT_TOP,
        "gain change (dB)",
        FontId::proportional(11.0),
        LABEL,
    );

    let dx = plot.width() / columns.len().max(1) as f32;
    let width = dx.max(1.0);
    for (i, column) in columns.iter().enumerate() {
        let x = plot.left() + (i as f32 + 0.5) * dx;
        if column.boost_db > 0.01 {
            painter.line_segment(
                [Pos2::new(x, mid), Pos2::new(x, y_of(column.boost_db))],
                Stroke::new(width, BOOST),
            );
        }
        if column.cut_db < -0.01 {
            painter.line_segment(
                [Pos2::new(x, mid), Pos2::new(x, y_of(column.cut_db))],
                Stroke::new(width, CUT),
            );
        }
    }
}

/// Input and output level meters, the gain change now, and the latency.
fn meters(ui: &mut egui::Ui, rect: Rect, recent: &[Column], shared: &Shared) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, PANEL);
    let input = recent.iter().fold(0.0f32, |a, c| a.max(c.input));
    let output = recent.iter().fold(0.0f32, |a, c| a.max(c.output));
    let boost = recent.iter().fold(0.0f32, |a, c| a.max(c.boost_db));
    let cut = recent.iter().fold(0.0f32, |a, c| a.min(c.cut_db));

    let top = rect.top() + 28.0;
    let bottom = rect.bottom() - 64.0;
    if bottom - top < 40.0 {
        return;
    }
    let level_y = |db: f32| {
        let t = ((db - METER_FLOOR_DB) / (METER_TOP_DB - METER_FLOOR_DB)).clamp(0.0, 1.0);
        bottom - t * (bottom - top)
    };
    let gain_mid = (top + bottom) / 2.0;
    let gain_y = |db: f32| gain_mid - (db / GAIN_SPAN_DB).clamp(-1.0, 1.0) * (bottom - top) / 2.0;

    let x0 = rect.left() + 34.0;
    let bar = 22.0;
    let gap = 14.0;
    let columns = [
        ("IN", x0),
        ("OUT", x0 + bar + gap),
        ("GAIN", x0 + 2.0 * (bar + gap)),
    ];
    for &(name, x) in &columns {
        let r = Rect::from_min_max(Pos2::new(x, top), Pos2::new(x + bar, bottom));
        painter.rect_filled(r, 2.0, GRAPH);
        painter.text(
            Pos2::new(r.center().x, top - 6.0),
            Align2::CENTER_BOTTOM,
            name,
            FontId::proportional(11.0),
            LABEL,
        );
    }
    // The dB scale for the level meters.
    for level in [6.0, 0.0, -12.0, -24.0, -36.0, -48.0, -60.0] {
        let y = level_y(level);
        painter.text(
            Pos2::new(x0 - 6.0, y),
            Align2::RIGHT_CENTER,
            format!("{level:.0}"),
            FontId::proportional(10.0),
            LABEL,
        );
    }
    for (level, x) in [(input, columns[0].1), (output, columns[1].1)] {
        let level_db = db(level);
        if level_db > METER_FLOOR_DB {
            let zero = level_y(0.0);
            let y = level_y(level_db);
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(x, y.max(zero)), Pos2::new(x + bar, bottom)),
                1.0,
                ACCENT,
            );
            if y < zero {
                painter.rect_filled(
                    Rect::from_min_max(Pos2::new(x, y), Pos2::new(x + bar, zero)),
                    1.0,
                    HOT,
                );
            }
        }
    }
    // The gain meter, both ways from 0 dB.
    let x = columns[2].1;
    painter.line_segment(
        [
            Pos2::new(x - 2.0, gain_mid),
            Pos2::new(x + bar + 2.0, gain_mid),
        ],
        Stroke::new(1.0, LABEL),
    );
    if boost > 0.01 {
        painter.rect_filled(
            Rect::from_min_max(Pos2::new(x, gain_y(boost)), Pos2::new(x + bar, gain_mid)),
            1.0,
            BOOST,
        );
    }
    if cut < -0.01 {
        painter.rect_filled(
            Rect::from_min_max(Pos2::new(x, gain_mid), Pos2::new(x + bar, gain_y(cut))),
            1.0,
            CUT,
        );
    }
    for level in [GAIN_SPAN_DB, 0.0, -GAIN_SPAN_DB] {
        painter.text(
            Pos2::new(x + bar + 4.0, gain_y(level)),
            Align2::LEFT_CENTER,
            if level > 0.0 {
                format!("+{level:.0}")
            } else {
                format!("{level:.0}")
            },
            FontId::proportional(10.0),
            LABEL,
        );
    }

    let shown = if boost >= -cut { boost } else { cut };
    painter.text(
        Pos2::new(rect.center().x, rect.bottom() - 42.0),
        Align2::CENTER_CENTER,
        format!("Gain {}{shown:.1} dB", if shown > 0.0 { "+" } else { "" }),
        FontId::proportional(13.0),
        Color32::from_gray(225),
    );
    let latency = shared.latency.load(Ordering::Relaxed);
    let ms = latency as f32 / shared.sample_rate.load(Ordering::Relaxed) * 1000.0;
    painter.text(
        Pos2::new(rect.center().x, rect.bottom() - 18.0),
        Align2::CENTER_CENTER,
        format!("Latency {ms:.1} ms ({latency} smp)"),
        FontId::proportional(12.0),
        LABEL,
    );
}
