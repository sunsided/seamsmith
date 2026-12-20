//! The status bar: last message, image size, evaluation time and progress.

use std::time::Duration;

use game_toolkit::prelude::egui::{self, RichText};

use crate::theme;

/// What the status bar shows.
pub struct Status<'a> {
    /// The last message; errors start with `"Error"`.
    pub message: &'a str,
    /// Size of the shown image, if any.
    pub size: Option<(usize, usize)>,
    /// Time the last evaluation took.
    pub elapsed: Option<Duration>,
    /// An evaluation is running.
    pub busy: bool,
}

/// Draw the status bar.
pub fn show(ui: &mut egui::Ui, status: &Status<'_>) {
    ui.horizontal(|ui| {
        let colour = if status.message.starts_with("Error") {
            theme::BAD
        } else {
            theme::MUTED
        };
        ui.label(RichText::new(status.message).small().color(colour));

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if status.busy {
                ui.add(egui::Spinner::new().size(12.0).color(theme::ACCENT));
                ui.label(RichText::new("evaluating").small().color(theme::ACCENT));
            } else if let Some(elapsed) = status.elapsed {
                ui.label(
                    RichText::new(format!("{:.0} ms", elapsed.as_secs_f64() * 1000.0))
                        .small()
                        .color(theme::MUTED),
                );
            }

            if let Some((w, h)) = status.size {
                ui.label(
                    RichText::new(format!("{w} × {h}"))
                        .small()
                        .color(theme::MUTED),
                );
            }
        });
    });
}
