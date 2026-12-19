//! The rows of a panel of settings, the Export page's and Properties: each setting's name on
//! the right of a column of names, and what is set in it after that, so that the names and
//! the fields of the whole panel are in line.

/// How wide the column of the settings' names is.
pub(crate) const NAME_WIDTH: f32 = 96.0;
/// And in the Tool Properties panel, as wide as the longest of the tools' (*Squash &
/// Stretch*).
pub(crate) const TOOL_NAME_WIDTH: f32 = 110.0;
/// How wide a setting's list or text field is.
pub(crate) const FIELD_WIDTH: f32 = 160.0;

/// A setting's name, in its column: the first cell of a row, or of a grid's row. The column
/// is always as wide: a name longer than it runs out to the left, and does not push what is
/// set after it out of line.
pub(crate) fn name(ui: &mut egui::Ui, name: impl Into<egui::WidgetText>) -> egui::Response {
    name_in(ui, NAME_WIDTH, name)
}

/// The same in a column `width` wide.
fn name_in(ui: &mut egui::Ui, width: f32, name: impl Into<egui::WidgetText>) -> egui::Response {
    let height = ui.spacing().interact_size.y;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    // Painted against the column's right side, not laid out, so that nothing is allocated
    // past the column whatever the name's length.
    let galley = name.into().into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Body);
    let at = egui::pos2(rect.right() - galley.size().x, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(at, galley, ui.visuals().text_color());
    response
}

/// A row of settings: its name, and what is set in it after that.
pub(crate) fn row<R>(ui: &mut egui::Ui, title: impl Into<egui::WidgetText>, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    row_in(ui, NAME_WIDTH, title, add)
}

/// The same with the names in a column `width` wide, for a window whose names are longer.
pub(crate) fn row_in<R>(ui: &mut egui::Ui, width: f32, title: impl Into<egui::WidgetText>, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.horizontal_top(|ui| {
        name_in(ui, width, title);
        add(ui)
    })
    .inner
}

/// Keep the keyboard in a text field that is being typed in. The focus is asked for only while
/// the field is without it: asked for again, egui forgets that the arrows are the field's, and
/// an arrow takes the focus to another widget.
pub(crate) fn keep_focus(field: &egui::Response) {
    if !field.has_focus() {
        field.request_focus();
    }
}

/// Where the settings of the tool in hand are drawn: one after another in the tool options
/// bar, or in the Tool Properties panel as rows of a name and what is set, as the other panels
/// of settings have them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    Bar,
    Panel,
}

impl Place {
    /// A row: in the panel, the name in its column and what is set after it, wrapped to the
    /// panel's width; in the bar, what is set alone.
    pub(crate) fn row<R>(self, ui: &mut egui::Ui, title: impl Into<egui::WidgetText>, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
        match self {
            Place::Bar => add(ui),
            Place::Panel => {
                ui.horizontal_top(|ui| {
                    name_in(ui, TOOL_NAME_WIDTH, title);
                    ui.horizontal_wrapped(add).inner
                })
                .inner
            }
        }
    }

    /// A line of text that says what to do or what is so: in the panel, under the fields.
    pub(crate) fn note(self, ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) -> egui::Response {
        self.row(ui, "", |ui| ui.label(text))
    }

    /// What is written on a slider or a number in the bar, which the panel has in its
    /// column of names instead.
    pub(crate) fn on_bar(self, text: &str) -> &str {
        match self {
            Place::Bar => text,
            Place::Panel => "",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is set after a name starts at the same place whatever the name's length, a name
    /// longer than the column too.
    #[test]
    fn a_long_name_leaves_its_field_in_line() {
        let ctx = egui::Context::default();
        let mut lefts = Vec::new();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            for title in ["Pivot", "Squash & Stretch", "A name far longer than the column of names is wide"] {
                lefts.push(row(ui, title, |ui| ui.button("x")).rect.left());
            }
        });
        output.textures_delta.clear();
        assert!(lefts.windows(2).all(|two| (two[0] - two[1]).abs() < 0.01), "{lefts:?}");
    }
}
