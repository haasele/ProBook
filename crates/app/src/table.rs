//! Tables of the live preview: drawn as a grid until the caret is in them, then shown as source.
use crate::live;
use crate::theme::{c, radius};
use eframe::egui::{
    self, Align, Color32, Galley, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2,
};
use std::sync::Arc;

const PAD: egui::Vec2 = vec2(12.0, 7.0);
const NARROWEST: f32 = 48.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    /// Where its text starts in the line, in characters.
    pub at: usize,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub start: usize,
    /// Last line, inclusive. The second line holds the dashes.
    pub end: usize,
    pub aligns: Vec<Align>,
    pub rows: Vec<Vec<Cell>>,
}

/// Cells of a line, split at every `|` that isn't escaped.
fn cells(line: &str) -> Vec<Cell> {
    let chars: Vec<char> = line.chars().collect();
    let mut cuts = vec![];
    let mut escaped = false;
    for (i, ch) in chars.iter().enumerate() {
        if *ch == '|' && !escaped {
            cuts.push(i);
        }
        escaped = *ch == '\\' && !escaped;
    }
    let mut out = vec![];
    let mut from = 0;
    for to in cuts.into_iter().chain([chars.len()]) {
        let part = &chars[from..to];
        let lead = part.iter().take_while(|c| c.is_whitespace()).count();
        let text: String = part.iter().collect::<String>().trim().to_string();
        // The pipes around the row don't make cells of their own.
        if !(text.is_empty() && (from == 0 || to == chars.len())) {
            out.push(Cell {
                at: from + if text.is_empty() { 0 } else { lead },
                text,
            });
        }
        from = to + 1;
    }
    out
}

fn dashes(line: &str) -> Option<Vec<Align>> {
    if !line.contains('|') {
        return None;
    }
    cells(line)
        .iter()
        .map(|c| {
            let inner = c.text.trim_start_matches(':').trim_end_matches(':');
            (!inner.is_empty() && inner.chars().all(|c| c == '-')).then(|| {
                match (c.text.starts_with(':'), c.text.ends_with(':')) {
                    (true, true) => Align::Center,
                    (false, true) => Align::Max,
                    _ => Align::Min,
                }
            })
        })
        .collect::<Option<Vec<_>>>()
        .filter(|a| !a.is_empty())
}

/// The table that starts at line `n`, by GitHub's rules: a header, dashes for as many columns, then rows.
// Cited in [[Development/Window]]
pub fn at(lines: &[&str], n: usize) -> Option<Table> {
    let row = |l: &str| l.contains('|') && !l.trim_start().starts_with(['>', '#', '`', '~']);
    let head = lines.get(n).filter(|l| row(l))?;
    let aligns = dashes(lines.get(n + 1)?)?;
    let head = cells(head);
    if head.len() != aligns.len() {
        return None;
    }
    let body = lines[n + 2..].iter().take_while(|l| row(l)).count();
    let mut rows = vec![head];
    rows.extend(lines[n + 2..n + 2 + body].iter().map(|l| cells(l)));
    Some(Table {
        start: n,
        end: n + 1 + body,
        aligns,
        rows,
    })
}

pub struct Grid {
    widths: Vec<f32>,
    /// Without the line of dashes.
    pub heights: Vec<f32>,
    cells: Vec<Vec<Arc<Galley>>>,
}

/// Column widths for `room`: narrow columns keep their width, the wide ones share what is left.
fn fit(natural: &[f32], room: f32) -> Vec<f32> {
    if natural.iter().sum::<f32>() <= room {
        return natural.to_vec();
    }
    let mut out = vec![0.0; natural.len()];
    let mut order: Vec<usize> = (0..natural.len()).collect();
    order.sort_by(|a, b| natural[*a].total_cmp(&natural[*b]));
    let mut left = room;
    for (done, i) in order.iter().enumerate() {
        let share = left / (natural.len() - done) as f32;
        out[*i] = natural[*i].min(share).max(NARROWEST);
        left -= out[*i];
    }
    out
}

pub fn grid(ui: &egui::Ui, t: &Table, room: f32) -> Grid {
    let lay = |cell: &Cell, head: bool, width: f32| {
        ui.fonts_mut(|f| f.layout_job(live::cell(&cell.text, head, width)))
    };
    let mut natural = vec![NARROWEST; t.aligns.len()];
    for (r, row) in t.rows.iter().enumerate() {
        for (w, cell) in natural.iter_mut().zip(row) {
            *w = w.max(lay(cell, r == 0, f32::INFINITY).size().x.ceil() + 1.0 + 2.0 * PAD.x);
        }
    }
    let widths = fit(&natural, room);
    let cells: Vec<Vec<_>> = t
        .rows
        .iter()
        .enumerate()
        .map(|(r, row)| {
            row.iter()
                .zip(&widths)
                .map(|(cell, w)| lay(cell, r == 0, w - 2.0 * PAD.x))
                .collect()
        })
        .collect();
    let line = live::line_height();
    let heights = cells
        .iter()
        .map(|row| row.iter().map(|g| g.size().y).fold(line, f32::max) + 2.0 * PAD.y)
        .collect();
    Grid {
        widths,
        heights,
        cells,
    }
}

/// Draws the grid; `tops` are the y positions of its rows. Returns the row and character (in its line) under the pointer.
pub fn paint(
    ui: &egui::Ui,
    shapes: &mut Vec<Shape>,
    t: &Table,
    g: &Grid,
    left: f32,
    tops: &[f32],
    pointer: Option<Pos2>,
) -> Option<(usize, usize)> {
    let (first, last) = (*tops.first()?, tops.last()? + g.heights.last()?);
    let outer = Rect::from_min_max(
        pos2(left, first),
        pos2(left + g.widths.iter().sum::<f32>(), last),
    );
    let line = Stroke::new(1.0, c::outline_variant());
    let head = Rect::from_min_size(outer.min, vec2(outer.width(), g.heights[0]));
    shapes.push(Shape::rect_filled(outer, radius(10.0), c::container_low()));
    shapes.push(Shape::rect_filled(
        head,
        egui::CornerRadius {
            sw: 0,
            se: 0,
            ..radius(10.0)
        },
        c::container_high(),
    ));
    let mut hit = None;
    for (r, (top, height)) in tops.iter().zip(&g.heights).enumerate() {
        if r > 0 {
            shapes.push(Shape::hline(outer.x_range(), *top, line));
        }
        let mut x = left;
        for (i, w) in g.widths.iter().enumerate() {
            if let (Some(galley), Some(cell)) = (g.cells[r].get(i), t.rows[r].get(i)) {
                let free = w - 2.0 * PAD.x - galley.size().x;
                let shift = match t.aligns[i] {
                    Align::Min => 0.0,
                    Align::Center => free / 2.0,
                    Align::Max => free,
                };
                let at = pos2(x + PAD.x + shift, top + PAD.y);
                ui.painter()
                    .galley(at, galley.clone(), Color32::PLACEHOLDER);
                if let Some(p) = pointer
                    .filter(|p| Rect::from_min_size(pos2(x, *top), vec2(*w, *height)).contains(*p))
                {
                    hit = Some((
                        r,
                        cell.at + usize::from(galley.cursor_from_pos(p - at).index),
                    ));
                }
            }
            x += w;
        }
    }
    let mut x = left;
    for w in &g.widths[..g.widths.len() - 1] {
        x += w;
        shapes.push(Shape::vline(x, outer.y_range(), line));
    }
    shapes.push(Shape::rect_stroke(
        outer,
        radius(10.0),
        line,
        StrokeKind::Inside,
    ));
    hit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_tables_like_github() {
        let text = "| A | B \\| C |\n|:-:|--:|\n| `x` |  |\n| only one\n\nend";
        let lines: Vec<&str> = text.split('\n').collect();
        let t = at(&lines, 0).expect("table");
        assert_eq!(
            (t.start, t.end, t.aligns),
            (0, 3, vec![Align::Center, Align::Max])
        );
        assert_eq!(
            t.rows[0][1],
            Cell {
                at: 6,
                text: "B \\| C".into()
            }
        );
        assert_eq!(
            t.rows[1]
                .iter()
                .map(|c| c.text.as_str())
                .collect::<Vec<_>>(),
            ["`x`", ""]
        );
        assert_eq!(
            t.rows[2],
            [Cell {
                at: 2,
                text: "only one".into()
            }]
        );
        let bare: Vec<&str> = "a | b\n--- | ---\n1 | 2".split('\n').collect();
        assert_eq!(at(&bare, 0).map(|t| t.rows.len()), Some(2));
        for no in [
            "a | b\ntext",
            "a\n---",
            "| a | b |\n|---|",
            "> | a |\n|---|",
        ] {
            assert_eq!(at(&no.split('\n').collect::<Vec<_>>(), 0), None, "{no}");
        }
    }

    #[test]
    fn wide_columns_share_the_room() {
        assert_eq!(fit(&[50.0, 100.0], 400.0), [50.0, 100.0]);
        assert_eq!(fit(&[60.0, 900.0, 500.0], 460.0), [60.0, 200.0, 200.0]);
    }
}
