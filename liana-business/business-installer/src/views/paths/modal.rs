use crate::{
    state::{
        views::paths::{EditPathModalState, TimelockUnit},
        Msg, State,
    },
    views::format_last_edit_info,
};
use iced::{
    mouse,
    widget::{column, mouse_area, row, Space},
    Alignment,
};
use liana_i18n::t;
use liana_ui::{
    component::{
        button::{btn_cancel, btn_save},
        checkbox::labelled_checkbox,
        form,
        list::KEY_ALIAS_WIDTH,
        modal::{modal_view, ModalWidth},
        pick_list, text,
    },
    spacing::{HSpacing, VSpacing},
    theme,
    widget::*,
};
use std::fmt;

fn compact_label<'a>(label: impl Into<String>) -> Element<'a, Msg> {
    text::new::b5_medium(label.into())
        .style(theme::text::primary)
        .into()
}

/// The name of a key and, when it has one, its identity in parentheses.
fn key_label(name: String, identity: String) -> Element<'static, Msg> {
    let name = TruncatedText::new(name, text::new::CAPTION_SPEC).tooltip();
    if identity.is_empty() {
        return name.into();
    }
    let identity = TruncatedText::new(format!("({identity})"), text::new::CAPTION_SPEC)
        .middle_before('@')
        .tooltip();
    row![Container::new(name).max_width(KEY_ALIAS_WIDTH), identity]
        .spacing(HSpacing::XS)
        .into()
}

pub fn path_modal_view(state: &State) -> Option<Element<'_, Msg>> {
    if let Some(modal_state) = &state.views.paths.edit_path_modal {
        return Some(edit_path_modal_view(state, modal_state));
    }
    None
}

pub fn edit_path_modal_view<'a>(
    state: &'a State,
    modal_state: &'a EditPathModalState,
) -> Element<'a, Msg> {
    // Fixed width for labels and inputs for alignment
    const LABEL_WIDTH: f32 = 140.0;
    const INPUT_WIDTH: f32 = 110.0;

    // Header
    let title = if modal_state.is_primary {
        t!("business-edit-primary-path")
    } else if modal_state.path_index.is_some() {
        t!("business-edit-recovery-path")
    } else {
        t!("business-create-new-path")
    };

    // Get last edit info for the path being edited
    let current_user_email_lower = state.views.login.email.form.value.to_lowercase();
    let last_edit_info: Option<Element<'_, Msg>> = if modal_state.is_primary {
        format_last_edit_info(
            state.app.primary_path().last_edited,
            state.app.primary_path().last_editor,
            state,
            &current_user_email_lower,
        )
    } else if let Some(idx) = modal_state.path_index {
        state.app.secondary_paths().get(idx).and_then(|secondary| {
            format_last_edit_info(
                secondary.path.last_edited,
                secondary.path.last_editor,
                state,
                &current_user_email_lower,
            )
        })
    } else {
        None
    };

    // Key selection section
    let keys_label = compact_label(t!("business-keys-in-path"));

    let keys_column = if state.app.keys().is_empty() {
        column![text::new::caption(t!("business-no-keys-available")).style(theme::text::secondary)]
            .spacing(VSpacing::S)
    } else {
        let mut col = column![].spacing(VSpacing::S);
        for (key_id, key) in state.app.keys().iter() {
            let is_selected = modal_state.selected_key_ids.contains(key_id);
            let name = if key.alias.is_empty() {
                t!("business-key-number", id = key_id)
            } else {
                key.alias.clone()
            };
            let toggle = Msg::TemplateToggleKeyInPath(*key_id);
            let label = mouse_area(key_label(name, key.identity.to_string()))
                .interaction(mouse::Interaction::Pointer)
                .on_press(toggle.clone());
            col = col.push(labelled_checkbox(label, is_selected, move |_| {
                toggle.clone()
            }));
        }
        col
    };

    // Threshold validation
    let selected_count = modal_state.selected_key_ids.len();
    let threshold_enabled = selected_count > 1;

    let (threshold_valid, threshold_warning) = if !threshold_enabled {
        (true, None)
    } else if modal_state.threshold.is_empty() {
        (false, None)
    } else if let Ok(n) = modal_state.threshold.parse::<usize>() {
        if n == 0 || n > selected_count {
            (false, Some(t!("business-invalid-threshold")))
        } else {
            (true, None)
        }
    } else {
        (false, Some(t!("business-invalid-threshold")))
    };

    // Threshold row (only shown when 2+ keys are selected)
    let threshold_row: Option<Element<'_, Msg>> = threshold_enabled.then_some({
        let threshold_label_text = t!("business-threshold-range", count = selected_count);
        let threshold_label = compact_label(threshold_label_text);
        let threshold_value = form::Value {
            value: modal_state.threshold.clone(),
            warning: None,
            valid: threshold_valid || modal_state.threshold.is_empty(),
        };
        let input = row![
            Container::new(threshold_label).width(LABEL_WIDTH),
            Container::new(
                form::Form::new("n", &threshold_value, Msg::TemplateUpdateThreshold).compact(),
            )
            .width(INPUT_WIDTH)
        ]
        .spacing(HSpacing::M)
        .align_y(Alignment::Center);

        let warning = threshold_warning.map(|warning| {
            row![
                Space::with_width(LABEL_WIDTH + HSpacing::M.pixels() as f32),
                text::new::small_caption(warning).style(theme::text::warning)
            ]
        });

        column![input, warning].spacing(VSpacing::XS).into()
    });

    // Timelock validation and row (only for non-primary paths)
    let (timelock_valid, timelock_section) = if modal_state.is_primary {
        (true, None)
    } else if let Some(value_str) = &modal_state.timelock_value {
        let is_empty = value_str.is_empty();

        // Parse the input value and compute capped blocks for duplicate detection
        let parsed_value = value_str.parse::<u64>().ok();
        let current_blocks = parsed_value
            .map(|v| modal_state.timelock_unit.to_blocks_capped(v))
            .unwrap_or(0);

        let (valid, warning) = if is_empty {
            (false, None)
        } else if current_blocks == 0 {
            (false, Some(t!("business-timelock-zero")))
        } else if parsed_value.is_some_and(|v| v > modal_state.timelock_unit.max_value()) {
            (
                false,
                Some(t!(
                    "business-max-unit",
                    max = modal_state.timelock_unit.max_value(),
                    unit = timelock_unit_label(modal_state.timelock_unit)
                )),
            )
        } else {
            // Check for duplicate timelocks
            let duplicate =
                state
                    .app
                    .secondary_paths()
                    .iter()
                    .enumerate()
                    .any(|(idx, secondary)| {
                        modal_state.path_index != Some(idx)
                            && secondary.timelock.blocks == current_blocks
                    });
            if duplicate {
                (false, Some(t!("business-duplicate-timelock")))
            } else {
                (true, None)
            }
        };

        let timelock_value = form::Value {
            value: value_str.clone(),
            warning: None,
            valid: valid || is_empty,
        };
        let timelock_options = timelock_unit_options();
        let selected_timelock_unit = TimelockUnitOption {
            label: timelock_unit_label(modal_state.timelock_unit),
            unit: modal_state.timelock_unit,
        };

        let input = row![
            Container::new(compact_label(t!("business-timelock"))).width(LABEL_WIDTH),
            Container::new(
                form::Form::new("0", &timelock_value, Msg::TemplateUpdateTimelock).compact(),
            )
            .width(INPUT_WIDTH),
            pick_list::pick_list(timelock_options, Some(selected_timelock_unit), |option| {
                Msg::TemplateUpdateTimelockUnit(option.unit)
            },)
            .width(100.0)
        ]
        .spacing(HSpacing::M)
        .align_y(Alignment::Center);

        let label = warning
            .map(|w| text::new::small_caption(w).style(theme::text::warning))
            .or_else(|| {
                let hint = t!(
                    "business-max-unit-label",
                    max = modal_state.timelock_unit.max_value(),
                    unit = timelock_unit_label(modal_state.timelock_unit)
                );
                Some(text::new::small_caption(hint).style(theme::text::secondary))
            });

        let label = label.map(|l| row![Space::with_width(LABEL_WIDTH + 10.0), l]);

        let section = column![input, label].spacing(VSpacing::XS);

        (valid, Some(section))
    } else {
        (true, None)
    };

    // Footer buttons
    let has_keys = !modal_state.selected_key_ids.is_empty();
    let can_save = has_keys && threshold_valid && (modal_state.is_primary || timelock_valid);

    let save_button = btn_save(can_save.then_some(Msg::TemplateSavePath), true);

    let footer = row![
        Space::fill_width(),
        btn_cancel(Some(Msg::TemplateCancelPathModal)),
        save_button
    ]
    .spacing(HSpacing::M);

    let body = column![
        last_edit_info,
        keys_label,
        keys_column,
        threshold_row,
        timelock_section,
        footer
    ]
    .spacing(VSpacing::M);

    modal_view(
        Some(title.to_string()),
        None,
        Some(Msg::TemplateCancelPathModal),
        ModalWidth::M,
        body,
    )
}

#[derive(Clone, PartialEq, Eq)]
struct TimelockUnitOption {
    unit: TimelockUnit,
    label: String,
}

impl fmt::Display for TimelockUnitOption {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label)
    }
}

fn timelock_unit_options() -> [TimelockUnitOption; 4] {
    TimelockUnit::ALL.map(|unit| TimelockUnitOption {
        label: timelock_unit_label(unit),
        unit,
    })
}

fn timelock_unit_label(unit: TimelockUnit) -> String {
    match unit {
        TimelockUnit::Blocks => t!("common-blocks"),
        TimelockUnit::Hours => t!("business-timelock-unit-hours"),
        TimelockUnit::Days => t!("business-timelock-unit-days"),
        TimelockUnit::Months => t!("business-timelock-unit-months"),
    }
}
