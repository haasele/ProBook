//! Output of code that ran from a note: where it is stored and how it looks.
use crate::app::{Dialog, Gui, Request, RunJob};
use crate::icons;
use crate::theme::{c, radius};
use crate::widgets;
use eframe::egui::{self, Rect, RichText, pos2, vec2};
use serde_json::{Value, json};
use std::collections::HashMap;

/// Text of an output that isn't there yet.
pub const RUNNING: &str = "running…";

/// For buttons painted over the text field: without the drag, the field below would take the press
/// and put the caret there.
pub const ON_TEXT: egui::Sense = egui::Sense::CLICK.union(egui::Sense::DRAG);

const LINE: f32 = 18.0;
const PAD: f32 = 10.0;
/// Lines visible at once inside a live note; the rest scrolls.
const SHOWN: usize = 14;

pub type Outputs = HashMap<String, (bool, String)>;

/// Finds the output of a block again after the note changed around it. Identical blocks are counted.
#[derive(Default)]
pub struct Keys(HashMap<String, usize>);

impl Keys {
    pub fn next(&mut self, note: &str, lang: &str, code: &str) -> String {
        let key = format!("{note}\n{lang}\n{code}");
        let n = self.0.entry(key.clone()).or_default();
        *n += 1;
        format!("{key}\n{n}")
    }
}

/// What a live editor needs to know about one block or citation that can run.
pub struct Slot {
    pub job: RunJob,
    pub running: bool,
    pub output: Option<(bool, String)>,
}

impl Slot {
    pub fn new(job: RunJob, outputs: &Outputs) -> Self {
        let output = outputs.get(&job.key).cloned();
        Slot {
            running: output.as_ref().is_some_and(|o| o.1 == RUNNING),
            job,
            output,
        }
    }

    pub fn height(&self) -> f32 {
        self.output.as_ref().map_or(0.0, |(_, t)| {
            t.lines().count().clamp(1, SHOWN) as f32 * LINE + 2.0 * PAD + 8.0
        })
    }
}

pub enum Click {
    Run,
    Stop,
    Clear,
}

/// Run or stop button of a card header.
pub fn button(ui: &egui::Ui, center: egui::Pos2, running: bool, id: egui::Id) -> Option<Click> {
    let rect = Rect::from_center_size(center, vec2(30.0, 30.0));
    let r = ui.interact(rect, id, ON_TEXT);
    let (icon, tip) = if running {
        (icons::STOP, "Stop")
    } else {
        (icons::PLAY_ARROW, "Run (Ctrl+Enter)")
    };
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    if r.hovered() {
        ui.painter()
            .rect_filled(rect, radius(15.0), c::on_surface().gamma_multiply(0.1));
    }
    ui.painter().text(
        center,
        egui::Align2::CENTER_CENTER,
        icon,
        crate::theme::icon_font(true, 20.0),
        c::primary(),
    );
    r.on_hover_text(tip)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
        .then_some(if running { Click::Stop } else { Click::Run })
}

/// The output box. `rect`: fixed place inside a live note, or `None` to flow with the page.
pub fn show(
    ui: &mut egui::Ui,
    rect: Option<Rect>,
    ok: bool,
    text: &str,
    id: egui::Id,
) -> Option<Click> {
    let fg = c::on_surface_variant();
    // An outline keeps the box visible on see-through themes; red marks a failure without tinting the text colors.
    let (bg, edge) = (
        c::container(),
        if ok { c::outline_variant() } else { c::error() },
    );
    let content = |ui: &mut egui::Ui| {
        ui.spacing_mut().interact_size.y = LINE;
        if text == RUNNING {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(14.0));
                ui.label(RichText::new("Running…").color(fg));
            });
        } else if text.trim().is_empty() {
            ui.label(
                RichText::new(if ok {
                    "Finished without output"
                } else {
                    "Failed without output"
                })
                .color(fg),
            );
        } else {
            let job = crate::ansi::job(text.trim_end(), 12.5, LINE);
            ui.add(egui::Label::new(job).selectable(true).extend());
        }
    };
    let area = match rect {
        Some(rect) => {
            ui.interact(rect, id.with("back"), ON_TEXT);
            ui.painter().rect(
                rect,
                radius(12.0),
                bg,
                egui::Stroke::new(1.0, edge),
                egui::StrokeKind::Inside,
            );
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect.shrink(PAD))
                    .id_salt(id),
            );
            // The reason of a failure stands at the end.
            egui::ScrollArea::both()
                .id_salt(id)
                .auto_shrink(false)
                .min_scrolled_height(0.0)
                .stick_to_bottom(!ok)
                .show(&mut child, content);
            rect
        }
        None => {
            widgets::card(bg, 12.0, PAD as i8)
                .stroke(egui::Stroke::new(1.0, edge))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::horizontal()
                        .id_salt(id)
                        .auto_shrink([false, true])
                        .show(ui, content);
                })
                .response
                .rect
        }
    };
    if text == RUNNING {
        return None;
    }
    let close = Rect::from_center_size(
        pos2(area.right() - 16.0, area.top() + 16.0),
        vec2(22.0, 22.0),
    );
    let r = ui.interact(close, id.with("clear"), ON_TEXT);
    ui.painter().rect_filled(
        close,
        radius(11.0),
        if r.hovered() {
            c::container_highest()
        } else {
            bg
        },
    );
    ui.painter().text(
        close.center(),
        egui::Align2::CENTER_CENTER,
        icons::CLOSE,
        crate::theme::icon_font(false, 15.0),
        fg,
    );
    r.on_hover_text("Clear output")
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
        .then_some(Click::Clear)
}

/// Everything in a note that can run, in order: code blocks by opening line, citations by index.
pub fn slots(
    note: &str,
    text: &str,
    segments: &[Value],
    outputs: &Outputs,
) -> (HashMap<usize, Slot>, Vec<Option<Slot>>) {
    let str_of = |v: &Value, k: &str| v[k].as_str().unwrap_or_default().to_string();
    let runnable: Vec<String> = segments
        .iter()
        .filter(|s| s["type"] == "code" && s["runnable"] == true)
        .map(|s| str_of(s, "lang"))
        .collect();
    let mut keys = Keys::default();
    let blocks = crate::live::code_blocks(text)
        .into_iter()
        .filter(|(_, lang, _)| runnable.contains(lang))
        .map(|(line, lang, code)| {
            let key = keys.next(note, &lang, &code);
            (
                line,
                Slot::new(
                    RunJob {
                        lang,
                        code,
                        key,
                        cite: None,
                    },
                    outputs,
                ),
            )
        })
        .collect();
    let mut keys = Keys::default();
    let cites = segments
        .iter()
        .filter(|s| s["type"] == "cite")
        .map(|s| (s["runnable"] == true).then(|| Slot::new(cite_job(note, s, &mut keys), outputs)))
        .collect();
    (blocks, cites)
}

pub fn cite_job(note: &str, seg: &Value, keys: &mut Keys) -> RunJob {
    let text = |k: &str| seg[k].as_str().unwrap_or_default().to_string();
    let (cite, code) = (text("cite"), text("code"));
    RunJob {
        lang: text("lang"),
        key: keys.next(note, &cite, &code),
        code,
        cite: Some(cite),
    }
}

impl Gui {
    /// Runs it, after asking the first time this code runs.
    pub fn request_run(&mut self, job: RunJob) {
        if self.outputs.get(&job.key).is_some_and(|o| o.1 == RUNNING) {
            return;
        }
        if self.trusted.contains(&trust_key(&job)) {
            self.run_code(job);
        } else {
            self.dialog = Some(Dialog::Run(job));
        }
    }

    pub fn run_code(&mut self, job: RunJob) {
        self.trusted.insert(trust_key(&job));
        self.outputs.insert(job.key.clone(), (true, RUNNING.into()));
        let params = json!({"lang": job.lang, "code": job.code, "key": job.key, "cite": job.cite});
        self.send(Request::Run(job.key), "run", params);
    }

    pub fn output_click(&mut self, click: Click, job: RunJob) {
        match click {
            Click::Run => self.request_run(job),
            Click::Stop => self.send(Request::Action, "run.reset", json!({})),
            Click::Clear => {
                self.outputs.remove(&job.key);
            }
        }
    }
}

/// The same lines in another project are other code.
// Cited in [[Development/Execution]]
fn trust_key(job: &RunJob) -> String {
    format!("{}\n{}", job.cite.as_deref().unwrap_or_default(), job.code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_can_run() {
        let text = "a\n```py\n1\n```\n```txt\nx\n```\n```py\n1\n```\n![[r:a.py]]\n```py\nopen";
        let segs = [
            json!({"type": "code", "lang": "py", "code": "1", "runnable": true}),
            json!({"type": "code", "lang": "txt", "code": "x", "runnable": false}),
            json!({"type": "cite", "cite": "![[r:a.py]]", "lang": "py", "code": "2", "runnable": true}),
        ];
        let (blocks, cites) = slots("N", text, &segs, &Outputs::new());
        let mut lines: Vec<_> = blocks.keys().copied().collect();
        lines.sort();
        assert_eq!(lines, [1, 7]); // not the text block, not the unfinished one
        assert_ne!(blocks[&1].job.key, blocks[&7].job.key);
        assert_eq!(
            cites[0].as_ref().and_then(|s| s.job.cite.as_deref()),
            Some("![[r:a.py]]")
        );
    }
}
