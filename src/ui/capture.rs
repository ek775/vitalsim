use std::time::Duration;

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, Vec2};

use crate::physiology::cardiac::ecg::Lead;

use super::{Gain, POINTS_PER_MM};

pub const CAPTURE_DURATION: Duration = Duration::from_secs(6);
pub const CAPTURE_SAMPLES: usize = 6_000;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct EcgFrame {
    pub elapsed: Duration,
    pub leads_mv: [f64; 12],
}

/// One simultaneous six-second acquisition; a new recording replaces the old one.
#[derive(Clone)]
pub struct EcgCapture {
    pub started: Duration,
    samples: Vec<EcgFrame>,
    interrupted: bool,
}

impl EcgCapture {
    pub fn new(started: Duration) -> Self {
        Self {
            started,
            samples: Vec::with_capacity(CAPTURE_SAMPLES),
            interrupted: false,
        }
    }

    pub fn samples(&self) -> &[EcgFrame] {
        &self.samples
    }

    pub fn recording(&self) -> bool {
        !self.interrupted && self.samples.len() < CAPTURE_SAMPLES
    }

    pub fn interrupt(&mut self) {
        if self.recording() {
            self.interrupted = true;
        }
    }

    pub fn push(&mut self, elapsed: Duration, leads_mv: [f64; 12]) {
        if self.recording() {
            self.samples.push(EcgFrame { elapsed, leads_mv });
        }
    }

    pub fn status(&self) -> String {
        let seconds = self.samples.len() as f64 / 1_000.0;
        if self.interrupted {
            format!("INTERRUPTED at {seconds:.1} s - incomplete, reset required")
        } else if self.recording() {
            format!("RECORDING {seconds:.1} / 6.0 s of simulated time")
        } else {
            "COMPLETE - frozen six-second simultaneous acquisition".to_owned()
        }
    }
}

pub fn paper(ui: &mut egui::Ui, capture: &EcgCapture, gain: Gain) {
    const PAPER: Color32 = Color32::from_rgb(255, 237, 241);
    const INK: Color32 = Color32::from_rgb(62, 24, 34);
    let plot_width = 25.0 * POINTS_PER_MM * CAPTURE_DURATION.as_secs_f32();
    egui::Frame::new()
        .fill(PAPER)
        .inner_margin(12)
        .show(ui, |ui| {
            ui.set_width(plot_width * 2.0 + 28.0);
            ui.colored_label(
                INK,
                "VitalSim | SIMULATED 12-LEAD ECG | 6 s per lead | simultaneous",
            );
            ui.colored_label(
                INK,
                format!(
                    "Start: {:.3} s   |   25 mm/s   |   {}   |   raw, unfiltered ECG",
                    capture.started.as_secs_f64(),
                    gain.label()
                ),
            );
            for row in 0..6 {
                ui.horizontal(|ui| {
                    for lead in [Lead::ALL[row], Lead::ALL[row + 6]] {
                        let plot_height = 4.0 * gain.points_per_mv();
                        let (rect, _) = ui.allocate_exact_size(
                            Vec2::new(plot_width + 10.0, plot_height + 32.0),
                            Sense::hover(),
                        );
                        let plot = Rect::from_min_size(
                            rect.min + Vec2::new(4.0, 24.0),
                            Vec2::new(plot_width, plot_height),
                        );
                        let painter = ui.painter().with_clip_rect(plot);
                        for index in 0..=(plot.width() / POINTS_PER_MM) as usize {
                            let x = plot.left() + index as f32 * POINTS_PER_MM;
                            painter.line_segment(
                                [Pos2::new(x, plot.top()), Pos2::new(x, plot.bottom())],
                                grid_stroke(index),
                            );
                        }
                        for index in 0..=(plot.height() / POINTS_PER_MM) as usize {
                            let y = plot.top() + index as f32 * POINTS_PER_MM;
                            painter.line_segment(
                                [Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
                                grid_stroke(index),
                            );
                        }
                        let factor = gain.points_per_mv();
                        let label = format!("{lead:?}   {}", gain.label());
                        ui.painter().text(
                            rect.min + Vec2::new(4.0, 2.0),
                            Align2::LEFT_TOP,
                            label,
                            FontId::monospace(12.0),
                            INK,
                        );
                        // Keep column endpoints and extrema in chronological order.
                        let mut bins: Vec<Option<super::TraceBin>> =
                            vec![None; plot_width as usize + 1];
                        for frame in capture.samples() {
                            let x = frame.elapsed.saturating_sub(capture.started).as_secs_f32()
                                * 25.0
                                * POINTS_PER_MM;
                            let point = Pos2::new(
                                plot.left() + x,
                                plot.center().y - frame.leads_mv[lead as usize] as f32 * factor,
                            );
                            let column = (x as usize).min(bins.len() - 1);
                            super::include_extrema(&mut bins[column], point);
                        }
                        let mut points = Vec::with_capacity(bins.len() * 4);
                        for pair in bins.into_iter().flatten() {
                            super::append_extrema(&mut points, pair);
                        }
                        if points.len() > 1 {
                            painter.add(Shape::line(points, Stroke::new(1.0, INK)));
                        }
                    }
                });
            }
            ui.colored_label(
                INK,
                "Logical screen millimeters; not calibrated for printing or diagnosis.",
            );
        });
}

fn grid_stroke(index: usize) -> Stroke {
    if index.is_multiple_of(5) {
        Stroke::new(0.8, Color32::from_rgb(221, 130, 151))
    } else {
        Stroke::new(0.4, Color32::from_rgb(244, 191, 203))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completed_capture_freezes_and_replacement_has_fixed_capacity() {
        let mut capture = EcgCapture::new(Duration::from_secs(30));
        let capacity = capture.samples.capacity();
        for tick in 1..=100_000 {
            capture.push(
                Duration::from_secs(30) + Duration::from_millis(tick),
                [tick as f64; 12],
            );
        }
        assert!(!capture.recording());
        assert_eq!(capture.samples.len(), CAPTURE_SAMPLES);
        assert_eq!(capture.samples.capacity(), capacity);
        assert_eq!(
            capture.samples.last().unwrap().elapsed - capture.started,
            CAPTURE_DURATION
        );
        let last = *capture.samples.last().unwrap();
        capture.push(Duration::from_secs(200), [0.0; 12]);
        assert_eq!(*capture.samples.last().unwrap(), last);
        capture = EcgCapture::new(Duration::from_secs(200));
        assert!(capture.recording());
        assert!(capture.samples.is_empty());
        assert_eq!(capture.samples.capacity(), capacity);
        capture.interrupt();
        capture.push(Duration::from_secs(201), [0.0; 12]);
        assert!(capture.samples.is_empty());
        assert!(capture.status().starts_with("INTERRUPTED"));
    }
}
