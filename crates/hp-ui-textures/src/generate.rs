use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};

use egui::{Rect, RichText, pos2, vec2};
use hp_app::i18n::TrTable;
use hp_app::settings::{ImageService, Settings};
use hp_app::{AppState, Severity, t, tf, theme};
use image::RgbaImage;

use crate::util::PendingPick;

mod service;

const PREVIEW: f32 = 320.0;
const SIZES: [u32; 3] = [512, 1024, 2048];

type Outcome = Result<RgbaImage, String>;

struct Running {
    rx: Receiver<Outcome>,
    stop: Arc<AtomicBool>,
    name: String,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

struct Picture {
    pixels: RgbaImage,
    texture: egui::TextureHandle,
    name: String,
    tileable: bool,
}

#[derive(Default)]
pub struct GenerateDialog {
    prompt: String,
    key: Option<String>,
    running: Option<Running>,
    picture: Option<Picture>,
    error: Option<String>,
    pick_workflow: Option<PendingPick<PathBuf>>,
    escape: crate::util::DialogEscape,
}

/// The key lives in its own file that only the user can read, together with the address it belongs to: with another
/// address it is not used, so changing the address can not send the key somewhere else.
fn key_file() -> PathBuf {
    Settings::config_dir().join("image-service.key")
}

fn load_key(file: &Path, url: &str) -> String {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    text.split_once('\n').filter(|(of, _)| *of == url.trim()).map(|(_, key)| key.trim().to_owned()).unwrap_or_default()
}

fn store_key(file: &Path, url: &str, key: &str) -> std::io::Result<()> {
    use std::io::Write as _;
    if key.is_empty() {
        return match std::fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(file)?.write_all(format!("{}\n{key}\n", url.trim()).as_bytes())
}

fn file_name(prompt: &str, seed: u32) -> String {
    let words: Vec<String> = prompt
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(4)
        .map(str::to_ascii_lowercase)
        .collect();
    let name = if words.is_empty() { "texture".to_owned() } else { words.join("_") };
    format!("{}_{:04x}", name.chars().take(40).collect::<String>(), seed & 0xffff)
}

fn new_seed() -> u32 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    now.subsec_nanos() ^ now.as_secs() as u32
}

impl GenerateDialog {
    fn start(&mut self, ctx: &egui::Context, state: &AppState) {
        let s = &state.settings.generate;
        self.error = None;
        let workflow = match (&s.workflow_file, s.service) {
            (Some(file), ImageService::ComfyUi) => match std::fs::read_to_string(file) {
                Ok(text) => Some(text),
                Err(e) => {
                    self.error = Some(format!("{}: {e}", file.display()));
                    return;
                }
            },
            _ => None,
        };
        let seed = new_seed();
        let job = service::Job {
            service: s.service,
            url: s.url.clone(),
            key: self.key.clone().unwrap_or_default(),
            model: s.model.clone(),
            workflow,
            prompt: self.prompt.trim().to_owned(),
            size: s.size,
            seed,
            tileable: s.tileable,
        };
        let name = file_name(&job.prompt, seed);
        let (tx, rx) = std::sync::mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (ctx, stopped) = (ctx.clone(), stop.clone());
        let spawned = std::thread::Builder::new().name("hp-generate".to_owned()).spawn(move || {
            let _ = tx.send(service::run(&job, &stopped));
            ctx.request_repaint();
        });
        match spawned {
            Ok(_) => self.running = Some(Running { rx, stop, name }),
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    fn poll(&mut self, ctx: &egui::Context, tileable: bool) {
        let Some(running) = &self.running else { return };
        let outcome = match running.rx.try_recv() {
            Ok(outcome) => outcome,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(t!("tex.generate.broke").to_owned()),
        };
        let name = running.name.clone();
        self.running = None;
        match outcome {
            Ok(pixels) => {
                let size = [pixels.width() as usize, pixels.height() as usize];
                let shown = egui::ColorImage::from_rgba_unmultiplied(size, pixels.as_raw());
                let options =
                    egui::TextureOptions { wrap_mode: egui::TextureWrapMode::Repeat, ..egui::TextureOptions::LINEAR };
                let texture = ctx.load_texture("hp_generated", shown, options);
                self.picture = Some(Picture { pixels, texture, name, tileable });
            }
            Err(e) => self.error = Some(e),
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, state: &mut AppState) {
        self.poll(ctx, state.settings.generate.tileable);
        if let Some(p) = &self.pick_workflow
            && let Some(picked) = p.poll()
        {
            self.pick_workflow = None;
            if picked.is_some() {
                state.settings.generate.workflow_file = picked;
                state.settings_dirty = true;
            }
        }
        if !state.ui.show_generate_texture {
            return;
        }
        let mut open = true;
        self.escape.begin(ctx);
        let response = hp_app::chrome::Window::new(t!("tex.generate.title"))
            .id(egui::Id::unique("hp_textures_generate"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            // Beside the texture panel, not over it.
            .default_pos(ctx.content_rect().right_top() + vec2(-PREVIEW - 380.0, 110.0))
            .default_width(PREVIEW + 20.0)
            .show(ctx, |ui| {
                ui.set_width(PREVIEW);
                self.ui(ui, state);
            });
        let escape = self.escape.update(ctx, response.as_ref().map(|r| &r.response));
        if !open || escape {
            state.ui.show_generate_texture = false;
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, state: &mut AppState) {
        ui.add(
            egui::TextEdit::multiline(&mut self.prompt)
                .id(egui::Id::unique("hp_generate_prompt"))
                .hint_text(t!("tex.generate.prompt_hint"))
                .desired_rows(3)
                .desired_width(f32::INFINITY),
        );
        ui.horizontal(|ui| {
            let s = &mut state.settings.generate;
            egui::ComboBox::from_id_salt("hp_generate_size").selected_text(format!("{0} × {0}", s.size)).show_ui(
                ui,
                |ui| {
                    for size in SIZES {
                        let r = ui.selectable_value(&mut s.size, size, format!("{size} × {size}"));
                        state.settings_dirty |= r.changed();
                    }
                },
            );
            let r = ui.checkbox(&mut s.tileable, t!("tex.generate.tileable"));
            state.settings_dirty |= r.on_hover_text(t!("tex.generate.tileable_tip")).changed();
        });
        self.service_ui(ui, state);
        ui.add_space(2.0);
        if self.running.is_some() {
            ui.horizontal(|ui| {
                hp_app::widgets::spinner(ui);
                ui.label(t!("tex.generate.working"));
                if ui.button(t!("tex.generate.stop")).clicked() {
                    self.running = None;
                }
            });
        } else {
            let ready = !self.prompt.trim().is_empty();
            let size = vec2(ui.available_width(), 28.0);
            let go = ui
                .add_enabled_ui(ready, |ui| hp_app::widgets::accent_button_sized(ui, t!("tex.generate.go"), size))
                .inner;
            if go.clicked() {
                self.start(ui.ctx(), state);
            }
        }
        if let Some(e) = &self.error {
            ui.add(egui::Label::new(RichText::new(tf!("tex.generate.failed", e)).color(theme::error())).wrap());
        }
        self.picture_ui(ui, state);
    }

    fn picture_ui(&mut self, ui: &mut egui::Ui, state: &mut AppState) {
        let Some(p) = &self.picture else { return };
        // A tileable picture is shown 2 × 2, so a seam would be seen.
        let times = if p.tileable { 2.0 } else { 1.0 };
        let (w, h) = (p.pixels.width() as f32, p.pixels.height() as f32);
        let size = vec2(w, h) * (PREVIEW / w.max(h).max(1.0));
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(times, times));
        ui.add(egui::Image::new((p.texture.id(), size)).uv(uv)).on_hover_text(format!("{w} × {h}"));
        if ui.button(t!("tex.generate.use")).on_hover_text(t!("tex.generate.use_tip")).clicked() {
            let dir = dirs_generated();
            let file = dir.join(format!("{}.png", p.name));
            let saved = std::fs::create_dir_all(&dir)
                .map_err(|e| e.to_string())
                .and_then(|()| p.pixels.save(&file).map_err(|e| e.to_string()));
            match saved {
                Ok(()) => {
                    crate::shared::post_import(ui.ctx(), vec![file]);
                    state.ui.show_generate_texture = false;
                }
                Err(e) => state.notify(Severity::Error, tf!("tex.generate.not_saved", file.display(), e)),
            }
        }
    }

    fn service_ui(&mut self, ui: &mut egui::Ui, state: &mut AppState) {
        let before = state.settings.generate.clone();
        let s = &mut state.settings.generate;
        let key = self.key.get_or_insert_with(|| load_key(&key_file(), &s.url));
        let mut key_changed = false;
        let name = |service| match service {
            ImageService::ComfyUi => "ComfyUI",
            ImageService::OpenAi => t!("tex.generate.open_ai"),
        };
        egui::CollapsingHeader::new(tf!("tex.generate.service", name(s.service)))
            .id_salt("hp_generate_service")
            .default_open(s.model.is_empty() && s.workflow_file.is_none())
            .show(ui, |ui| {
                egui::Grid::new("hp_generate_grid").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                    let width = 200.0;
                    ui.label(t!("tex.generate.kind"));
                    egui::ComboBox::from_id_salt("hp_generate_kind")
                        .selected_text(name(s.service))
                        .width(width)
                        .show_ui(ui, |ui| {
                            for service in [ImageService::ComfyUi, ImageService::OpenAi] {
                                if ui.selectable_value(&mut s.service, service, name(service)).changed() {
                                    service.default_url().clone_into(&mut s.url);
                                    s.model.clear();
                                }
                            }
                        });
                    ui.end_row();
                    ui.label(t!("tex.generate.url"));
                    ui.add(egui::TextEdit::singleline(&mut s.url).desired_width(width))
                        .on_hover_text(t!("tex.generate.url_tip"));
                    ui.end_row();
                    ui.label(t!("tex.generate.key"));
                    let r = ui.add(egui::TextEdit::singleline(key).password(true).desired_width(width));
                    key_changed = r.on_hover_text(t!("tex.generate.key_tip")).changed();
                    ui.end_row();
                    ui.label(t!("tex.generate.model"));
                    ui.add(egui::TextEdit::singleline(&mut s.model).desired_width(width)).on_hover_text(
                        match s.service {
                            ImageService::ComfyUi => t!("tex.generate.model_comfy_tip"),
                            ImageService::OpenAi => t!("tex.generate.model_tip"),
                        },
                    );
                    ui.end_row();
                    if s.service == ImageService::ComfyUi {
                        ui.label(t!("tex.generate.workflow"));
                        ui.horizontal(|ui| {
                            let shown = s.workflow_file.as_ref().and_then(|f| f.file_name());
                            let text =
                                shown.map_or_else(|| t!("tex.generate.workflow_own").into(), |n| n.to_string_lossy());
                            let pick = ui.add_enabled(self.pick_workflow.is_none(), egui::Button::new(text).truncate());
                            if pick.on_hover_text(t!("tex.generate.workflow_tip")).clicked() {
                                self.pick_workflow = Some(PendingPick::spawn(ui.ctx(), || {
                                    rfd::FileDialog::new().add_filter("ComfyUI (API)", &["json"]).pick_file()
                                }));
                            }
                            if s.workflow_file.is_some() && ui.button(t!("common.clear")).clicked() {
                                s.workflow_file = None;
                            }
                        });
                        ui.end_row();
                    }
                });
            });
        if s.url != before.url {
            *key = load_key(&key_file(), &s.url);
        } else if key_changed && let Err(e) = store_key(&key_file(), &s.url, key) {
            self.error = Some(e.to_string());
        }
        state.settings_dirty |= *s != before;
    }
}

fn dirs_generated() -> PathBuf {
    Settings::autosave_dir().with_file_name("generated")
}

pub(crate) const TR: TrTable = &[
    ("tex.generate.title", "Generate a texture", "Générer une texture"),
    ("tex.generate.open", "Generate a texture with AI", "Générer une texture avec l'IA"),
    ("tex.generate.prompt_hint", "Old red brick wall, mossy, chipped", "Vieux mur de briques rouges, mousse, ébréché"),
    ("tex.generate.tileable", "Seamless", "Sans raccord"),
    (
        "tex.generate.tileable_tip",
        "Asks for a texture that repeats and blends the borders. The preview shows it 2 by 2.",
        "Demande une texture qui se répète et fond les bords. L'aperçu la montre en 2 par 2.",
    ),
    ("tex.generate.go", "Generate", "Générer"),
    ("tex.generate.stop", "Stop", "Arrêter"),
    ("tex.generate.working", "Generating...", "Génération..."),
    ("tex.generate.broke", "the generation stopped", "la génération s'est arrêtée"),
    ("tex.generate.failed", "Not generated: {0}", "Échec : {0}"),
    ("tex.generate.use", "Use as texture...", "Utiliser comme texture..."),
    (
        "tex.generate.use_tip",
        "Saves the picture and opens the texture import",
        "Enregistre l'image et ouvre l'import de textures",
    ),
    ("tex.generate.not_saved", "Cannot save {0}: {1}", "Impossible d'enregistrer {0} : {1}"),
    ("tex.generate.service", "Service: {0}", "Service : {0}"),
    ("tex.generate.open_ai", "OpenAI or compatible", "OpenAI ou compatible"),
    ("tex.generate.kind", "Kind", "Type"),
    ("tex.generate.url", "Address", "Adresse"),
    (
        "tex.generate.url_tip",
        "Your own ComfyUI, a program with the OpenAI API (stable-diffusion.cpp, LocalAI...) or an online service",
        "Votre ComfyUI, un programme avec l'API OpenAI (stable-diffusion.cpp, LocalAI...) ou un service en ligne",
    ),
    ("tex.generate.key", "Key", "Clé"),
    (
        "tex.generate.key_tip",
        "Only online services need one. It is kept in a file of its own, not in the settings, and is only sent to this address. Online services may charge for each picture.",
        "Seuls les services en ligne en demandent une. Elle est gardée dans son propre fichier, hors des réglages, et n'est envoyée qu'à cette adresse. Les services en ligne peuvent facturer chaque image.",
    ),
    ("tex.generate.model", "Model", "Modèle"),
    (
        "tex.generate.model_tip",
        "The model name as the service writes it; empty: its default",
        "Le nom du modèle tel que le service l'écrit ; vide : celui par défaut",
    ),
    (
        "tex.generate.model_comfy_tip",
        "A checkpoint file of ComfyUI, for example sd_xl_base_1.0.safetensors. Not used with a workflow file.",
        "Un fichier checkpoint de ComfyUI, par exemple sd_xl_base_1.0.safetensors. Inutile avec un fichier workflow.",
    ),
    ("tex.generate.workflow", "Workflow", "Workflow"),
    ("tex.generate.workflow_own", "Built in", "Intégré"),
    (
        "tex.generate.workflow_tip",
        "A workflow saved in ComfyUI with Export (API), with %prompt% in its text field. For models the built in one can not run, like Flux.",
        "Un workflow enregistré dans ComfyUI avec Export (API), avec %prompt% dans son champ de texte. Pour les modèles que l'intégré ne gère pas, comme Flux.",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn the_key_stays_with_its_address() {
        let dir = std::env::temp_dir().join(format!("hp_generate_key_{}", std::process::id()));
        let file = dir.join("k");
        store_key(&file, "https://a.example/v1", "abc").unwrap();
        assert_eq!(load_key(&file, "https://a.example/v1"), "abc");
        assert_eq!(load_key(&file, "https://b.example/v1"), "");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        }
        store_key(&file, "https://a.example/v1", "").unwrap();
        assert!(!file.exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn file_names_are_plain() {
        assert_eq!(file_name("Old, RED brick/../wall of doom", 0xabcd), "old_red_brick_wall_abcd");
        assert_eq!(file_name("цегла", 1), "texture_0001");
    }

    #[test]
    fn the_window_draws_and_reports_a_dead_service() {
        crate::register_translations();
        let mut state = hp_app::testing::test_state();
        state.ui.show_generate_texture = true;
        state.settings.generate.url = "http://127.0.0.1:9".to_owned();
        state.settings.generate.model = "m".to_owned();
        let mut d = GenerateDialog { prompt: "brick".to_owned(), key: Some(String::new()), ..Default::default() };
        let ctx = egui::Context::default();
        d.start(&ctx, &state);
        for _ in 0..200 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| d.show(ui.ctx(), &mut state));
            out.textures_delta.clear();
            if d.running.is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(d.running.is_none() && d.picture.is_none());
        assert!(d.error.is_some());
    }
}
