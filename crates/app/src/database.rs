//! The tables of a SQLite file. The backend reads them, one page of rows at a time.
use crate::app::{Doc, Gui, Request};
use crate::icons;
use crate::theme::{c, semibold};
use crate::widgets::{self, Kind};
use eframe::egui::{self, FontId, Label, RichText, TextWrapMode};
use egui_extras::{Column, TableBuilder};
use serde_json::{Value, json};

const ROW: f32 = 26.0;
/// Width of a character, roughly: enough to give columns a sensible first width.
const CHAR: f32 = 7.5;

struct Field {
    name: String,
    kind: String,
    key: bool,
}

/// One answer of `database.read`.
pub struct Page {
    /// Name, and whether it is a view.
    tables: Vec<(String, bool)>,
    table: String,
    fields: Vec<Field>,
    /// `None` stands for NULL.
    rows: Vec<Vec<Option<String>>>,
    offset: u64,
    size: u64,
    /// Unknown if counting took too long.
    total: Option<u64>,
}

pub enum Database {
    Loading,
    Ready(Page),
    Failed(String),
}

impl Page {
    pub fn parse(v: &Value) -> Page {
        let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
        let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
        Page {
            tables: list(&v["tables"])
                .iter()
                .map(|t| (text(&t["name"]), t["view"] == true))
                .collect(),
            table: text(&v["table"]),
            fields: list(&v["columns"])
                .iter()
                .map(|f| Field {
                    name: text(&f["name"]),
                    kind: text(&f["type"]),
                    key: f["key"] == true,
                })
                .collect(),
            rows: list(&v["rows"])
                .iter()
                .map(|r| {
                    list(r)
                        .iter()
                        .map(|cell| cell.as_str().map(String::from))
                        .collect()
                })
                .collect(),
            offset: v["offset"].as_u64().unwrap_or(0),
            size: v["page"].as_u64().unwrap_or(0),
            total: v["total"].as_u64(),
        }
    }

    fn end(&self) -> u64 {
        self.offset + self.rows.len() as u64
    }

    fn has_more(&self) -> bool {
        self.total.map_or(self.rows.len() as u64 == self.size, |t| {
            self.end() < t && !self.rows.is_empty()
        })
    }

    fn span(&self) -> String {
        if self.rows.is_empty() {
            return "No rows".into();
        }
        let total = self.total.map_or(String::new(), |t| format!(" of {t}"));
        format!("Rows {}–{}{total}", self.offset + 1, self.end())
    }

    /// First width of column `i`: its longest value, within limits.
    fn width(&self, i: usize) -> f32 {
        let head = self
            .fields
            .get(i)
            .map_or(0, |f| f.name.chars().count() + f.kind.chars().count() + 1);
        let longest = self
            .rows
            .iter()
            .filter_map(|r| r.get(i)?.as_ref())
            .map(|v| v.chars().take(50).count())
            .fold(head, usize::max);
        (longest as f32 * CHAR + 20.0).clamp(60.0, 340.0)
    }
}

impl Gui {
    pub fn load_database(&mut self, doc: &Doc, table: Option<&str>, offset: u64) {
        let Doc::File { repo, path } = doc else {
            return;
        };
        self.send(
            Request::Database(doc.key()),
            "database.read",
            json!({"repo": repo, "path": path, "table": table, "offset": offset}),
        );
    }

    /// `false` if the file is not a database that can be read.
    pub fn database_view(&mut self, ui: &mut egui::Ui, doc: &Doc) -> bool {
        let mut load: Option<(String, u64)> = None;
        match self.databases.get(&doc.key()) {
            None | Some(Database::Failed(_)) => return false,
            Some(Database::Loading) => {
                ui.add_space(40.0);
                ui.vertical_centered(|ui| ui.spinner());
            }
            Some(Database::Ready(page)) => {
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(16, 4))
                    .show(ui, |ui| load = show(ui, doc, page));
            }
        }
        if let Some((table, offset)) = load {
            self.load_database(doc, Some(&table), offset);
        }
        true
    }
}

/// Returns the table and first row to load next.
fn show(ui: &mut egui::Ui, doc: &Doc, page: &Page) -> Option<(String, u64)> {
    let mut load = None;
    if page.tables.is_empty() {
        widgets::supporting(ui, "This database has no tables.");
        return None;
    }
    egui::ScrollArea::vertical()
        .id_salt(("tables", doc.key()))
        .max_height(110.0)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (name, view) in &page.tables {
                    let label = if *view {
                        format!("{name} (view)")
                    } else {
                        name.clone()
                    };
                    if widgets::chip_toggle(ui, &label, *name == page.table).clicked() {
                        load = Some((name.clone(), 0));
                    }
                }
            });
        });
    ui.horizontal(|ui| {
        let mut go = |offset: u64| load = Some((page.table.clone(), offset));
        if ui
            .add_enabled_ui(page.offset > 0, |ui| {
                widgets::icon_button_sm(ui, icons::ARROW_BACK, "Previous rows", Kind::Standard)
            })
            .inner
            .clicked()
        {
            go(page.offset.saturating_sub(page.size));
        }
        if ui
            .add_enabled_ui(page.has_more(), |ui| {
                widgets::icon_button_sm(ui, icons::ARROW_FORWARD, "Next rows", Kind::Standard)
            })
            .inner
            .clicked()
        {
            go(page.offset + page.size);
        }
        if widgets::icon_button_sm(ui, icons::REFRESH, "Read again", Kind::Standard).clicked() {
            go(page.offset);
        }
        ui.label(
            RichText::new(format!("{}  ·  Read only", page.span()))
                .size(12.5)
                .color(c::on_surface_variant()),
        );
    });
    ui.add_space(4.0);
    ui.spacing_mut().interact_size.y = 18.0;
    egui::ScrollArea::horizontal()
        .id_salt(("grid", doc.key(), &page.table))
        .auto_shrink(false)
        .show(ui, |ui| grid(ui, page));
    load
}

fn grid(ui: &mut egui::Ui, page: &Page) {
    let mut table = TableBuilder::new(ui)
        .id_salt(&page.table)
        .striped(true)
        .auto_shrink(false);
    for i in 0..page.fields.len() {
        table = table.column(
            Column::initial(page.width(i))
                .at_least(40.0)
                .resizable(true)
                .clip(true),
        );
    }
    table
        .header(ROW, |mut row| {
            for f in &page.fields {
                row.col(|ui| {
                    ui.horizontal(|ui| {
                        let color = if f.key { c::primary() } else { c::on_surface() };
                        let name = RichText::new(&f.name)
                            .font(FontId::new(13.0, semibold()))
                            .color(color);
                        let tip = if f.key { "Primary key" } else { &f.name };
                        ui.label(name).on_hover_text(tip);
                        ui.label(RichText::new(&f.kind).size(11.0).color(c::outline()));
                    });
                });
            }
        })
        .body(|body| {
            body.rows(ROW, page.rows.len(), |mut row| {
                let cells = page.rows.get(row.index()).into_iter().flatten();
                for cell in cells {
                    row.col(|ui| match cell {
                        Some(text) => {
                            let line = text.lines().next().unwrap_or_default();
                            let r = ui.add(
                                Label::new(RichText::new(line).monospace().size(12.5))
                                    .wrap_mode(TextWrapMode::Truncate),
                            );
                            if line.len() < text.len() {
                                r.on_hover_text(text);
                            }
                        }
                        None => {
                            ui.label(
                                RichText::new("NULL")
                                    .italics()
                                    .size(12.0)
                                    .color(c::outline()),
                            );
                        }
                    });
                }
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(offset: u64, rows: usize, total: Option<u64>) -> Page {
        Page::parse(&json!({
            "tables": [{"name": "items", "view": false}], "table": "items",
            "columns": [{"name": "id", "type": "INTEGER", "key": true}],
            "rows": vec![vec!["1"]; rows], "offset": offset, "page": 200, "total": total,
        }))
    }

    #[test]
    fn pages_know_where_they_are() {
        assert_eq!(page(200, 50, Some(250)).span(), "Rows 201–250 of 250");
        assert_eq!(page(0, 200, None).span(), "Rows 1–200");
        assert_eq!(page(0, 0, Some(0)).span(), "No rows");
        assert!(page(0, 200, Some(250)).has_more() && page(0, 200, None).has_more());
        assert!(!page(200, 50, Some(250)).has_more() && !page(200, 50, None).has_more());
    }

    #[test]
    fn null_is_not_text() {
        let p = Page::parse(&json!({"rows": [["NULL", null]]}));
        assert_eq!(p.rows, [[Some("NULL".to_string()), None]]);
    }
}
