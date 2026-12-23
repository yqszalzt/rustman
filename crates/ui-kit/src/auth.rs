//! Authorization editor.

use std::hash::Hash;

use egui::{pos2, vec2, Align2, ComboBox, Rect, Response, RichText, Sense, TextStyle, Ui};
use rustman_core::{ApiKeyLocation, Auth, AuthKind};

use crate::icons::{paint_icon_button, Icon};
use crate::theme::{muted, pal};
use crate::widgets::input;

const LABEL_W: f32 = 92.0;
const ROW_H: f32 = 28.0;
const EYE_W: f32 = 28.0;

/// One form row: a fixed-width label, then the field given the width it may take.
fn row<R>(ui: &mut Ui, label: &str, add_field: impl FnOnce(&mut Ui, f32) -> R) -> R {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(LABEL_W, ROW_H), Sense::hover());
        if !label.is_empty() && ui.is_rect_visible(rect) {
            ui.painter().text(
                rect.left_center(),
                Align2::LEFT_CENTER,
                label,
                TextStyle::Body.resolve(ui.style()),
                pal(ui).muted,
            );
        }
        let width = ui.available_width().clamp(120.0, 420.0);
        add_field(ui, width)
    })
    .inner
}

/// Type selector plus the fields of the selected type. Returns true when anything changed.
pub fn auth_editor(
    ui: &mut Ui,
    id_salt: impl Hash,
    auth: &mut Auth,
    allow_inherit: bool,
    inherit_hint: &str,
) -> bool {
    let id = ui.make_persistent_id(id_salt);
    let mut changed = false;

    row(ui, "Type", |ui, width| {
        let before = auth.kind;
        ComboBox::from_id_salt(id.with("kind"))
            .width(width.min(240.0))
            .selected_text(auth.kind.label())
            .show_ui(ui, |ui| {
                for kind in AuthKind::ALL {
                    if kind == AuthKind::Inherit && !allow_inherit {
                        continue;
                    }
                    ui.selectable_value(&mut auth.kind, kind, kind.label());
                }
            });
        changed |= auth.kind != before;
    });

    match auth.kind {
        AuthKind::Inherit => {
            row(ui, "", |ui, _| {
                ui.label(RichText::new(inherit_hint).color(muted(ui)));
            });
        }
        AuthKind::None => {
            row(ui, "", |ui, _| {
                ui.label(RichText::new("No authorization will be sent.").color(muted(ui)));
            });
        }
        AuthKind::Bearer => {
            changed |= row(ui, "Token", |ui, width| {
                secret(
                    ui,
                    id.with("bearer"),
                    &mut auth.bearer_token,
                    "Token",
                    width,
                )
            });
        }
        AuthKind::Basic => {
            changed |= row(ui, "Username", |ui, width| {
                text(ui, &mut auth.basic_username, "Username", width)
            });
            changed |= row(ui, "Password", |ui, width| {
                secret(
                    ui,
                    id.with("basic"),
                    &mut auth.basic_password,
                    "Password",
                    width,
                )
            });
        }
        AuthKind::ApiKey => {
            changed |= row(ui, "Key", |ui, width| {
                text(ui, &mut auth.api_key_name, "Key", width)
            });
            changed |= row(ui, "Value", |ui, width| {
                secret(
                    ui,
                    id.with("api_key"),
                    &mut auth.api_key_value,
                    "Value",
                    width,
                )
            });
            row(ui, "Add to", |ui, width| {
                let before = auth.api_key_location;
                ComboBox::from_id_salt(id.with("location"))
                    .width(width.min(180.0))
                    .selected_text(auth.api_key_location.label())
                    .show_ui(ui, |ui| {
                        for loc in ApiKeyLocation::ALL {
                            ui.selectable_value(&mut auth.api_key_location, loc, loc.label());
                        }
                    });
                changed |= auth.api_key_location != before;
            });
        }
    }

    if matches!(
        auth.kind,
        AuthKind::Bearer | AuthKind::Basic | AuthKind::ApiKey
    ) {
        ui.add_space(4.0);
        ui.label(
            RichText::new(
                "Tip: use {{variable}} to reference collection and environment variables.",
            )
            .small()
            .color(muted(ui)),
        );
    }
    changed
}

fn secret(ui: &mut Ui, id: egui::Id, value: &mut String, hint: &str, width: f32) -> bool {
    let show = ui.data(|d| d.get_temp::<bool>(id).unwrap_or(false));
    let edited = ui
        .add(
            input(value)
                .hint_text(hint)
                .password(!show)
                .desired_width(width - EYE_W - ui.spacing().item_spacing.x),
        )
        .changed();
    let (icon, tip) = if show {
        (Icon::EyeOff, "Hide value")
    } else {
        (Icon::Eye, "Show value")
    };
    if eye_button(ui, icon, tip).clicked() {
        ui.data_mut(|d| d.insert_temp(id, !show));
    }
    edited
}

fn eye_button(ui: &mut Ui, icon: Icon, tooltip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(EYE_W, ROW_H), Sense::click());
    let square = Rect::from_center_size(
        pos2(rect.center().x, rect.center().y),
        vec2(EYE_W, EYE_W.min(ROW_H)),
    );
    paint_icon_button(ui, square, &resp, icon, 16.0);
    resp.on_hover_text(tooltip)
}

fn text(ui: &mut Ui, value: &mut String, hint: &'static str, width: f32) -> bool {
    ui.add(input(value).hint_text(hint).desired_width(width))
        .changed()
}
