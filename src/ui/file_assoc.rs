use crate::file_assoc::{AssocError, FileAssociations, Outcome, FORMATS};
use crate::i18n::{Language, TextKey};
use egui::{Align, Align2, Context, Layout, Margin, RichText, Vec2};

/// Startup question about making Mesh the default application.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prompt {
    Asking,
    /// Accepted: closes once the change is verified, or shows what went wrong.
    Accepted,
}

pub enum PromptAction {
    Accept,
    Dismiss,
}

fn error_text(lang: Language, error: &AssocError) -> String {
    match error {
        AssocError::ToolMissing => lang.t(TextKey::AssocToolMissing).to_string(),
        AssocError::CommandFailed(detail) => {
            format!("{} ({})", lang.t(TextKey::AssocCommandFailed), detail)
        }
    }
}

/// Success needs no message: the state of each format already shows it.
fn failure_text(lang: Language, assoc: &FileAssociations) -> Option<String> {
    match assoc.outcome()? {
        Outcome::Applied => None,
        Outcome::NotApplied(formats) => {
            Some(format!("{} {}", lang.t(TextKey::AssocNotApplied), formats.join(", ")))
        }
        Outcome::Failed(error) => Some(error_text(lang, error)),
    }
}

/// Settings section. Returns the formats the user asked to associate.
pub fn render_section(
    ui: &mut egui::Ui,
    lang: Language,
    installed: bool,
    assoc: &FileAssociations,
) -> Option<Vec<usize>> {
    if !installed {
        ui.label(lang.t(TextKey::AssocDesktopMissing));
        return None;
    }

    let mut request = None;
    match assoc.states() {
        None => {
            ui.spinner();
        }
        Some(Err(error)) => {
            // A failed change already shows its own message below.
            if assoc.outcome().is_none() {
                ui.label(error_text(lang, error));
            }
        }
        Some(Ok(states)) => {
            let enabled = !assoc.is_busy();
            let any_missing = states.contains(&false);
            ui.with_layout(Layout::top_down(Align::Max), |ui| {
                let button = egui::Button::new(lang.t(TextKey::AssocAll));
                if ui.add_enabled(enabled && any_missing, button).clicked() {
                    request = Some((0..FORMATS.len()).collect());
                }
            });
            for (i, (format, &is_default)) in FORMATS.iter().zip(states).enumerate() {
                ui.horizontal(|ui| {
                    ui.label(format.label);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if is_default {
                            ui.label(format!("✔ {}", lang.t(TextKey::AssocDefault)));
                        } else {
                            let button = egui::Button::new(lang.t(TextKey::MakeDefault));
                            if ui.add_enabled(enabled, button).clicked() {
                                request = Some(vec![i]);
                            }
                            ui.label(RichText::new(lang.t(TextKey::AssocNotDefault)).weak());
                        }
                    });
                });
            }
        }
    }

    // Errors take the place of the hint, so the menu still fits in the default window.
    match failure_text(lang, assoc) {
        Some(text) => ui.label(text),
        None => ui.label(RichText::new(lang.t(TextKey::AssocHint)).weak().small()),
    };
    request
}

fn app_icon(ctx: &Context) -> Option<egui::TextureHandle> {
    let id = egui::Id::new("file_assoc_prompt_icon");
    if let Some(texture) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(texture);
    }
    let bytes = include_bytes!("../../packaging/linux/assets/icons/hicolor/128x128/apps/mesh.png");
    let rgba = image::load_from_memory(bytes).ok()?.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    let image = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
    let texture = ctx.load_texture("file_assoc_prompt_icon", image, Default::default());
    ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
    Some(texture)
}

/// Non-modal panel at the top of the window, so the model stays visible and usable.
pub fn render_prompt(
    ctx: &Context,
    lang: Language,
    prompt: Prompt,
    assoc: &FileAssociations,
) -> Option<PromptAction> {
    let failure = match prompt {
        Prompt::Accepted => failure_text(lang, assoc),
        Prompt::Asking => None,
    };
    let width = (ctx.content_rect().width() - 64.0).min(340.0);

    let mut action = None;
    egui::Area::new(egui::Id::new("file_assoc_prompt"))
        .anchor(Align2::CENTER_TOP, Vec2::new(0.0, 16.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Frame::window(&ctx.global_style())
                .shadow(egui::Shadow::NONE)
                .corner_radius(10)
                .inner_margin(Margin::same(16))
                .show(ui, |ui| {
                    ui.set_width(width);
                    ui.style_mut().interaction.selectable_labels = false;
                    ui.spacing_mut().button_padding = Vec2::new(14.0, 6.0);

                    ui.horizontal_top(|ui| {
                        if let Some(icon) = app_icon(ctx) {
                            ui.image((icon.id(), Vec2::splat(40.0)));
                            ui.add_space(6.0);
                        }
                        ui.vertical(|ui| {
                            if let Some(ref text) = failure {
                                ui.label(RichText::new(text).strong());
                                return;
                            }
                            ui.label(RichText::new(lang.t(TextKey::AssocPrompt)).strong().size(15.0));
                            let formats: Vec<_> = FORMATS.iter().map(|f| f.label).collect();
                            ui.label(RichText::new(formats.join("  ·  ")).weak().size(11.0));
                        });
                    });
                    ui.add_space(12.0);

                    let row = Vec2::new(width, 28.0);
                    ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
                        if failure.is_some() {
                            if ui.add(egui::Button::new("OK").corner_radius(6)).clicked() {
                                action = Some(PromptAction::Dismiss);
                            }
                            return;
                        }
                        let accent = egui::Color32::from_rgb(0x2F, 0x6F, 0xDE);
                        let accept = egui::Button::new(
                            RichText::new(lang.t(TextKey::MakeDefault)).color(egui::Color32::WHITE),
                        )
                        .fill(accent)
                        .corner_radius(6);
                        let asking = prompt == Prompt::Asking;
                        if ui.add_enabled(asking, accept).clicked() {
                            action = Some(PromptAction::Accept);
                        }
                        let decline = egui::Button::new(lang.t(TextKey::NotNow))
                            .frame_when_inactive(false)
                            .corner_radius(6);
                        if ui.add_enabled(asking, decline).clicked() {
                            action = Some(PromptAction::Dismiss);
                        }
                        if !asking {
                            ui.spinner();
                        }
                    });
                });
        });
    action
}
