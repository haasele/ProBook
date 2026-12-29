//! Git graph page: commit history with branch lanes, changed files and diffs.
use crate::app::{Gui, Request};
use crate::icons;
use crate::theme::{c, radius, semibold};
use crate::widgets::{self, Kind};
use eframe::egui::{
    self, Align2, Color32, FontFamily, FontId, Pos2, RichText, Sense, Stroke, pos2, vec2,
};
use serde_json::{Value, json};

const ROW: f32 = 30.0;
const LANE: f32 = 16.0;
const LANE_COLORS: [Color32; 8] = [
    Color32::from_rgb(0xcf, 0xbc, 0xff),
    Color32::from_rgb(0x8f, 0xd5, 0xff),
    Color32::from_rgb(0x9a, 0xe3, 0xb0),
    Color32::from_rgb(0xff, 0xb9, 0x5e),
    Color32::from_rgb(0xef, 0xb8, 0xc8),
    Color32::from_rgb(0x53, 0xdb, 0xc9),
    Color32::from_rgb(0xf2, 0xa0, 0xa0),
    Color32::from_rgb(0xc2, 0xd5, 0x7a),
];

/// Lane geometry of one commit row.
#[derive(Default, Clone)]
pub struct Row {
    pub lane: usize,
    /// Lanes that continue straight through this row.
    pub through: Vec<usize>,
    /// Lanes that end in this commit (children above it).
    pub from: Vec<usize>,
    /// Lanes its parents continue in.
    pub to: Vec<usize>,
}

#[derive(Default)]
pub struct GraphState {
    /// `None` is the notebook's own repository.
    pub repo: Option<String>,
    /// 0 = changes (management), 1 = history graph.
    pub tab: u8,
    pub loaded_for: Option<Option<String>>,
    pub commits: Vec<Value>,
    pub rows: Vec<Row>,
    pub lanes: usize,
    pub selected: Option<usize>,
    pub files: Vec<Value>,
    pub file: Option<String>,
    pub diff: Vec<String>,
}

/// Assigns every commit a lane (topological order in, git-log style graph out).
pub fn layout(commits: &[Value]) -> (Vec<Row>, usize) {
    let mut lanes: Vec<Option<String>> = Vec::new();
    let mut rows = Vec::with_capacity(commits.len());
    let mut widest = 1;
    for commit in commits {
        let id = commit["id"].as_str().unwrap_or_default().to_string();
        let parents: Vec<String> = commit["parents"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| p.as_str().map(String::from))
            .collect();
        let from: Vec<usize> = (0..lanes.len())
            .filter(|i| lanes[*i].as_deref() == Some(&id))
            .collect();
        let lane = from.first().copied().unwrap_or_else(|| {
            lanes.iter().position(Option::is_none).unwrap_or_else(|| {
                lanes.push(None);
                lanes.len() - 1
            })
        });
        let through: Vec<usize> = (0..lanes.len())
            .filter(|i| lanes[*i].is_some() && lanes[*i].as_deref() != Some(&id))
            .collect();
        for i in &from {
            lanes[*i] = None;
        }
        let mut to = Vec::new();
        for (n, p) in parents.iter().enumerate() {
            let target = if n == 0 {
                lanes[lane] = Some(p.clone());
                lane
            } else if let Some(j) = lanes.iter().position(|l| l.as_deref() == Some(p)) {
                j
            } else {
                let j = lanes.iter().position(Option::is_none).unwrap_or_else(|| {
                    lanes.push(None);
                    lanes.len() - 1
                });
                lanes[j] = Some(p.clone());
                j
            };
            to.push(target);
        }
        while lanes.last().is_some_and(Option::is_none) {
            lanes.pop();
        }
        widest = widest.max(lanes.len()).max(lane + 1);
        rows.push(Row {
            lane,
            through,
            from,
            to,
        });
    }
    (rows, widest)
}

pub fn good() -> Color32 {
    if c::is_dark() {
        Color32::from_rgb(0x9a, 0xe3, 0xb0)
    } else {
        Color32::from_rgb(0x1e, 0x7a, 0x3a)
    }
}

fn lane_x(left: f32, lane: usize) -> f32 {
    left + 12.0 + lane as f32 * LANE
}

fn color(lane: usize) -> Color32 {
    LANE_COLORS[lane % LANE_COLORS.len()]
}

fn ref_chip(ui: &egui::Ui, at: Pos2, label: &str, y: f32) -> f32 {
    let (bg, fg, text) = if let Some(tag) = label.strip_prefix("tag: ") {
        (c::warn_container(), c::warn(), tag.to_string())
    } else if let Some(head) = label.strip_prefix("HEAD -> ") {
        (
            c::primary_container(),
            c::on_primary_container(),
            head.to_string(),
        )
    } else if label.contains('/') {
        (
            c::secondary_container(),
            c::on_secondary_container(),
            label.to_string(),
        )
    } else {
        (
            c::primary_container(),
            c::on_primary_container(),
            label.to_string(),
        )
    };
    let g = ui
        .painter()
        .layout_no_wrap(text, FontId::new(11.5, semibold()), fg);
    let rect = egui::Rect::from_min_size(pos2(at.x, y - 9.0), vec2(g.size().x + 14.0, 18.0));
    ui.painter().rect_filled(rect, radius(9.0), bg);
    ui.painter()
        .galley(pos2(rect.left() + 7.0, y - g.size().y / 2.0), g, fg);
    rect.width() + 4.0
}

impl Gui {
    pub fn graph_page(&mut self, ui: &mut egui::Ui) {
        // Load the history when it is shown or another repository was picked.
        let wanted = self.graph.repo.clone();
        if self.graph.tab == 1
            && self.graph.loaded_for.as_ref() != Some(&wanted)
            && !self.backend_down
            && !self.waiting(|r| matches!(r, Request::Graph(_)))
        {
            self.graph.loaded_for = Some(wanted.clone());
            self.graph.selected = None;
            self.graph.files.clear();
            self.graph.diff.clear();
            self.send(
                Request::Graph(wanted.clone()),
                "graph",
                json!({"repo": wanted, "limit": 400}),
            );
        }
        let mut refresh = false;
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            ui.label(RichText::new("Source control").font(FontId::new(18.0, semibold())));
            ui.add_space(10.0);
            if widgets::chip_toggle(ui, "Changes", self.graph.tab == 0).clicked() {
                self.graph.tab = 0;
            }
            if widgets::chip_toggle(ui, "History", self.graph.tab == 1).clicked() {
                self.graph.tab = 1;
            }
            if widgets::icon_button_sm(ui, icons::REFRESH, "Reload", Kind::Standard).clicked() {
                refresh = true;
            }
        });
        if refresh {
            self.graph.loaded_for = None;
            self.git_reload();
            self.repo_status_stale = true;
        }
        ui.add_space(8.0);
        let total = ui.available_rect_before_wrap();
        let left_w = 360.0_f32.min(total.width() * 0.45);
        let left = egui::Rect::from_min_size(
            total.min + vec2(10.0, 0.0),
            vec2(left_w, total.height() - 8.0),
        );
        let right = egui::Rect::from_min_max(
            pos2(left.right() + 10.0, total.top()),
            pos2(total.right() - 14.0, total.bottom() - 8.0),
        );
        let changes_tab = self.graph.tab == 0;
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(left)
                .layout(egui::Layout::top_down(egui::Align::Min)),
            |ui| {
                ui.set_width(left_w);
                self.git_left(ui, changes_tab);
            },
        );
        ui.painter()
            .rect_filled(right, radius(16.0), c::container());
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(right.shrink(8.0))
                .layout(egui::Layout::top_down(egui::Align::Min)),
            |ui| {
                if changes_tab {
                    self.git_diff_pane(ui);
                } else {
                    self.history_view(ui);
                }
            },
        );
    }

    fn history_view(&mut self, ui: &mut egui::Ui) {
        let total = ui.available_rect_before_wrap();
        let selected = self.graph.selected;
        let list_h = if selected.is_some() {
            (total.height() * 0.46).max(160.0)
        } else {
            total.height()
        };
        let list_rect = egui::Rect::from_min_size(total.min, vec2(total.width(), list_h));
        let mut clicked = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(list_rect), |ui| {
            if self.graph.commits.is_empty() {
                ui.add_space(30.0);
                let text = if self.graph.loaded_for.is_none()
                    || self.waiting(|r| matches!(r, Request::Graph(_)))
                {
                    "Loading…"
                } else {
                    "No commits yet. Sync the notebook to create the first one."
                };
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(text).color(c::on_surface_variant()))
                });
                return;
            }
            let lanes = self.graph.lanes.min(10);
            let graph_w = 24.0 + lanes as f32 * LANE;
            ui.spacing_mut().item_spacing.y = 0.0;
            egui::ScrollArea::vertical()
                .id_salt("graph-list")
                .auto_shrink(false)
                .show_rows(ui, ROW, self.graph.commits.len(), |ui, range| {
                    for i in range {
                        let commit = &self.graph.commits[i];
                        let row = &self.graph.rows[i];
                        let (rect, resp) =
                            ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
                        let painter = ui.painter();
                        if selected == Some(i) {
                            painter.rect_filled(
                                rect.shrink2(vec2(6.0, 1.0)),
                                radius(10.0),
                                c::secondary_container(),
                            );
                        } else if resp.hovered() {
                            painter.rect_filled(
                                rect.shrink2(vec2(6.0, 1.0)),
                                radius(10.0),
                                c::on_surface().gamma_multiply(0.05),
                            );
                        }
                        let (top, mid, bottom) = (rect.top(), rect.center().y, rect.bottom());
                        let x0 = rect.left() + 10.0;
                        let dot = pos2(lane_x(x0, row.lane.min(9)), mid);
                        for l in row.through.iter().filter(|l| **l < 10) {
                            painter.line_segment(
                                [pos2(lane_x(x0, *l), top), pos2(lane_x(x0, *l), bottom)],
                                Stroke::new(2.0, color(*l).gamma_multiply(0.8)),
                            );
                        }
                        for l in row.from.iter().filter(|l| **l < 10) {
                            painter.line_segment(
                                [pos2(lane_x(x0, *l), top), dot],
                                Stroke::new(2.0, color(*l).gamma_multiply(0.8)),
                            );
                        }
                        for l in row.to.iter().filter(|l| **l < 10) {
                            painter.line_segment(
                                [dot, pos2(lane_x(x0, *l), bottom)],
                                Stroke::new(2.0, color(*l).gamma_multiply(0.8)),
                            );
                        }
                        let merge = row.to.len() > 1;
                        painter.circle_filled(dot, if merge { 5.5 } else { 4.5 }, color(row.lane));
                        painter.circle_stroke(
                            dot,
                            if merge { 5.5 } else { 4.5 },
                            Stroke::new(2.0, c::surface()),
                        );
                        let mut x = rect.left() + graph_w + 8.0;
                        for r in commit["refs"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|r| r.as_str())
                        {
                            if r == "HEAD" || r.ends_with("/HEAD") {
                                continue;
                            }
                            x += ref_chip(ui, pos2(x, 0.0), r, mid);
                        }
                        let right = rect.right() - 14.0;
                        let id = commit["id"].as_str().unwrap_or_default();
                        let meta = format!(
                            "{}   {}   {}",
                            commit["author"].as_str().unwrap_or_default(),
                            commit["date"].as_str().unwrap_or_default(),
                            &id[..id.len().min(7)]
                        );
                        let mg = painter.layout_no_wrap(
                            meta,
                            FontId::new(12.0, FontFamily::Proportional),
                            c::on_surface_variant(),
                        );
                        let wide = rect.width() > 640.0;
                        if wide {
                            painter.galley(
                                pos2(right - mg.size().x, mid - mg.size().y / 2.0),
                                mg.clone(),
                                c::on_surface_variant(),
                            );
                        }
                        let limit = right - if wide { mg.size().x + 14.0 } else { 0.0 } - x;
                        let subject = commit["subject"].as_str().unwrap_or_default();
                        let g = painter.layout(
                            subject.to_string(),
                            FontId::new(14.0, FontFamily::Proportional),
                            c::on_surface(),
                            limit.max(20.0),
                        );
                        let clip = painter.with_clip_rect(egui::Rect::from_min_max(
                            pos2(x, top),
                            pos2(x + limit.max(20.0), bottom),
                        ));
                        clip.galley(pos2(x, mid - ROW / 2.0 + 6.0), g, c::on_surface());
                        if resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            clicked = Some(i);
                        }
                    }
                });
        });
        if let Some(i) = clicked {
            self.select_commit(i);
        }
        if self.graph.selected.is_some() {
            let rect =
                egui::Rect::from_min_max(pos2(total.left(), list_rect.bottom() + 8.0), total.max);
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                self.commit_details(ui)
            });
        }
    }

    fn select_commit(&mut self, i: usize) {
        let Some(id) = self.graph.commits[i]["id"].as_str().map(String::from) else {
            return;
        };
        self.graph.selected = Some(i);
        self.graph.files.clear();
        self.graph.file = None;
        self.graph.diff.clear();
        let repo = self.graph.repo.clone();
        self.send(
            Request::CommitFiles(id.clone()),
            "commit.files",
            json!({"id": id, "repo": repo}),
        );
    }

    fn pick_file(&mut self, path: String) {
        let Some(i) = self.graph.selected else { return };
        let id = self.graph.commits[i]["id"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        self.graph.file = Some(path.clone());
        self.graph.diff.clear();
        let repo = self.graph.repo.clone();
        self.send(
            Request::CommitDiff(id.clone(), path.clone()),
            "commit.diff",
            json!({"id": id, "path": path, "repo": repo}),
        );
    }

    fn commit_details(&mut self, ui: &mut egui::Ui) {
        let Some(i) = self.graph.selected else { return };
        let commit = self.graph.commits[i].clone();
        let mut open_file = None;
        widgets::card(c::container_low(), 22.0, 14).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height(ui.available_height() - 28.0);
            let id = commit["id"].as_str().unwrap_or_default();
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(commit["subject"].as_str().unwrap_or_default())
                        .font(FontId::new(15.5, semibold())),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::icon_button_sm(
                        ui,
                        icons::CONTENT_COPY,
                        "Copy commit hash",
                        Kind::Standard,
                    )
                    .clicked()
                    {
                        ui.ctx().copy_text(id.to_string());
                    }
                    ui.label(
                        RichText::new(format!(
                            "{} · {} · {}",
                            commit["author"].as_str().unwrap_or_default(),
                            commit["date"].as_str().unwrap_or_default(),
                            &id[..id.len().min(10)]
                        ))
                        .size(12.5)
                        .color(c::on_surface_variant()),
                    );
                });
            });
            ui.add_space(6.0);
            let files_w = 280.0f32.min(ui.available_width() * 0.4);
            let height = ui.available_height();
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(
                    vec2(files_w, height),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_min_height(height);
                        if self.graph.files.is_empty() {
                            ui.label(
                                RichText::new(
                                    if self.waiting(|r| matches!(r, Request::CommitFiles(_))) {
                                        "Loading…"
                                    } else {
                                        "No file changes"
                                    },
                                )
                                .color(c::on_surface_variant()),
                            );
                        }
                        egui::ScrollArea::vertical()
                            .id_salt("graph-files")
                            .auto_shrink(false)
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                for f in &self.graph.files {
                                    let path = f["path"].as_str().unwrap_or_default();
                                    let status = f["status"].as_str().unwrap_or("M");
                                    let (rect, resp) = ui.allocate_exact_size(
                                        vec2(ui.available_width(), 28.0),
                                        Sense::click(),
                                    );
                                    let sel = self.graph.file.as_deref() == Some(path);
                                    if sel {
                                        ui.painter().rect_filled(
                                            rect,
                                            radius(8.0),
                                            c::secondary_container(),
                                        );
                                    } else if resp.hovered() {
                                        ui.painter().rect_filled(
                                            rect,
                                            radius(8.0),
                                            c::on_surface().gamma_multiply(0.05),
                                        );
                                    }
                                    let col = match status {
                                        "A" => good(),
                                        "D" => c::error(),
                                        "R" | "C" => c::tertiary(),
                                        _ => c::warn(),
                                    };
                                    ui.painter().text(
                                        pos2(rect.left() + 12.0, rect.center().y),
                                        Align2::CENTER_CENTER,
                                        status,
                                        FontId::new(12.5, semibold()),
                                        col,
                                    );
                                    let name = path.rsplit('/').next().unwrap_or(path);
                                    let dir = path.strip_suffix(name).unwrap_or("");
                                    let g = ui.painter().layout_no_wrap(
                                        name.to_string(),
                                        FontId::new(13.5, FontFamily::Proportional),
                                        c::on_surface(),
                                    );
                                    let w = g.size().x;
                                    let clip =
                                        ui.painter().with_clip_rect(rect.shrink2(vec2(24.0, 0.0)));
                                    clip.galley(
                                        pos2(
                                            rect.left() + 26.0,
                                            rect.center().y - g.size().y / 2.0,
                                        ),
                                        g,
                                        c::on_surface(),
                                    );
                                    if !dir.is_empty() {
                                        clip.text(
                                            pos2(rect.left() + 32.0 + w, rect.center().y),
                                            Align2::LEFT_CENTER,
                                            dir.trim_end_matches('/'),
                                            FontId::new(11.5, FontFamily::Proportional),
                                            c::outline(),
                                        );
                                    }
                                    if resp
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        open_file = Some(path.to_string());
                                    }
                                }
                            });
                    },
                );
                ui.add_space(8.0);
                let diff_rect = ui.available_rect_before_wrap();
                ui.painter()
                    .rect_filled(diff_rect, radius(12.0), c::surface());
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(diff_rect.shrink(4.0))
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                    |ui| self.diff_view(ui),
                );
            });
        });
        if let Some(path) = open_file {
            self.pick_file(path);
        }
    }

    fn diff_view(&self, ui: &mut egui::Ui) {
        let empty = if self.graph.file.is_some() {
            "Loading…"
        } else {
            "Pick a file to see what changed"
        };
        Self::diff_lines(ui, &self.graph.diff, "graph-diff", empty);
    }

    /// Unified-diff lines with colored additions and removals.
    pub fn diff_lines(ui: &mut egui::Ui, lines: &[String], salt: &str, empty: &str) {
        if lines.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.label(RichText::new(empty).color(c::on_surface_variant()));
            });
            return;
        }
        let font = FontId::new(12.5, FontFamily::Monospace);
        let h = 17.5;
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::both()
            .id_salt(salt)
            .auto_shrink(false)
            .show_rows(ui, h, lines.len(), |ui, range| {
                for i in range {
                    let line = &lines[i];
                    let (fg, bg) = if line.starts_with("@@") {
                        (c::primary(), c::primary_container().gamma_multiply(0.35))
                    } else if line.starts_with('+') && !line.starts_with("+++") {
                        (good(), c::tint(good()))
                    } else if line.starts_with('-') && !line.starts_with("---") {
                        (c::error(), c::tint(c::error()))
                    } else if line.starts_with("diff ")
                        || line.starts_with("index ")
                        || line.starts_with("+++")
                        || line.starts_with("---")
                    {
                        (c::outline(), Color32::TRANSPARENT)
                    } else {
                        (c::on_surface(), Color32::TRANSPARENT)
                    };
                    let g =
                        ui.painter()
                            .layout_no_wrap(line.replace('\t', "    "), font.clone(), fg);
                    let width = g.size().x.max(ui.available_width());
                    let (rect, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
                    if bg != Color32::TRANSPARENT {
                        ui.painter().rect_filled(rect, 0.0, bg);
                    }
                    ui.painter().galley(
                        pos2(rect.left() + 8.0, rect.center().y - g.size().y / 2.0),
                        g,
                        fg,
                    );
                }
            });
    }

    /// Backend answers for the three graph requests.
    pub fn graph_reply(&mut self, request: &Request, result: &Value) {
        match request {
            Request::Graph(repo) if *repo == self.graph.repo => {
                self.graph.commits = result["commits"].as_array().cloned().unwrap_or_default();
                let (rows, lanes) = layout(&self.graph.commits);
                self.graph.rows = rows;
                self.graph.lanes = lanes;
            }
            Request::CommitFiles(id) => {
                let current = self
                    .graph
                    .selected
                    .and_then(|i| self.graph.commits[i]["id"].as_str().map(String::from));
                if current.as_deref() == Some(id) {
                    self.graph.files = result["files"].as_array().cloned().unwrap_or_default();
                    if let Some(first) = self
                        .graph
                        .files
                        .first()
                        .and_then(|f| f["path"].as_str())
                        .map(String::from)
                    {
                        self.pick_file(first);
                    }
                }
            }
            Request::CommitDiff(id, path) => {
                let current = self
                    .graph
                    .selected
                    .and_then(|i| self.graph.commits[i]["id"].as_str().map(String::from));
                if current.as_deref() == Some(id) && self.graph.file.as_deref() == Some(path) {
                    // Header lines of `git show` carry no information here.
                    self.graph.diff = result["diff"]
                        .as_str()
                        .unwrap_or_default()
                        .lines()
                        .map(String::from)
                        .collect();
                    if self.graph.diff.is_empty() {
                        self.graph.diff.push("(no textual changes)".into());
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(id: &str, parents: &[&str]) -> Value {
        json!({"id": id, "parents": parents})
    }

    #[test]
    fn linear_history_uses_one_lane() {
        let (rows, lanes) = layout(&[commit("c", &["b"]), commit("b", &["a"]), commit("a", &[])]);
        assert_eq!(lanes, 1);
        assert!(rows.iter().all(|r| r.lane == 0));
    }

    #[test]
    fn merge_opens_and_closes_a_lane() {
        // m merges b (first parent) and x; both continue to a.
        let (rows, lanes) = layout(&[
            commit("m", &["b", "x"]),
            commit("b", &["a"]),
            commit("x", &["a"]),
            commit("a", &[]),
        ]);
        assert_eq!(lanes, 2);
        assert_eq!(rows[0].to, vec![0, 1]);
        assert_eq!(rows[2].lane, 1);
        assert_eq!(rows[3].from, vec![0, 1]);
    }
}
