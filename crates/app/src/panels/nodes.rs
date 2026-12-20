//! The node editor: the whole op graph on an egui-snarl canvas.
//!
//! The project's [`Graph`] stays the source of truth. The [`Snarl`] is a view of it, rebuilt
//! whenever the graph's structure (nodes and wiring) changes; edits made on the canvas go to
//! the graph, and node positions are copied back into it after every frame.
//!
//! ```mermaid
//! flowchart LR
//!     G[Graph] -->|structure changed| R[rebuild Snarl]
//!     R --> S[SnarlWidget]
//!     S -->|connect, delete, add| G
//!     S -->|positions| G
//! ```

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;

use egui::emath::TSTransform;
use egui::{Color32, Pos2, Rect, RichText, Stroke};
use egui_snarl::ui::{PinInfo, SnarlStyle, SnarlViewer, SnarlWidget};
use egui_snarl::{InPin, InPinId, OutPin, OutPinId, Snarl};
use seamsmith_core::ops::SourceSlot;
use seamsmith_core::{Graph, NodeId, Op};

use super::Action;
use crate::document::Document;
use crate::theme;

/// Horizontal spacing of automatically placed nodes, in canvas units.
const COLUMN: f32 = 300.0;

/// Vertical spacing of automatically placed nodes.
const ROW: f32 = 120.0;

/// The canvas and its mapping to graph nodes.
#[derive(Default)]
pub struct NodeEditor {
    /// The canvas; each snarl node holds the graph node it shows.
    snarl: Snarl<NodeId>,
    /// Hash of the graph structure the canvas was built from.
    structure: Option<u64>,
    /// Graph node to canvas node.
    lookup: HashMap<NodeId, egui_snarl::NodeId>,
    /// The project file the canvas was last centred for; `None` before the first centring.
    #[expect(
        clippy::option_option,
        reason = "never centred differs from centred for an untitled document"
    )]
    centred_for: Option<Option<PathBuf>>,
    /// Screen area the canvas covered last frame; `None` before the first frame.
    canvas: Option<Rect>,
}

impl NodeEditor {
    /// Draw the canvas and apply the user's edits to `doc`.
    pub fn show(&mut self, ui: &mut egui::Ui, doc: &mut Document, actions: &mut Vec<Action>) {
        self.sync(&mut doc.project.graph);

        let shown = doc.shown_node();
        let names = source_names(doc);
        let recentre = self
            .canvas
            .filter(|_| self.centred_for.as_ref() != Some(&doc.path));
        if recentre.is_some() {
            self.centred_for = Some(doc.path.clone());
        }

        let mut viewer = Viewer {
            graph: &mut doc.project.graph,
            selected: &mut doc.selected,
            shown,
            names: &names,
            actions,
            edited: false,
            reselected: false,
            pixels_per_point: ui.ctx().pixels_per_point(),
            recentre,
        };
        SnarlWidget::new()
            .id_salt("graph")
            .style(style())
            .show(&mut self.snarl, &mut viewer, ui);
        // The widget's own response spans the infinite canvas; the panel's used area is the
        // part on screen.
        self.canvas = Some(ui.min_rect());

        let (edited, reselected) = (viewer.edited, viewer.reselected);
        let moved = self.store_positions(&mut doc.project.graph);
        if edited {
            doc.touch();
        } else if reselected {
            // Selecting changes what is shown, not the project.
            doc.revision += 1;
        }

        if moved {
            doc.dirty = true;
        }
    }

    /// Rebuild the canvas if the graph's nodes or wiring changed since the last frame.
    fn sync(&mut self, graph: &mut Graph) {
        let structure = structure_hash(graph);
        if self.structure == Some(structure) {
            return;
        }

        place_unpositioned(graph);
        self.snarl = Snarl::new();
        self.lookup.clear();
        for node in &graph.nodes {
            let [x, y] = node.position.unwrap_or_default();
            let id = self.snarl.insert_node(Pos2::new(x, y), node.id);
            self.lookup.insert(node.id, id);
        }

        for node in &graph.nodes {
            for (slot, input) in node.inputs.iter().enumerate() {
                let (Some(input), Some(&to)) = (input, self.lookup.get(&node.id)) else {
                    continue;
                };

                if let Some(&from) = self.lookup.get(input) {
                    self.snarl.connect(
                        OutPinId {
                            node: from,
                            output: 0,
                        },
                        InPinId {
                            node: to,
                            input: slot,
                        },
                    );
                }
            }
        }

        self.structure = Some(structure);
    }

    /// Copy canvas positions into the graph; returns whether any moved.
    fn store_positions(&self, graph: &mut Graph) -> bool {
        let mut moved = false;
        for (pos, &id) in self.snarl.nodes_pos_ids().map(|(_, pos, id)| (pos, id)) {
            if let Some(node) = graph.get_mut(id) {
                let new = Some([pos.x, pos.y]);
                moved |= node.position != new;
                node.position = new;
            }
        }

        moved
    }
}

/// The canvas's look, in the editor's palette.
fn style() -> SnarlStyle {
    let mut style = SnarlStyle::new();
    style.pin_size = Some(9.0);
    style.wire_width = Some(2.0);
    style.collapsible = Some(false);
    // The canvas layer is transformed after text is rasterised: zooming in past 1:1 would
    // stretch the glyphs and blur them, so the canvas only zooms out.
    style.min_scale = Some(0.35);
    style.max_scale = Some(1.0);
    style.node_frame = Some(
        egui::Frame::new()
            .fill(theme::CARD)
            .stroke(Stroke::new(1.0, Color32::from_rgb(0x2A, 0x2F, 0x3A)))
            .corner_radius(8)
            .inner_margin(egui::Margin::symmetric(8, 6)),
    );
    style.bg_frame = Some(egui::Frame::new().fill(theme::CANVAS));
    style
}

/// Centre of the canvas nodes' extent, allowing for the size of a card; the origin if there
/// are none.
fn nodes_centre(snarl: &Snarl<NodeId>) -> egui::Vec2 {
    /// Rough size of a node card, in canvas units.
    const CARD: egui::Vec2 = egui::vec2(240.0, 60.0);

    let corners = snarl
        .nodes_pos_ids()
        .flat_map(|(_, pos, _)| [pos, pos + CARD]);
    let extent = Rect::from_points(&corners.collect::<Vec<_>>());
    if extent.is_finite() {
        extent.center().to_vec2()
    } else {
        egui::Vec2::ZERO
    }
}

/// Hash of every node's id and inputs.
fn structure_hash(graph: &Graph) -> u64 {
    let mut hasher = DefaultHasher::new();
    for node in &graph.nodes {
        node.id.hash(&mut hasher);
        node.inputs.hash(&mut hasher);
    }

    hasher.finish()
}

/// Give nodes without a position one: a column per distance from the sources.
fn place_unpositioned(graph: &mut Graph) {
    let depth: HashMap<NodeId, usize> = graph
        .nodes
        .iter()
        .map(|n| (n.id, depth_of(graph, n.id, 0)))
        .collect();
    let mut per_column: HashMap<usize, usize> = HashMap::new();
    for node in &mut graph.nodes {
        let column = depth[&node.id];
        let row = per_column.entry(column).or_default();
        if node.position.is_none() {
            #[expect(clippy::cast_precision_loss, reason = "small graph sizes")]
            let pos = [column as f32 * COLUMN, *row as f32 * ROW];
            node.position = Some(pos);
        }

        *row += 1;
    }
}

/// Longest path from a source to `id`; guarded against cycles by `budget`.
fn depth_of(graph: &Graph, id: NodeId, budget: usize) -> usize {
    if budget > graph.nodes.len() {
        return 0;
    }

    graph
        .get(id)
        .into_iter()
        .flat_map(|n| n.inputs.iter().flatten())
        .map(|&input| depth_of(graph, input, budget + 1) + 1)
        .max()
        .unwrap_or(0)
}

/// File names of the loaded sources, by slot.
fn source_names(doc: &Document) -> Vec<String> {
    doc.source_paths
        .iter()
        .map(|p| {
            p.file_name().map_or_else(
                || p.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            )
        })
        .collect()
}

/// Bridges the canvas to the graph for one frame.
struct Viewer<'a> {
    /// The graph being edited.
    graph: &'a mut Graph,
    /// The document's selection.
    selected: &'a mut Option<NodeId>,
    /// The node the preview shows.
    shown: Option<NodeId>,
    /// Source file names by slot.
    names: &'a [String],
    /// Actions for the app (file dialogs).
    actions: &'a mut Vec<Action>,
    /// The graph changed in a way that needs re-evaluation.
    edited: bool,
    /// Only the selection changed.
    reselected: bool,
    /// Physical pixels per point, for snapping the canvas to whole pixels.
    pixels_per_point: f32,
    /// The canvas area, when a newly opened document should be centred in it at 1:1.
    recentre: Option<Rect>,
}

impl Viewer<'_> {
    /// The graph node a canvas node shows.
    fn node(snarl: &Snarl<NodeId>, id: egui_snarl::NodeId) -> NodeId {
        snarl[id]
    }

    /// Add `op` at canvas position `pos` and select it.
    fn add(&mut self, op: Op, pos: Pos2) {
        let id = self.graph.add(op, Vec::new());
        if let Some(node) = self.graph.get_mut(id) {
            node.position = Some([pos.x, pos.y]);
        }

        *self.selected = Some(id);
        self.edited = true;
    }
}

impl SnarlViewer<NodeId> for Viewer<'_> {
    /// Pan only by whole physical pixels, so text at 1:1 lands on the pixel grid and stays
    /// sharp.
    ///
    /// A newly opened document starts at 1:1, centred on its nodes: snarl's own first-frame
    /// fit zooms out to leave a margin, which minifies the text.
    fn current_transform(&mut self, to_global: &mut TSTransform, snarl: &mut Snarl<NodeId>) {
        if let Some(area) = self.recentre.take() {
            *to_global =
                TSTransform::from_translation(area.center().to_vec2() - nodes_centre(snarl));
        }

        let ppp = self.pixels_per_point;
        to_global.translation = (to_global.translation * ppp).round() / ppp;
    }

    fn title(&mut self, node: &NodeId) -> String {
        self.graph
            .get(*node)
            .map_or_else(|| "?".into(), |n| n.op.label().into())
    }

    fn show_header(
        &mut self,
        node: egui_snarl::NodeId,
        _inputs: &[InPin],
        _outputs: &[OutPin],
        ui: &mut egui::Ui,
        snarl: &mut Snarl<NodeId>,
    ) {
        let id = Self::node(snarl, node);
        let Some(graph_node) = self.graph.get(id) else {
            return;
        };

        let mut title = RichText::new(graph_node.op.label()).strong();
        if graph_node.bypass {
            title = title.strikethrough().color(theme::MUTED);
        } else if self.shown == Some(id) {
            title = title.color(theme::ACCENT);
        }

        let subtitle = match &graph_node.op {
            Op::Source(slot) => self.names.get(slot.index as usize).cloned(),
            _ => None,
        };
        let is_output = self.graph.output == Some(id);
        ui.horizontal(|ui| {
            if ui
                .add(egui::Label::new(title).sense(egui::Sense::click()))
                .on_hover_text("Click to inspect and preview")
                .clicked()
            {
                *self.selected = Some(id);
                self.reselected = true;
            }

            if is_output {
                ui.label(RichText::new("◆").color(theme::ACCENT))
                    .on_hover_text("Graph output");
            }
        });
        if let Some(subtitle) = subtitle {
            ui.label(RichText::new(subtitle).small().color(theme::MUTED));
        }
    }

    fn inputs(&mut self, node: &NodeId) -> usize {
        self.graph.get(*node).map_or(0, |n| n.op.arity())
    }

    fn show_input(
        &mut self,
        pin: &InPin,
        ui: &mut egui::Ui,
        snarl: &mut Snarl<NodeId>,
    ) -> impl egui_snarl::ui::SnarlPin + 'static {
        let id = Self::node(snarl, pin.id.node);
        let arity = self.graph.get(id).map_or(1, |n| n.op.arity());
        let label = match (arity, pin.id.input) {
            (1, _) => "in",
            (_, 0) => "A",
            _ => "B",
        };
        ui.label(RichText::new(label).small().color(theme::MUTED));
        pin_info(!pin.remotes.is_empty())
    }

    fn outputs(&mut self, _node: &NodeId) -> usize {
        1
    }

    fn show_output(
        &mut self,
        pin: &OutPin,
        ui: &mut egui::Ui,
        _snarl: &mut Snarl<NodeId>,
    ) -> impl egui_snarl::ui::SnarlPin + 'static {
        ui.label(RichText::new("out").small().color(theme::MUTED));
        pin_info(!pin.remotes.is_empty())
    }

    fn connect(&mut self, from: &OutPin, to: &InPin, snarl: &mut Snarl<NodeId>) {
        let (source, target) = (
            Self::node(snarl, from.id.node),
            Self::node(snarl, to.id.node),
        );
        if self.graph.connect(source, target, to.id.input) {
            self.edited = true;
        }
    }

    fn disconnect(&mut self, _from: &OutPin, to: &InPin, snarl: &mut Snarl<NodeId>) {
        self.graph
            .disconnect(Self::node(snarl, to.id.node), to.id.input);
        self.edited = true;
    }

    fn drop_inputs(&mut self, pin: &InPin, snarl: &mut Snarl<NodeId>) {
        self.graph
            .disconnect(Self::node(snarl, pin.id.node), pin.id.input);
        self.edited = true;
    }

    fn drop_outputs(&mut self, pin: &OutPin, snarl: &mut Snarl<NodeId>) {
        for remote in &pin.remotes {
            self.graph
                .disconnect(Self::node(snarl, remote.node), remote.input);
        }

        self.edited = true;
    }

    fn has_graph_menu(&mut self, _pos: Pos2, _snarl: &mut Snarl<NodeId>) -> bool {
        true
    }

    fn show_graph_menu(&mut self, pos: Pos2, ui: &mut egui::Ui, _snarl: &mut Snarl<NodeId>) {
        ui.label(RichText::new("Add node").small().color(theme::MUTED));
        for op in Op::catalogue() {
            if ui
                .button(op.label())
                .on_hover_text(op.description())
                .clicked()
            {
                self.add(op, pos);
                ui.close();
            }
        }

        ui.separator();
        for (index, name) in self.names.iter().enumerate() {
            if ui.button(format!("Source: {name}")).clicked() {
                let index = u32::try_from(index).expect("few sources");
                self.add(Op::Source(SourceSlot { index }), pos);
                ui.close();
            }
        }

        if ui.button("Load image as source…").clicked() {
            self.actions.push(Action::AddSourceDialog([pos.x, pos.y]));
            ui.close();
        }
    }

    fn has_node_menu(&mut self, _node: &NodeId) -> bool {
        true
    }

    fn show_node_menu(
        &mut self,
        node: egui_snarl::NodeId,
        _inputs: &[InPin],
        _outputs: &[OutPin],
        ui: &mut egui::Ui,
        snarl: &mut Snarl<NodeId>,
    ) {
        let id = Self::node(snarl, node);
        if ui.button("◆  Set as output").clicked() {
            self.graph.output = Some(id);
            *self.selected = Some(id);
            self.edited = true;
            ui.close();
        }

        let bypass = self.graph.get(id).is_some_and(|n| n.bypass);
        if ui
            .button(if bypass { "●  Enable" } else { "○  Bypass" })
            .clicked()
        {
            if let Some(n) = self.graph.get_mut(id) {
                n.bypass = !n.bypass;
            }

            self.edited = true;
            ui.close();
        }

        if ui.button("🗑  Delete").clicked() {
            self.graph.remove(id);
            if *self.selected == Some(id) {
                *self.selected = self.graph.output;
            }

            self.edited = true;
            ui.close();
        }
    }
}

/// A round pin, filled with the accent when wired.
fn pin_info(connected: bool) -> PinInfo {
    let fill = if connected {
        theme::ACCENT
    } else {
        theme::MUTED
    };
    PinInfo::circle()
        .with_fill(fill)
        .with_wire_color(theme::ACCENT.gamma_multiply(0.8))
}
