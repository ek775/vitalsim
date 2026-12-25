//! Student-facing portable monitor. Display settings never change physiology.
mod capture;
mod instruments;
pub mod model;

use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke, Vec2,
};

use crate::physiology::{InputError, cardiac::ecg::Lead};
use model::{MonitorModel, Vitals, WaveHistory, WaveSample};

const SCREEN: Color32 = Color32::from_rgb(6, 14, 19);
const BEZEL: Color32 = Color32::from_rgb(26, 36, 46);
const BORDER: Color32 = Color32::from_rgb(46, 63, 73);
const MUTED: Color32 = Color32::from_rgb(149, 169, 180);
const GREEN: Color32 = Color32::from_rgb(99, 245, 139);
const BLUE: Color32 = Color32::from_rgb(91, 199, 255);
const RED: Color32 = Color32::from_rgb(255, 114, 132);
const AMBER: Color32 = Color32::from_rgb(245, 205, 103);
const POINTS_PER_MM: f32 = 4.0;
const MAX_TRACE_COLUMNS: usize = 2_048;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Gain {
    Five,
    Ten,
    Twenty,
}

impl Gain {
    fn label(self) -> &'static str {
        match self {
            Self::Five => "5 mm/mV",
            Self::Ten => "10 mm/mV",
            Self::Twenty => "20 mm/mV",
        }
    }

    fn points_per_mv(self) -> f32 {
        match self {
            Self::Five => 5.0 * POINTS_PER_MM,
            Self::Ten => 10.0 * POINTS_PER_MM,
            Self::Twenty => 20.0 * POINTS_PER_MM,
        }
    }
}

#[derive(Clone, Copy)]
enum Trace {
    Ecg(Lead),
    Capnography,
}

impl Trace {
    fn value(self, sample: &WaveSample) -> f64 {
        match self {
            Self::Ecg(lead) => sample.ecg_mv[lead as usize],
            Self::Capnography => sample.expired_co2_mmhg,
        }
    }

    fn color(self) -> Color32 {
        match self {
            Self::Ecg(_) => GREEN,
            Self::Capnography => AMBER,
        }
    }
}

pub struct MonitorApp {
    model: MonitorModel,
    initial: MonitorModel,
    last_tick: Instant,
    lead: Lead,
    speed_mm_s: u32,
    gain: Gain,
    grid: bool,
    about: bool,
    failure: Option<InputError>,
    capture_open: bool,
    capture_gain: Gain,
}

impl MonitorApp {
    pub fn new() -> Result<Self, InputError> {
        Ok(Self::from_model(MonitorModel::resting_demo()?))
    }

    pub fn from_model(model: MonitorModel) -> Self {
        Self {
            initial: model.clone(),
            model,
            last_tick: Instant::now(),
            lead: Lead::II,
            speed_mm_s: 25,
            gain: Gain::Ten,
            grid: true,
            about: false,
            failure: None,
            capture_open: false,
            capture_gain: Gain::Ten,
        }
    }

    fn reset(&mut self) {
        self.model = self.initial.clone();
        self.failure = None;
        self.capture_open = false;
        self.last_tick = Instant::now();
        tracing::info!("Monitor reset to preconditioned initial scenario");
    }

    fn toggle_pause(&mut self) {
        if self.failure.is_none() {
            self.model.set_paused(!self.model.paused());
            tracing::info!(paused = self.model.paused(), "Monitor pause state changed");
        }
        self.last_tick = Instant::now();
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        if !ui.ctx().egui_wants_keyboard_input() {
            if ui.input(|input| input.key_pressed(egui::Key::Space)) {
                self.toggle_pause();
            }
            if ui.input(|input| input.key_pressed(egui::Key::R)) {
                self.reset();
            }
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(Color32::from_rgb(13, 20, 28)).inner_margin(18))
            .show(ui, |ui| {
                let height = (ui.available_height() - 230.0).clamp(390.0, 660.0);
                let width = ui.available_width().clamp(820.0, 1_400.0);
                egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                    ui.set_width(width);
                    egui::Frame::new()
                        .fill(BEZEL)
                        .stroke(Stroke::new(1.0, BORDER))
                        .corner_radius(18)
                        .inner_margin(18)
                        .show(ui, |ui| {
                            self.header(ui);
                            ui.add_space(12.0);
                            self.status(ui);
                            ui.add_space(12.0);
                            self.screen(ui, height);
                            ui.add_space(12.0);
                            self.controls(ui);
                            ui.add_space(10.0);
                            ui.label(RichText::new("TRAINING ONLY  |  Experimental physiology  |  Not for clinical use").color(AMBER).size(11.0));
                            ui.label(RichText::new("Raw ECG | Calculated SaO2 | Estimated capnography | NIBP cuff AUTO 5 min").color(MUTED).size(11.0));
                            if self.about {
                                ui.add_space(8.0);
                                ui.label("No clinical alarms. ECG defaults to fixed 10 mm/mV with a common gain across leads; raw amplitudes are not normalized. Screen millimeters and source voltages are not clinically calibrated. Capnography is an illustrative estimate from alveolar CO2 and breath phase, not measured expired gas or arterial PaCO2. ETCO2 is the duration-weighted expiratory plateau, not the whole-wave average.");
                                ui.label("NIBP is held between 12 s cuff cycles, five simulated minutes apart; its age is shown even after a failed cycle. Other measurements expire when stale. The scenario is preconditioned for 30 s. Memory is limited to 12 s of live history and one 6 s ECG capture. Pause also stops acquisition timers.");
                                if self.model.variability_enabled() {
                                    ui.label("Seeded physiological variability is enabled. Configured distributions modulate actual autonomic drive, breathing, and stroke volume, not independent display noise. Reset replays the initial scenario and random state. These are teaching profiles, not fitted population statistics.");
                                } else {
                                    ui.label("Physiological variability is disabled. Reset replays the initial scenario inputs.");
                                }
                                if self.model.ecg_artifacts_enabled() {
                                    ui.label("Mild sensor artifacts (electrode noise, baseline wander, occasional motion) are applied to displayed ECG voltages from a seeded stream, matching typical real-monitor recordings. They never alter physiology; reset replays them.");
                                }
                            }
                        });
        self.capture_window(ui.ctx());
                });
            });
    }

    fn header(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("VitalSim")
                    .size(28.0)
                    .strong()
                    .color(Color32::WHITE),
            );
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("PORTABLE ECG MONITOR")
                        .size(12.0)
                        .strong()
                        .color(Color32::WHITE),
                );
                ui.label(
                    RichText::new("STUDENT VIEW  /  SIMULATED ADULT")
                        .size(10.0)
                        .color(MUTED),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(" SIMULATED ")
                        .color(AMBER)
                        .strong()
                        .background_color(SCREEN),
                );
            });
        });
    }

    fn status(&self, ui: &mut egui::Ui) {
        egui::Frame::new()
            .fill(SCREEN)
            .corner_radius(6)
            .inner_margin(8)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (status, color) = if self.failure.is_some() {
                        ("MODEL ERROR - RESET REQUIRED", RED)
                    } else if self.model.paused() {
                        ("PAUSED - MODEL STOPPED", AMBER)
                    } else if self.model.limited() {
                        ("LIVE - REAL-TIME LIMITED", AMBER)
                    } else {
                        ("LIVE  /  ECG CONNECTED", GREEN)
                    };
                    ui.colored_label(color, RichText::new(status).size(12.0).strong());
                    if let Some(error) = self.failure {
                        ui.label(RichText::new(error.to_string()).color(RED).size(11.0));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let seconds = self.model.output().elapsed.as_secs();
                        ui.label(
                            RichText::new(format!(
                                "SIM {:02}:{:02}:{:02}",
                                seconds / 3_600,
                                seconds / 60 % 60,
                                seconds % 60
                            ))
                            .monospace()
                            .color(MUTED),
                        );
                    });
                });
            });
    }

    fn screen(&self, ui: &mut egui::Ui, height: f32) {
        let width = ui.available_width();
        let vitals_width = 210.0;
        let trace_width = (width - vitals_width - 12.0).max(400.0);
        let row_height = (height - 24.0) / 4.0;
        let vitals = if self.failure.is_some() {
            Vitals::default()
        } else {
            self.model.vitals()
        };
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(trace_width, height),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    for trace in [
                        Trace::Ecg(self.lead),
                        Trace::Ecg(if self.lead == Lead::V1 {
                            Lead::V5
                        } else {
                            Lead::V1
                        }),
                        Trace::Capnography,
                    ] {
                        let (rect, _) = ui.allocate_exact_size(
                            Vec2::new(trace_width, (height - 16.0) / 3.0),
                            Sense::hover(),
                        );
                        self.trace(ui.painter(), rect, trace);
                    }
                },
            );
            ui.add_space(4.0);
            ui.allocate_ui_with_layout(
                Vec2::new(vitals_width, height),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    metric(
                        ui,
                        vitals_width,
                        row_height,
                        "HR",
                        number(vitals.heart_rate_bpm),
                        "bpm  |  electrical",
                        GREEN,
                    );
                    metric(
                        ui,
                        vitals_width,
                        row_height,
                        "O2 SAT",
                        number(vitals.saturation_percent),
                        "%  |  calculated SaO2",
                        BLUE,
                    );
                    let pressure = vitals.blood_pressure_mmhg.map_or_else(
                        || "--/--".to_owned(),
                        |[systolic, diastolic]| format!("{systolic:.0}/{diastolic:.0}"),
                    );
                    metric(
                        ui,
                        vitals_width,
                        row_height,
                        "NIBP",
                        pressure,
                        &self.cuff_status(),
                        RED,
                    );
                    metric(
                        ui,
                        vitals_width,
                        row_height,
                        "ETCO2",
                        vitals
                            .estimated_etco2_mmhg
                            .map_or_else(|| "--".to_owned(), |value| format!("{value:.1}")),
                        &format!(
                            "mmHg | RR {}/min | est",
                            number(vitals.respiratory_rate_bpm)
                        ),
                        AMBER,
                    );
                },
            );
        });
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    self.failure.is_none(),
                    egui::Button::new(if self.model.paused() {
                        "Resume [Space]"
                    } else {
                        "Pause [Space]"
                    })
                    .min_size(Vec2::new(116.0, 32.0)),
                )
                .clicked()
            {
                self.toggle_pause();
            }
            if ui.button("Reset [R]").clicked() {
                self.reset();
            }
            if ui
                .add_enabled(
                    self.failure.is_none()
                        && !self.model.paused()
                        && self.model.cuff().started.is_none(),
                    egui::Button::new("NIBP Now"),
                )
                .on_hover_text(
                    "Start a 12 s cuff cycle; subsequent automatic readings are 5 min apart.",
                )
                .clicked()
            {
                self.model.measure_nibp();
            }
            if ui
                .add_enabled(
                    self.model.capture().is_some()
                        || (self.failure.is_none() && !self.model.paused()),
                    egui::Button::new("12L ECG"),
                )
                .on_hover_text("Open the six-second, twelve-lead ECG capture window.")
                .clicked()
            {
                if self.model.capture().is_none() {
                    self.model.start_capture();
                }
                self.capture_open = true;
            }
            ui.separator();
            egui::ComboBox::from_id_salt("ecg_lead")
                .selected_text(format!("Lead {:?}", self.lead))
                .show_ui(ui, |ui| {
                    for lead in Lead::ALL {
                        ui.selectable_value(&mut self.lead, lead, format!("{lead:?}"));
                    }
                });
            egui::ComboBox::from_id_salt("ecg_sweep")
                .selected_text(format!("{} mm/s", self.speed_mm_s))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.speed_mm_s, 25, "25 mm/s");
                    ui.selectable_value(&mut self.speed_mm_s, 50, "50 mm/s");
                });
            egui::ComboBox::from_id_salt("ecg_gain")
                .selected_text(self.gain.label())
                .show_ui(ui, |ui| {
                    for gain in [Gain::Five, Gain::Ten, Gain::Twenty] {
                        ui.selectable_value(&mut self.gain, gain, gain.label());
                    }
                });
            ui.checkbox(&mut self.grid, "Grid");
            ui.toggle_value(&mut self.about, "Info");
            if ui.button("Exit").clicked() {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        });
    }

    fn cuff_status(&self) -> String {
        let cuff = self.model.cuff();
        let now = self.model.output().elapsed;
        if let Some(started) = cuff.started {
            let remaining = instruments::CUFF_CYCLE.saturating_sub(now.saturating_sub(started));
            format!("mmHg | CUFF {:.0}s", remaining.as_secs_f64().ceil())
        } else {
            let age = cuff.reading.map_or("--:--".to_owned(), |reading| {
                let age = now.saturating_sub(reading.measured_at).as_secs();
                format!("{:02}:{:02}", age / 60, age % 60)
            });
            if cuff.failed {
                format!("FAILED | last {age} ago")
            } else {
                format!("mmHg | {age} ago | AUTO 5m")
            }
        }
    }

    fn capture_window(&mut self, ctx: &egui::Context) {
        if !self.capture_open {
            return;
        }
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("twelve_lead_capture"),
            egui::ViewportBuilder::default()
                .with_title("VitalSim | 12-lead ECG Capture")
                .with_inner_size([1_320.0, 900.0])
                .with_min_inner_size([900.0, 650.0])
                .with_max_inner_size([1_920.0, 1_200.0]),
            |ui, _class| {
                if ui.input(|input| input.viewport().close_requested()) {
                    self.capture_open = false;
                    return;
                }
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.heading("12-lead ECG | six-second capture");
                    ui.horizontal_wrapped(|ui| {
                        let recording = self.model.capture().is_some_and(|capture| capture.recording());
                        if ui
                            .add_enabled(
                                !recording && !self.model.paused() && self.failure.is_none(),
                                egui::Button::new("New 6 s capture"),
                            )
                            .clicked()
                        {
                            self.model.start_capture();
                        }
                        egui::ComboBox::from_id_salt("paper_gain")
                            .selected_text(self.capture_gain.label())
                            .show_ui(ui, |ui| {
                                for gain in [Gain::Five, Gain::Ten, Gain::Twenty] {
                                    ui.selectable_value(&mut self.capture_gain, gain, gain.label());
                                }
                            });
                        if ui.button("Close capture").clicked() {
                            self.capture_open = false;
                        }
                        if self.model.paused() {
                            ui.colored_label(AMBER, "PAUSED - acquisition clock stopped");
                        }
                    });
                    if let Some(capture) = self.model.capture() {
                        ui.label(capture.status());
                        ui.label("Fixed common gain preserves relative amplitudes. Limb conduction is approximated; voltages are not clinically validated.");
                        egui::ScrollArea::both().show(ui, |ui| {
                            capture::paper(ui, capture, self.capture_gain);
                        });
                    }
                });
            },
        );
    }

    fn trace(&self, painter: &egui::Painter, rect: Rect, trace: Trace) {
        painter.rect_filled(rect, 6, SCREEN);
        let plot = Rect::from_min_max(
            rect.min + Vec2::new(10.0, 25.0),
            rect.max - Vec2::new(10.0, 20.0),
        );
        let painter = painter.with_clip_rect(rect);
        let pixels_per_second = self.speed_mm_s as f32 * POINTS_PER_MM;
        let window_seconds = (plot.width() / pixels_per_second).min(12.0);
        if self.grid {
            for index in 0..=(plot.width() / POINTS_PER_MM) as usize {
                let x = plot.left() + index as f32 * POINTS_PER_MM;
                let color = if index % 5 == 0 {
                    Color32::from_rgb(22, 43, 47)
                } else {
                    Color32::from_rgb(12, 27, 32)
                };
                painter.line_segment(
                    [Pos2::new(x, plot.top()), Pos2::new(x, plot.bottom())],
                    Stroke::new(0.5, color),
                );
            }
            for index in 0..=(plot.height() / POINTS_PER_MM) as usize {
                let y = plot.top() + index as f32 * POINTS_PER_MM;
                painter.line_segment(
                    [Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
                    Stroke::new(0.5, Color32::from_rgb(17, 34, 39)),
                );
            }
        }
        let now = self.model.output().elapsed;
        let (title, scale, center, factor) = match trace {
            Trace::Ecg(lead) => (
                format!("ECG {lead:?}"),
                self.gain.label().to_owned(),
                0.0,
                self.gain.points_per_mv(),
            ),
            Trace::Capnography => (
                "CAPNO / ETCO2".to_owned(),
                "0-60 mmHg | ESTIMATED".to_owned(),
                30.0,
                plot.height() / 70.0,
            ),
        };
        painter.text(
            rect.min + Vec2::new(10.0, 6.0),
            Align2::LEFT_TOP,
            title,
            FontId::monospace(12.0),
            trace.color(),
        );
        painter.text(
            Pos2::new(rect.right() - 10.0, rect.top() + 6.0),
            Align2::RIGHT_TOP,
            scale,
            FontId::monospace(10.0),
            MUTED,
        );
        let paths = trace_paths(
            self.model.history(),
            now,
            plot,
            pixels_per_second,
            |sample| (trace.value(sample) - center) as f32 * factor,
        );
        if paths
            .iter()
            .flatten()
            .any(|point| point.y < plot.top() || point.y > plot.bottom())
        {
            painter.text(
                Pos2::new(rect.left() + 10.0, rect.bottom() - 4.0),
                Align2::LEFT_BOTTOM,
                "OFF SCALE - LOWER GAIN",
                FontId::monospace(10.0),
                RED,
            );
        }
        for points in paths {
            if points.len() > 1 {
                painter
                    .with_clip_rect(plot)
                    .add(Shape::line(points, Stroke::new(1.4, trace.color())));
            }
        }
        let sweep = Sweep::new(now, plot.width(), pixels_per_second);
        let cursor_x = plot.left() + sweep.cursor;
        painter.with_clip_rect(plot).line_segment(
            [
                Pos2::new(cursor_x, plot.top()),
                Pos2::new(cursor_x, plot.bottom()),
            ],
            Stroke::new(1.0, BORDER),
        );
        painter.text(
            Pos2::new(rect.right() - 10.0, rect.bottom() - 4.0),
            Align2::RIGHT_BOTTOM,
            format!("{window_seconds:.1} s"),
            FontId::monospace(10.0),
            MUTED,
        );
    }
}

fn number(value: Option<f64>) -> String {
    value.map_or_else(|| "--".to_owned(), |value| format!("{value:.0}"))
}

fn metric(
    ui: &mut egui::Ui,
    width: f32,
    height: f32,
    title: &str,
    value: String,
    subtitle: &str,
    color: Color32,
) {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 6, SCREEN);
    painter.text(
        rect.min + Vec2::new(12.0, 10.0),
        Align2::LEFT_TOP,
        title,
        FontId::monospace(13.0),
        color,
    );
    let font_size = if title == "NIBP" {
        (height * 0.32).min(44.0)
    } else {
        (height * 0.44).min(58.0)
    };
    painter.text(
        Pos2::new(rect.left() + 12.0, rect.center().y + 3.0),
        Align2::LEFT_CENTER,
        &value,
        FontId::monospace(font_size),
        color,
    );
    painter.text(
        Pos2::new(rect.left() + 12.0, rect.bottom() - 10.0),
        Align2::LEFT_BOTTOM,
        subtitle,
        FontId::monospace(10.0),
        MUTED,
    );
    response.on_hover_text(format!("{title}: {value} {subtitle}"));
}

struct Sweep {
    period_seconds: f64,
    width: f32,
    cursor: f32,
}

impl Sweep {
    fn new(now: Duration, width: f32, pixels_per_second: f32) -> Self {
        let period_seconds = (width / pixels_per_second).min(12.0) as f64;
        Self {
            period_seconds,
            width,
            cursor: (now.as_secs_f64().rem_euclid(period_seconds) / period_seconds) as f32 * width,
        }
    }

    fn position(&self, elapsed: Duration) -> Option<f32> {
        let x = (elapsed.as_secs_f64().rem_euclid(self.period_seconds) / self.period_seconds)
            as f32
            * self.width;
        let ahead = (x - self.cursor).rem_euclid(self.width);
        let gap = 18.0_f32
            .max(self.width / MAX_TRACE_COLUMNS as f32 + 1.0)
            .min(self.width / 4.0);
        (ahead >= gap).then_some(x)
    }
}

/// Separate sweep segments prevent lines across the moving gap or the screen wrap.
fn trace_paths(
    history: &WaveHistory,
    now: Duration,
    rect: Rect,
    pixels_per_second: f32,
    value: impl Fn(&WaveSample) -> f32,
) -> [Vec<Pos2>; 2] {
    let sweep = Sweep::new(now, rect.width(), pixels_per_second);
    let columns = (rect.width().ceil() as usize).clamp(1, MAX_TRACE_COLUMNS);
    let mut extrema: Vec<Option<TraceBin>> = vec![None; columns];
    for sample in history.samples() {
        if sample.elapsed > now
            || now.saturating_sub(sample.elapsed).as_secs_f64() >= sweep.period_seconds
        {
            continue;
        }
        let Some(offset) = sweep.position(sample.elapsed) else {
            continue;
        };
        let x = rect.left() + offset;
        let point = Pos2::new(x, rect.center().y - value(sample));
        let column = (((x - rect.left()) / rect.width()) * columns as f32) as usize;
        include_extrema(&mut extrema[column.min(columns - 1)], point);
    }
    let mut paths = [Vec::with_capacity(columns * 4), Vec::new()];
    for bin in extrema.into_iter().flatten() {
        let side = usize::from(bin.first.x - rect.left() > sweep.cursor);
        append_extrema(&mut paths[side], bin);
    }
    paths
}

#[derive(Clone, Copy)]
struct TraceBin {
    first: Pos2,
    min: Pos2,
    max: Pos2,
    last: Pos2,
}

fn include_extrema(bin: &mut Option<TraceBin>, point: Pos2) {
    match bin {
        Some(bin) => {
            if point.y < bin.min.y {
                bin.min = point;
            }
            if point.y > bin.max.y {
                bin.max = point;
            }
            bin.last = point;
        }
        None => {
            *bin = Some(TraceBin {
                first: point,
                min: point,
                max: point,
                last: point,
            })
        }
    }
}

fn append_extrema(points: &mut Vec<Pos2>, bin: TraceBin) {
    let mut ordered = [bin.first, bin.min, bin.max, bin.last];
    if bin.min.x > bin.max.x {
        ordered.swap(1, 2);
    }
    for point in ordered {
        if points.last() != Some(&point) {
            points.push(point);
        }
    }
}

impl eframe::App for MonitorApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_tick);
        self.last_tick = now;
        if self.failure.is_none()
            && let Err(error) = self.model.advance_wall_time(elapsed)
        {
            tracing::error!(%error, "Physiology stopped; reset required");
            self.failure = Some(error);
        }
        if !self.model.paused() {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }
}

pub fn run(app: MonitorApp) -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1_180.0, 800.0])
            .with_min_inner_size([900.0, 650.0])
            .with_max_inner_size([1_920.0, 1_200.0]),
        ..Default::default()
    };
    eframe::run_native(
        "VitalSim | Student Monitor",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            Ok(Box::new(app))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trace_reduction_preserves_endpoints_and_turning_points_in_time_order() {
        let original = [
            Pos2::new(0.0, 0.0),
            Pos2::new(0.2, -1.0),
            Pos2::new(0.5, 1.0),
            Pos2::new(0.9, 0.0),
        ];
        let mut bin = None;
        for point in original {
            include_extrema(&mut bin, point);
        }
        let mut reduced = Vec::new();
        append_extrema(&mut reduced, bin.unwrap());
        assert_eq!(reduced, original);
    }

    #[test]
    fn generated_scenario_preconditions_and_resets_its_own_baseline() {
        let mut patient = crate::physiology::scenarios::normal_sinus().unwrap();
        crate::interpreter::Scenario {
            explanation: "Tachycardia and faster breathing".into(),
            rhythm: Some("Sinus tachycardia".into()),
            respiratory_rate_bpm: Some(24.0),
            tidal_volume_l: None,
            inspired_o2_fraction: None,
            ..crate::interpreter::Scenario::default()
        }
        .apply(&mut patient)
        .unwrap();
        patient.set_breath_resolved_ventilation(true);
        let mut app = MonitorApp::from_model(MonitorModel::from_patient(patient).unwrap());
        assert!(!app.model.variability_enabled());
        assert!(app.model.vitals().heart_rate_bpm.unwrap() > 100.0);
        assert!((app.model.vitals().respiratory_rate_bpm.unwrap() - 24.0).abs() < 0.1);
        let initial = app.model.output();
        app.model
            .advance_wall_time(Duration::from_millis(100))
            .unwrap();
        assert!(app.model.output().elapsed > initial.elapsed);
        app.reset();
        assert_eq!(app.model.output(), initial);
        assert!(app.model.vitals().heart_rate_bpm.unwrap() > 100.0);
    }

    #[test]
    fn monitor_renders_at_supported_and_constrained_sizes_without_advancing_physiology() {
        let ctx = egui::Context::default();
        let mut app = MonitorApp::new().unwrap();
        let before = app.model.output();
        let vitals = app.model.vitals();
        let heart_rate = number(vitals.heart_rate_bpm);
        let co2 = format!("{:.1}", vitals.estimated_etco2_mmhg.unwrap());
        let [systolic, diastolic] = vitals.blood_pressure_mmhg.unwrap();
        let pressure = format!("{systolic:.0}/{diastolic:.0}");
        let respiration = format!(
            "mmHg | RR {}/min | est",
            number(vitals.respiratory_rate_bpm)
        );
        for size in [
            [1_180.0, 800.0],
            [900.0, 650.0],
            [640.0, 480.0],
            [1_920.0, 1_200.0],
        ] {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::from(size))),
                    ..Default::default()
                },
                |ui| app.show(ui),
            );
            output.textures_delta.clear();
            assert!(!output.shapes.is_empty());
            assert!(output.shapes.len() < 5_000);
            if size[0] >= 900.0 {
                for label in [
                    "HR",
                    "O2 SAT",
                    "NIBP",
                    "ETCO2",
                    "SIMULATED",
                    "10 mm/mV",
                    &heart_rate,
                    &co2,
                    &pressure,
                    &respiration,
                ] {
                    assert!(
                        output.shapes.iter().any(|paint| {
                            if let Shape::Text(text) = &paint.shape {
                                text.galley.job.text.trim() == label
                                    && paint
                                        .clip_rect
                                        .contains_rect(paint.shape.visual_bounding_rect())
                            } else {
                                false
                            }
                        }),
                        "{label} is missing or clipped at {size:?}"
                    );
                }
            }
            let meshes = ctx.tessellate(output.shapes, output.pixels_per_point);
            assert!(!meshes.is_empty());
            assert_eq!(app.model.output(), before);
        }
        app.model
            .advance_wall_time(Duration::from_millis(100))
            .unwrap();
        let first_advance = app.model.output();
        app.toggle_pause();
        app.failure = Some(InputError {
            field: "test_failure",
        });
        app.reset();
        assert_eq!(app.model.output(), before);
        assert!(!app.model.paused());
        assert!(app.failure.is_none());
        app.model
            .advance_wall_time(Duration::from_millis(100))
            .unwrap();
        assert_eq!(app.model.output(), first_advance);
        app.reset();
        app.model.start_capture();
        app.capture_open = true;
        let mut first = ctx.run_ui(Default::default(), |ui| app.show(ui));
        first.textures_delta.clear();
        let mut output = ctx.run_ui(Default::default(), |ui| app.show(ui));
        output.textures_delta.clear();
        assert_eq!(app.model.output(), before);
        assert!(output.shapes.iter().any(|paint| {
            matches!(&paint.shape, Shape::Text(text) if text.galley.job.text.contains("six-second capture"))
        }));
        app.reset();
        assert!(!app.capture_open);
        assert!(app.model.capture().is_none());
    }

    #[test]
    fn display_reduction_is_bounded_even_for_very_wide_viewports() {
        let app = MonitorApp::new().unwrap();
        let paths = trace_paths(
            app.model.history(),
            app.model.output().elapsed,
            Rect::from_min_size(Pos2::ZERO, Vec2::new(100_000.0, 100.0)),
            100.0,
            |sample| sample.ecg_mv[Lead::II as usize] as f32,
        );
        assert!(paths.iter().map(Vec::len).sum::<usize>() <= MAX_TRACE_COLUMNS * 4);
        assert!(
            paths
                .iter()
                .flatten()
                .all(|point| point.x.is_finite() && point.y.is_finite())
        );
        for width in [600.0, 100_000.0] {
            let now = app.model.output().elapsed;
            let sweep = Sweep::new(now, width, 100.0);
            let paths = trace_paths(
                app.model.history(),
                now,
                Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 100.0)),
                100.0,
                |_| 0.0,
            );
            for (side, path) in paths.iter().enumerate() {
                assert!(path.windows(2).all(|pair| pair[0].x <= pair[1].x));
                assert!(path.iter().all(|point| {
                    if side == 0 {
                        point.x <= sweep.cursor
                    } else {
                        point.x > sweep.cursor
                    }
                }));
            }
        }
    }

    #[test]
    fn sweep_keeps_existing_samples_stationary_and_wraps_the_refresh_gap() {
        let sample = Duration::from_secs(1);
        let first = Sweep::new(Duration::from_secs(2), 600.0, 100.0);
        let second = Sweep::new(Duration::from_secs(3), 600.0, 100.0);
        assert_eq!(first.position(sample), Some(100.0));
        assert_eq!(first.position(sample), second.position(sample));
        assert!(second.cursor > first.cursor);
        assert_eq!(second.position(Duration::from_millis(3_050)), None);
        let wrapped_gap = Sweep::new(Duration::from_millis(5_950), 600.0, 100.0);
        assert_eq!(wrapped_gap.position(Duration::from_millis(50)), None);
        assert!((wrapped_gap.position(Duration::from_millis(200)).unwrap() - 20.0).abs() < 1e-4);
        let next_cycle = Sweep::new(Duration::from_millis(6_050), 600.0, 100.0);
        assert!(next_cycle.cursor < wrapped_gap.cursor);
        assert_eq!(next_cycle.position(sample), Some(100.0));
    }

    #[test]
    fn pink_paper_renders_all_simultaneous_leads_at_fixed_gains() {
        let app = MonitorApp::new().unwrap();
        let before = app.model.output();
        let mut samples = app.model.history().samples();
        let started = samples.next().unwrap().elapsed;
        let mut capture = capture::EcgCapture::new(started);
        for sample in samples.take(capture::CAPTURE_SAMPLES) {
            capture.push(sample.elapsed, sample.ecg_mv);
        }
        let ctx = egui::Context::default();
        for gain in [app.capture_gain, Gain::Five, Gain::Twenty] {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1_320.0, 3_000.0))),
                    ..Default::default()
                },
                |ui| capture::paper(ui, &capture, gain),
            );
            output.textures_delta.clear();
            for lead in Lead::ALL {
                assert!(
                    output.shapes.iter().any(|paint| {
                        matches!(&paint.shape, Shape::Text(text)
                        if text.galley.job.text == format!("{lead:?}   {}", gain.label()))
                    }),
                    "missing lead {lead:?}"
                );
            }
            assert!(output.shapes.len() < 5_000);
            for paint in &output.shapes {
                if let Shape::Path(path) = &paint.shape
                    && path.points.len() > 100
                {
                    assert!(
                        path.points
                            .iter()
                            .all(|point| paint.clip_rect.contains(*point)),
                        "normal ECG clipped at {}",
                        gain.label()
                    );
                }
            }
            assert!(
                !ctx.tessellate(output.shapes, output.pixels_per_point)
                    .is_empty()
            );
        }
        let mut calibration = capture::EcgCapture::new(Duration::ZERO);
        for tick in 1..=capture::CAPTURE_SAMPLES {
            calibration.push(
                Duration::from_millis(tick as u64),
                [
                    0.25, 0.5, 0.25, -0.375, 0.0, 0.375, 0.25, 0.5, 0.0, 0.0, 0.0, 0.0,
                ],
            );
        }
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1_320.0, 3_000.0))),
                ..Default::default()
            },
            |ui| capture::paper(ui, &calibration, app.capture_gain),
        );
        output.textures_delta.clear();
        let deflections: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|paint| match &paint.shape {
                Shape::Path(path) if path.points.len() > 100 => {
                    Some(paint.clip_rect.center().y - path.points[0].y)
                }
                _ => None,
            })
            .collect();
        // 0.25 mV spans 2.5 mm (10 points), identically in limb and chest leads.
        let expected = [
            10.0, 10.0, 20.0, 20.0, 10.0, 0.0, -15.0, 0.0, 0.0, 0.0, 15.0, 0.0,
        ];
        assert_eq!(deflections.len(), expected.len());
        for (actual, expected) in deflections.into_iter().zip(expected) {
            assert!((actual - expected).abs() < 1e-4, "{actual} vs {expected}");
        }
        assert_eq!(app.model.output(), before);
    }
}
