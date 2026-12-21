//! The Attach Image and Attach PDF Underlay dialogs (IMAGEATTACH, PDFATTACH and ATTACH from a menu,
//! the ribbon or the command line): the file with a preview (a PDF's pages as thumbnails to choose
//! from), the path type it is saved with, and where, how large and how turned it goes. Fit to view
//! sizes and centres it in the view; otherwise the insertion point, the scale and the rotation are
//! each typed in the dialog or picked on screen once it closes, at the command's own prompts
//! ([`feed_pending`] answers the others).

use egui::{ColorImage, TextureHandle, vec2};
use serde_json::{Value, json};

use crate::CadApp;

/// How the attached file's path is saved in the drawing (the commands' `pathType`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum PathType {
    #[default]
    Full,
    Relative,
    NoPath,
}

impl PathType {
    const ALL: [PathType; 3] = [PathType::Full, PathType::Relative, PathType::NoPath];

    /// The commands' `pathType` parameter.
    fn param(self) -> &'static str {
        match self {
            PathType::Full => "full",
            PathType::Relative => "relative",
            PathType::NoPath => "none",
        }
    }

    /// The keyword the commands' "Path type" prompt takes.
    fn keyword(self) -> &'static str {
        match self {
            PathType::Full => "Full",
            PathType::Relative => "Relative",
            PathType::NoPath => "None",
        }
    }

    fn label(self) -> &'static str {
        match self {
            PathType::Full => crate::tl!("Full path"),
            PathType::Relative => crate::tl!("Relative path"),
            PathType::NoPath => crate::tl!("No path"),
        }
    }
}

/// The Attach Image dialog's choices, kept between frames.
#[derive(Clone)]
struct ImageDlg {
    path: String,
    path_type: PathType,
    /// Fill most of the view, centred (the insertion point and the scale are not used).
    fit: bool,
    at: [f64; 2],
    /// The image's width in drawing units.
    scale: f64,
    /// Degrees.
    rotation: f64,
    /// Specify on screen: the insertion point, the scale, the rotation.
    on_screen: [bool; 3],
    /// Why the file shows no preview.
    error: Option<String>,
    preview: Option<TextureHandle>,
}

impl Default for ImageDlg {
    fn default() -> Self {
        ImageDlg {
            path: String::new(),
            path_type: PathType::Full,
            fit: true,
            at: [0.0, 0.0],
            scale: 1.0,
            rotation: 0.0,
            on_screen: [false; 3],
            error: None,
            preview: None,
        }
    }
}

/// The Attach PDF Underlay dialog's choices, kept between frames.
#[derive(Clone)]
struct PdfDlg {
    path: String,
    path_type: PathType,
    /// From 1.
    page: i32,
    /// Fill most of the view, centred (the insertion point and the scale are not used).
    fit: bool,
    at: [f64; 2],
    /// Drawing units per inch.
    scale: f64,
    /// Degrees.
    rotation: f64,
    /// Specify on screen: the insertion point, the scale, the rotation.
    on_screen: [bool; 3],
    /// A thumbnail per page of the file, once its pages are counted.
    thumbs: Option<Vec<Option<TextureHandle>>>,
    /// Why the file's pages can't be listed.
    pages_error: Option<String>,
    preview: Option<TextureHandle>,
    /// Why the chosen page shows no preview.
    error: Option<String>,
}

impl Default for PdfDlg {
    fn default() -> Self {
        PdfDlg {
            path: String::new(),
            path_type: PathType::Full,
            page: 1,
            fit: true,
            at: [0.0, 0.0],
            scale: 25.4,
            rotation: 0.0,
            on_screen: [false; 3],
            thumbs: None,
            pages_error: None,
            preview: None,
            error: None,
        }
    }
}

/// The path type list.
fn path_type_row(ui: &mut egui::Ui, id: &str, path_type: &mut PathType) {
    ui.horizontal(|ui| {
        ui.label(crate::tl!("Path type"));
        craft_ui::ComboBox::from_id_salt(id).selected_text(path_type.label()).show_ui(ui, |ui| {
            for t in PathType::ALL {
                ui.selectable_value(path_type, t, t.label());
            }
        });
    });
}

/// Attach Image dialog: pick a raster image and set its path type, insertion, scale and rotation
/// with a live preview.
pub fn image_dialog(app: &mut CadApp, ctx: &egui::Context, open: &mut bool) {
    let id = egui::Id::unique("attach_image_state");
    let mut v = ctx.data_mut(|d| d.get_temp::<ImageDlg>(id)).unwrap_or_default();
    let (mut apply, mut cancel) = (false, false);
    egui::Window::new(crate::tl!("Attach Image")).id(egui::Id::unique("attach_image")).open(open).resizable(false).show(ctx, |ui| {
        ui.horizontal(|ui| {
            let label = ui.label(crate::tl!("File"));
            let resp = ui.text_edit_singleline(&mut v.path).labelled_by(label.id);
            if resp.changed() {
                v.error = None;
                v.preview = None;
            }
            if let Some(pick) = app.services.pick_file.as_ref()
                && ui.button(crate::tl!("Browse…")).clicked()
                && let Some(path) = pick("Images (PNG, JPEG, BMP, TIFF)", &["png", "jpg", "jpeg", "bmp", "tif", "tiff"])
            {
                v.path = path;
                v.error = None;
                v.preview = None;
            }
        });
        path_type_row(ui, "img_path_type", &mut v.path_type);
        // Fitted, the image fills most of the view, centred: a size in drawing units means little
        // before you know the drawing's (one unit is a dot in a plan drawn in millimetres).
        ui.checkbox(&mut v.fit, crate::tl!("Fit to view"));
        ui.add_enabled_ui(!v.fit, |ui| {
            ui.horizontal(|ui| {
                let l = ui.label(crate::tl!("Insertion point (x, y)"));
                ui.add(egui::DragValue::new(&mut v.at[0]).speed(0.1)).labelled_by(l.id);
                ui.add(egui::DragValue::new(&mut v.at[1]).speed(0.1));
                ui.checkbox(&mut v.on_screen[0], crate::tl!("Specify on screen"));
            });
            ui.horizontal(|ui| {
                let l = ui.label(crate::tl!("Scale (width in drawing units)"));
                ui.add(egui::DragValue::new(&mut v.scale).speed(0.1).range(0.000001..=1e9)).labelled_by(l.id);
                ui.checkbox(&mut v.on_screen[1], crate::tl!("Specify on screen"));
            });
        });
        ui.horizontal(|ui| {
            let l = ui.label(crate::tl!("Rotation (degrees)"));
            ui.add(egui::DragValue::new(&mut v.rotation).speed(1.0)).labelled_by(l.id);
            // A rotation picked on screen turns about the insertion point, which Fit to view places.
            ui.add_enabled(!v.fit, egui::Checkbox::new(&mut v.on_screen[2], crate::tl!("Specify on screen")));
        });
        ui.separator();
        // Preview
        if v.preview.is_none() && !v.path.trim().is_empty() && v.error.is_none() {
            if let Ok(bytes) = std::fs::read(&v.path) {
                if let Ok(img) = image::load_from_memory(&bytes) {
                    let rgba = img.to_rgba8();
                    let size = [rgba.width() as usize, rgba.height() as usize];
                    v.preview = Some(ui.ctx().load_texture(
                        "attach_image_preview",
                        ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()),
                        Default::default(),
                    ));
                } else {
                    v.error = Some(crate::tl!("Could not load the image file.").to_string());
                }
            } else {
                v.error = Some(crate::tl!("File not found.").to_string());
            }
        }
        if let Some(tex) = &v.preview {
            let mut s = tex.size_vec2();
            let k = (200.0 / s.x).min(160.0 / s.y).min(1.0);
            s *= k;
            ui.label(crate::tl!("Preview"));
            ui.image((tex.id(), s));
        } else if let Some(err) = &v.error {
            ui.label(err);
        }
        ui.separator();
        ui.horizontal(|ui| {
            apply = ui.button(crate::tl!("OK")).clicked();
            cancel = ui.button(crate::tl!("Cancel")).clicked();
        });
    });
    if apply && !v.path.trim().is_empty() {
        if !v.fit && v.on_screen.iter().any(|b| *b) {
            *open = false;
            let mut steps = vec![("Enter image file path", Feed::Text(v.path.trim().to_string())), ("Path type", Feed::Keyword(v.path_type.keyword()))];
            if !v.on_screen[0] {
                steps.push(("Specify insertion point", Feed::Point(v.at)));
            }
            if !v.on_screen[1] {
                steps.push(("Specify width", Feed::Text(v.scale.to_string())));
            }
            if !v.on_screen[2] {
                steps.push(("Specify rotation", Feed::Text(v.rotation.to_string())));
            }
            start_with_steps(app, ctx, "imageattach", steps);
        } else {
            let _ = app.run("imageattach", image_params(&v.path, v.path_type, v.fit, v.at, v.scale, v.rotation));
        }
    }
    if apply || cancel || !*open {
        ctx.data_mut(|d| d.remove::<ImageDlg>(id));
        *open = false;
    } else {
        ctx.data_mut(|d| d.insert_temp(id, v));
    }
}

/// Attach PDF Underlay dialog: pick a PDF, choose its page from the thumbnails, its path type,
/// insertion, scale and rotation, with a preview of the page.
pub fn pdf_dialog(app: &mut CadApp, ctx: &egui::Context, open: &mut bool) {
    let id = egui::Id::unique("attach_pdf_state");
    let mut v = ctx.data_mut(|d| d.get_temp::<PdfDlg>(id)).unwrap_or_default();
    let (mut apply, mut cancel) = (false, false);
    egui::Window::new(crate::tl!("Attach PDF Underlay"))
        .id(egui::Id::unique("attach_pdf"))
        .open(open)
        .resizable(false)
        .default_size(vec2(420.0, 320.0))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                let label = ui.label(crate::tl!("File"));
                let resp = ui.text_edit_singleline(&mut v.path).labelled_by(label.id);
                if resp.changed() {
                    v.thumbs = None;
                    v.pages_error = None;
                    v.preview = None;
                    v.error = None;
                }
                if let Some(pick) = app.services.pick_file.as_ref()
                    && ui.button(crate::tl!("Browse…")).clicked()
                    && let Some(path) = pick("PDF files", &["pdf"])
                {
                    v.path = path;
                    v.thumbs = None;
                    v.pages_error = None;
                    v.preview = None;
                    v.error = None;
                }
            });
            path_type_row(ui, "pdf_path_type", &mut v.path_type);
            ui.horizontal(|ui| {
                let l = ui.label(crate::tl!("Page"));
                ui.add(egui::DragValue::new(&mut v.page).range(1..=9999).speed(1.0)).labelled_by(l.id);
            });
            ui.checkbox(&mut v.fit, crate::tl!("Fit to view"));
            ui.add_enabled_ui(!v.fit, |ui| {
                ui.horizontal(|ui| {
                    let l = ui.label(crate::tl!("Insertion point (x, y)"));
                    ui.add(egui::DragValue::new(&mut v.at[0]).speed(0.1)).labelled_by(l.id);
                    ui.add(egui::DragValue::new(&mut v.at[1]).speed(0.1));
                    ui.checkbox(&mut v.on_screen[0], crate::tl!("Specify on screen"));
                });
                ui.horizontal(|ui| {
                    let l = ui.label(crate::tl!("Scale (drawing units per inch)"));
                    ui.add(egui::DragValue::new(&mut v.scale).speed(0.1).range(0.000001..=1e9)).labelled_by(l.id);
                    ui.checkbox(&mut v.on_screen[1], crate::tl!("Specify on screen"));
                });
            });
            ui.horizontal(|ui| {
                let l = ui.label(crate::tl!("Rotation (degrees)"));
                ui.add(egui::DragValue::new(&mut v.rotation).speed(1.0)).labelled_by(l.id);
                ui.add_enabled(!v.fit, egui::Checkbox::new(&mut v.on_screen[2], crate::tl!("Specify on screen")));
            });
            ui.separator();
            // Thumbnail panel for pages
            if !v.path.trim().is_empty() {
                if v.thumbs.is_none() && v.pages_error.is_none() {
                    // Fetch page count
                    let pages = app.session.execute("pdfunderlay.pages", &json!({ "path": v.path })).ok().and_then(|r| r["pages"].as_u64());
                    match pages {
                        Some(n @ 1..=500) => v.thumbs = Some(vec![None; n as usize]),
                        _ => v.pages_error = Some(crate::tl!("Could not read PDF pages.").to_string()),
                    }
                }
                if let Some(grid) = &mut v.thumbs {
                    ui.label(crate::tl!("Pages"));
                    egui::ScrollArea::vertical().max_height(200.0).show(ui, |ui| {
                        let cols = 4;
                        for row in 0..grid.len().div_ceil(cols) {
                            ui.horizontal(|ui| {
                                for col in 0..cols {
                                    let idx = row * cols + col;
                                    let Some(slot) = grid.get_mut(idx) else { break };
                                    if slot.is_none() {
                                        let thumb = app
                                            .session
                                            .execute("pdfunderlay.thumb", &json!({ "path": v.path, "page": idx + 1, "maxSize": 120 }))
                                            .ok()
                                            .and_then(|r| {
                                                let w = r["width"].as_u64()?;
                                                let h = r["height"].as_u64()?;
                                                let rgba = r["rgba"].as_str().and_then(draftcraft_engine::cmd::file::base64_decode)?;
                                                Some((w as usize, h as usize, rgba))
                                            });
                                        if let Some((w, h, rgba)) = thumb {
                                            *slot = Some(ui.ctx().load_texture(
                                                format!("attach_pdf_thumb_{idx}"),
                                                ColorImage::from_rgba_unmultiplied([w, h], &rgba),
                                                Default::default(),
                                            ));
                                        }
                                    }
                                    if let Some(tex) = slot {
                                        let mut s = tex.size_vec2();
                                        let k = (100.0 / s.x).min(100.0 / s.y).min(1.0);
                                        s *= k;
                                        if ui.add(egui::Image::new((tex.id(), s))).clicked() {
                                            v.page = i32::try_from(idx + 1).unwrap_or(1);
                                        }
                                    } else {
                                        ui.allocate_ui(vec2(100.0, 100.0), |_| {});
                                    }
                                }
                            });
                        }
                    });
                } else if let Some(err) = &v.pages_error {
                    ui.label(err);
                }
            }
            if v.preview.is_none() && !v.path.trim().is_empty() && v.error.is_none() {
                let thumb = app.session.execute("pdfunderlay.thumb", &json!({ "path": v.path, "page": v.page, "maxSize": 256 })).ok().and_then(|r| {
                    let w = r["width"].as_u64()?;
                    let h = r["height"].as_u64()?;
                    let rgba = r["rgba"].as_str().and_then(draftcraft_engine::cmd::file::base64_decode)?;
                    Some((w as usize, h as usize, rgba))
                });
                match thumb {
                    Some((w, h, rgba)) => {
                        v.preview = Some(ui.ctx().load_texture("attach_pdf_thumb", ColorImage::from_rgba_unmultiplied([w, h], &rgba), Default::default()));
                    }
                    None => v.error = Some(crate::tl!("Could not render the PDF page.").to_string()),
                }
            }
            if let Some(tex) = &v.preview {
                let mut s = tex.size_vec2();
                let k = (220.0 / s.x).min(180.0 / s.y).min(1.0);
                s *= k;
                ui.label(crate::tl!("Page preview"));
                ui.image((tex.id(), s));
            } else if let Some(err) = &v.error {
                ui.label(err);
            }
            ui.separator();
            ui.horizontal(|ui| {
                apply = ui.button(crate::tl!("OK")).clicked();
                cancel = ui.button(crate::tl!("Cancel")).clicked();
            });
        });
    if apply && !v.path.trim().is_empty() {
        if !v.fit && v.on_screen.iter().any(|b| *b) {
            *open = false;
            let mut steps = vec![
                ("Enter PDF file path", Feed::Text(v.path.trim().to_string())),
                ("Path type", Feed::Keyword(v.path_type.keyword())),
                ("Enter page number", Feed::Text(v.page.to_string())),
            ];
            if !v.on_screen[0] {
                steps.push(("Specify insertion point", Feed::Point(v.at)));
            }
            if !v.on_screen[1] {
                steps.push(("Specify scale", Feed::Text(v.scale.to_string())));
            }
            if !v.on_screen[2] {
                steps.push(("Specify rotation", Feed::Text(v.rotation.to_string())));
            }
            start_with_steps(app, ctx, "pdfattach", steps);
        } else {
            let _ = app.run("pdfattach", pdf_params(&v.path, v.page, v.path_type, v.fit, v.at, v.scale, v.rotation));
        }
    }
    if apply || cancel || !*open {
        ctx.data_mut(|d| d.remove::<PdfDlg>(id));
        *open = false;
    } else {
        ctx.data_mut(|d| d.insert_temp(id, v));
    }
}

/// IMAGEATTACH's parameters from the Attach Image dialog: fitted to the view, or where and how wide
/// the dialog says.
fn image_params(path: &str, path_type: PathType, fit: bool, at: [f64; 2], width: f64, rotation: f64) -> Value {
    if fit {
        json!({ "path": path, "pathType": path_type.param(), "fit": true, "rotation": rotation })
    } else {
        json!({ "path": path, "pathType": path_type.param(), "at": at, "width": width, "rotation": rotation })
    }
}

/// PDFATTACH's parameters from the Attach PDF Underlay dialog (see [`image_params`]).
fn pdf_params(path: &str, page: i32, path_type: PathType, fit: bool, at: [f64; 2], scale: f64, rotation: f64) -> Value {
    if fit {
        json!({ "path": path, "page": page, "pathType": path_type.param(), "fit": true, "rotation": rotation })
    } else {
        json!({ "path": path, "page": page, "pathType": path_type.param(), "at": at, "scale": scale, "rotation": rotation })
    }
}

/// One answer an Attach dialog gives its command's prompt for the user.
#[derive(Clone, Debug)]
enum Feed {
    /// Typed text (a path or a number), passed whole: spaces and non-ASCII names stay one answer.
    Text(String),
    Keyword(&'static str),
    Point([f64; 2]),
}

/// The command, and the answers still to give it by the prompt (message start) each answers.
type Steps = (String, Vec<(String, Feed)>);

fn steps_id() -> egui::Id {
    egui::Id::unique("attach_dialog_steps")
}

/// Start `cmd`'s prompts (the engine command itself: its typed name opens the dialog again) and
/// answer the ones the dialog already knows. "Specify on screen" ones are left to the user, and
/// the answers after them follow once the user has given theirs.
fn start_with_steps(app: &mut CadApp, ctx: &egui::Context, cmd: &str, steps: Vec<(&'static str, Feed)>) {
    if let Err(e) = app.session.start(cmd) {
        app.session.echo(e.to_string());
        return;
    }
    let steps: Steps = (cmd.to_string(), steps.into_iter().map(|(p, f)| (p.to_string(), f)).collect());
    ctx.data_mut(|d| d.insert_temp(steps_id(), steps));
    feed_pending(app, ctx);
}

/// Give the Attach dialog answers whose prompt is up now (every frame). Stops when the command
/// ends or an answer is refused.
pub fn feed_pending(app: &mut CadApp, ctx: &egui::Context) {
    loop {
        let Some((cmd, mut steps)) = ctx.data(|d| d.get_temp::<Steps>(steps_id())) else { return };
        let running = app.session.running.as_ref().is_some_and(|r| r.id == cmd);
        let message = app.session.current_prompt().map(|p| p.message.clone());
        let (Some(message), true, false) = (message, running, steps.is_empty()) else {
            ctx.data_mut(|d| d.remove::<Steps>(steps_id()));
            return;
        };
        let Some((prompt, _)) = steps.first() else { return };
        if !message.starts_with(prompt.as_str()) {
            // Waiting for the user's answer on screen.
            return;
        }
        let (_, feed) = steps.remove(0);
        ctx.data_mut(|d| d.insert_temp(steps_id(), (cmd, steps)));
        let input = match feed {
            Feed::Text(t) => draftcraft_engine::Input::Text(t),
            Feed::Keyword(k) => draftcraft_engine::Input::Keyword(k.into()),
            Feed::Point([x, y]) => draftcraft_engine::Input::Point(draftcraft_geom::Vec2::new(x, y)),
        };
        if let Err(e) = app.session.input(input) {
            app.session.echo(e.to_string());
            ctx.data_mut(|d| d.remove::<Steps>(steps_id()));
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dialogs_fit_to_the_view_unless_told_otherwise() {
        assert_eq!(
            image_params("a.png", PathType::Full, true, [5.0, 6.0], 2.0, 0.0),
            json!({ "path": "a.png", "pathType": "full", "fit": true, "rotation": 0.0 })
        );
        assert_eq!(
            image_params("a.png", PathType::Relative, false, [5.0, 6.0], 2.0, 0.0),
            json!({ "path": "a.png", "pathType": "relative", "at": [5.0, 6.0], "width": 2.0, "rotation": 0.0 })
        );
        assert_eq!(
            pdf_params("a.pdf", 2, PathType::NoPath, true, [0.0, 0.0], 25.4, 0.0),
            json!({ "path": "a.pdf", "page": 2, "pathType": "none", "fit": true, "rotation": 0.0 })
        );
    }
}
