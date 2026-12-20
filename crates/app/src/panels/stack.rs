//! The left panel: the processing chain as a stack of step cards.

use game_toolkit::prelude::egui::{self, RichText, Sense};
use seamsmith_core::{NodeId, Op};

use super::{card, section};
use crate::document::Document;
use crate::theme;

/// What a step card's buttons asked for.
#[derive(Clone, Copy)]
enum Edit {
    /// Select the step.
    Select(NodeId),
    /// Flip the step's bypass flag.
    ToggleBypass(NodeId),
    /// Swap the step with the one before it.
    MoveUp(NodeId),
    /// Swap the step with the one after it.
    MoveDown(NodeId),
    /// Delete the step.
    Remove(NodeId),
}

/// Draw the stack and apply the user's edits to `doc`.
pub fn show(ui: &mut egui::Ui, doc: &mut Document) {
    section(ui, "Pipeline");
    let chain = doc.project.graph.chain();
    if chain.is_empty() {
        ui.label(RichText::new("Open or drop an image to start.").color(theme::MUTED));
        return;
    }

    let shown = doc.shown_node();
    let mut edit = None;
    egui::ScrollArea::vertical()
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for (position, &id) in chain.iter().enumerate() {
                let context = CardContext {
                    position,
                    len: chain.len(),
                    selected: shown == Some(id),
                };
                edit = step_card(ui, doc, id, &context).or(edit);
                ui.add_space(4.0);
            }

            ui.add_space(4.0);
            add_menu(ui, doc);
        });

    if let Some(edit) = edit {
        apply(doc, &chain, edit);
    }
}

/// Where a card sits in the chain.
struct CardContext {
    /// Index in the chain; 0 is the source.
    position: usize,
    /// Chain length.
    len: usize,
    /// The card's step is the shown one.
    selected: bool,
}

/// One step card; returns the edit its controls asked for.
fn step_card(ui: &mut egui::Ui, doc: &Document, id: NodeId, cx: &CardContext) -> Option<Edit> {
    let node = doc.project.graph.get(id)?;
    let mut edit = None;

    // The card senses clicks as a container: egui gives the buttons inside precedence. A
    // separate `ui.interact` over the card's rect after drawing would sit on top of them and
    // swallow their clicks.
    let sensing = egui::UiBuilder::new()
        .id_salt(("card", id))
        .sense(Sense::click());
    let response = ui.scope_builder(sensing, |ui| {
        card(cx.selected).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let number = RichText::new(format!("{}", cx.position))
                    .monospace()
                    .color(theme::ACCENT);
                ui.label(number);
                let title = RichText::new(node.op.label()).strong();
                ui.label(if node.bypass {
                    title.strikethrough().color(theme::MUTED)
                } else {
                    title
                });

                if cx.position > 0 {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        edit = step_buttons(ui, id, node.bypass, cx);
                    });
                }
            });
            ui.label(
                RichText::new(subtitle(doc, &node.op))
                    .small()
                    .color(theme::MUTED),
            );
        })
    });

    edit.or(response.response.clicked().then_some(Edit::Select(id)))
}

/// The small icon buttons of a non-source card.
fn step_buttons(ui: &mut egui::Ui, id: NodeId, bypass: bool, cx: &CardContext) -> Option<Edit> {
    let small = |ui: &mut egui::Ui, text: &str, tip: &str, enabled: bool| {
        ui.add_enabled(
            enabled,
            egui::Button::new(RichText::new(text).small()).frame(false),
        )
        .on_hover_text(tip)
        .clicked()
    };

    let mut edit = None;
    if small(ui, "🗑", "Remove step", true) {
        edit = Some(Edit::Remove(id));
    }

    if small(ui, "⬇", "Move down", cx.position + 1 < cx.len) {
        edit = Some(Edit::MoveDown(id));
    }

    if small(ui, "⬆", "Move up", cx.position > 1) {
        edit = Some(Edit::MoveUp(id));
    }

    if small(ui, if bypass { "○" } else { "●" }, "Bypass on/off", true) {
        edit = Some(Edit::ToggleBypass(id));
    }

    edit
}

/// The second line of a card: the source file and size, or the op's description.
fn subtitle(doc: &Document, op: &Op) -> String {
    let Op::Source(slot) = op else {
        return op.description().into();
    };

    let index = slot.index as usize;
    let name = doc
        .source_paths
        .get(index)
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned());
    let size = doc.sources.get(index).map(|s| {
        let t = &s.texture;
        let maps: Vec<&str> = t.maps.keys().map(|c| c.label()).collect();
        let size = format!("{} × {}", t.color.width(), t.color.height());
        if maps.is_empty() {
            size
        } else {
            format!("{size} · + {}", maps.join(", "))
        }
    });
    match (name, size) {
        (Some(name), Some(size)) => format!("{name} · {size}"),
        _ => "not loaded".into(),
    }
}

/// The "add step" button with the op catalogue.
fn add_menu(ui: &mut egui::Ui, doc: &mut Document) {
    ui.menu_button(RichText::new("➕  Add step").color(theme::ACCENT), |ui| {
        for op in Op::chainable() {
            let response = ui.button(op.label()).on_hover_text(op.description());
            if response.clicked() {
                doc.add_step(op);
                ui.close();
            }
        }
    });
}

/// Carry out `edit` on the document.
fn apply(doc: &mut Document, chain: &[NodeId], edit: Edit) {
    let graph = &mut doc.project.graph;
    let position = |id| chain.iter().position(|&n| n == id);
    match edit {
        Edit::Select(id) => {
            doc.selected = Some(id);
            // Selecting changes what is shown, not the project.
            doc.revision += 1;
            return;
        }
        Edit::ToggleBypass(id) => {
            if let Some(node) = graph.get_mut(id) {
                node.bypass = !node.bypass;
            }
        }
        Edit::MoveUp(id) => {
            if let Some(p) = position(id).filter(|&p| p > 1)
                && graph.swap_ops(id, chain[p - 1])
            {
                doc.selected = Some(chain[p - 1]);
            }
        }
        Edit::MoveDown(id) => {
            if let Some(p) = position(id).filter(|&p| p + 1 < chain.len())
                && graph.swap_ops(id, chain[p + 1])
            {
                doc.selected = Some(chain[p + 1]);
            }
        }
        Edit::Remove(id) => {
            let before = position(id)
                .and_then(|p| p.checked_sub(1))
                .map(|p| chain[p]);
            if graph.chain_remove(id) {
                doc.selected = before;
            }
        }
    }

    doc.touch();
}
