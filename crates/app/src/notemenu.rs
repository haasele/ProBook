//! The note context menu (add link, format, paragraph, insert, clipboard) and what its entries do.
use crate::edit::{self, Edit};
use crate::icons;
use crate::widgets;
use eframe::egui;

pub enum NoteAction {
    Edit(Edit),
    SelectAll,
    Cut,
    Copy,
    Paste,
    Bundle,
    Render,
}

fn item(
    ui: &mut egui::Ui,
    icon: char,
    label: &str,
    action: NoteAction,
    out: &mut Option<NoteAction>,
) {
    if widgets::menu_item(ui, icon, label, false).clicked() {
        *out = Some(action);
        ui.close();
    }
}

pub fn note_menu(ui: &mut egui::Ui) -> Option<NoteAction> {
    let mut out = None;
    widgets::menu(ui, widgets::MENU);
    item(
        ui,
        icons::ADD_LINK,
        "Add link",
        NoteAction::Edit(Edit::Wrap("[[", "]]")),
        &mut out,
    );
    item(
        ui,
        icons::LINK,
        "Add external link",
        NoteAction::Edit(Edit::ExternalLink),
        &mut out,
    );
    ui.separator();
    item(
        ui,
        icons::SELECT_ALL,
        "Select all",
        NoteAction::SelectAll,
        &mut out,
    );
    widgets::submenu_item(ui, icons::FORMAT_BOLD, "Format", |ui| {
        item(
            ui,
            icons::FORMAT_BOLD,
            "Bold",
            NoteAction::Edit(Edit::Wrap("**", "**")),
            &mut out,
        );
        item(
            ui,
            icons::FORMAT_ITALIC,
            "Italic",
            NoteAction::Edit(Edit::Wrap("*", "*")),
            &mut out,
        );
        item(
            ui,
            icons::STRIKETHROUGH_S,
            "Strikethrough",
            NoteAction::Edit(Edit::Wrap("~~", "~~")),
            &mut out,
        );
        item(
            ui,
            icons::INK_HIGHLIGHTER,
            "Highlight",
            NoteAction::Edit(Edit::Wrap("==", "==")),
            &mut out,
        );
        item(
            ui,
            icons::CODE,
            "Code",
            NoteAction::Edit(Edit::Wrap("`", "`")),
            &mut out,
        );
        ui.separator();
        item(
            ui,
            icons::FORMAT_CLEAR,
            "Clear formatting",
            NoteAction::Edit(Edit::ClearFormat),
            &mut out,
        );
    });
    widgets::submenu_item(ui, icons::FORMAT_PARAGRAPH, "Paragraph", |ui| {
        item(
            ui,
            icons::FORMAT_LIST_BULLETED,
            "Bullet list",
            NoteAction::Edit(Edit::Prefix("- ")),
            &mut out,
        );
        item(
            ui,
            icons::FORMAT_LIST_NUMBERED,
            "Numbered list",
            NoteAction::Edit(Edit::Numbered),
            &mut out,
        );
        item(
            ui,
            icons::TASK_ALT,
            "Task list",
            NoteAction::Edit(Edit::Prefix("- [ ] ")),
            &mut out,
        );
        item(
            ui,
            icons::FORMAT_QUOTE,
            "Quote",
            NoteAction::Edit(Edit::Prefix("> ")),
            &mut out,
        );
        ui.separator();
        for level in 1..=4 {
            item(
                ui,
                icons::TITLE,
                &format!("Heading {level}"),
                NoteAction::Edit(Edit::Heading(level)),
                &mut out,
            );
        }
    });
    widgets::submenu_item(ui, icons::ADD_CIRCLE, "Insert", |ui| {
        item(
            ui,
            icons::TABLE,
            "Table",
            NoteAction::Edit(Edit::Insert(edit::TABLE, 2)),
            &mut out,
        );
        item(
            ui,
            icons::STICKY_NOTE_2,
            "Callout",
            NoteAction::Edit(Edit::Insert(edit::CALLOUT, 10)),
            &mut out,
        );
        item(
            ui,
            icons::CODE_BLOCKS,
            "Code block",
            NoteAction::Edit(Edit::Insert(edit::CODE, 4)),
            &mut out,
        );
        item(
            ui,
            icons::FORMAT_QUOTE,
            "Citation from a repository",
            NoteAction::Edit(Edit::Insert("![[]]\n", 3)),
            &mut out,
        );
        item(
            ui,
            icons::HORIZONTAL_RULE,
            "Horizontal rule",
            NoteAction::Edit(Edit::Insert("---\n", 4)),
            &mut out,
        );
    });
    ui.separator();
    item(ui, icons::CONTENT_CUT, "Cut", NoteAction::Cut, &mut out);
    item(ui, icons::CONTENT_COPY, "Copy", NoteAction::Copy, &mut out);
    item(
        ui,
        icons::CONTENT_PASTE,
        "Paste",
        NoteAction::Paste,
        &mut out,
    );
    ui.separator();
    item(
        ui,
        icons::INVENTORY_2,
        "Create bundle…",
        NoteAction::Bundle,
        &mut out,
    );
    item(
        ui,
        icons::HTML,
        "Render page…",
        NoteAction::Render,
        &mut out,
    );
    out
}

fn byte_at(text: &str, chars: usize) -> usize {
    text.char_indices()
        .nth(chars)
        .map_or(text.len(), |(b, _)| b)
}

/// Runs an editing action on `text`; returns the new selection if it changed.
pub fn apply(
    ctx: &egui::Context,
    text: &mut String,
    range: (usize, usize),
    action: NoteAction,
) -> Option<(usize, usize)> {
    let (a, b) = (range.0.min(range.1), range.0.max(range.1));
    match action {
        NoteAction::Edit(e) => Some(edit::apply(text, a, b, &e)),
        NoteAction::SelectAll => Some((0, text.chars().count())),
        NoteAction::Copy => {
            if a != b {
                ctx.copy_text(text[byte_at(text, a)..byte_at(text, b)].to_string());
            }
            None
        }
        NoteAction::Cut => {
            if a == b {
                return None;
            }
            let (ba, bb) = (byte_at(text, a), byte_at(text, b));
            ctx.copy_text(text[ba..bb].to_string());
            text.replace_range(ba..bb, "");
            Some((a, a))
        }
        NoteAction::Paste => {
            // The system clipboard arrives as a paste event in the next frame.
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            None
        }
        NoteAction::Bundle | NoteAction::Render => None,
    }
}
