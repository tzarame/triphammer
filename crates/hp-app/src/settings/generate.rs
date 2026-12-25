use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImageService {
    #[default]
    ComfyUi,
    OpenAi,
}

impl ImageService {
    pub fn default_url(self) -> &'static str {
        match self {
            ImageService::ComfyUi => "http://127.0.0.1:8188",
            ImageService::OpenAi => "https://api.openai.com/v1",
        }
    }
}

/// The key is not here: people share their settings file. See `hp_ui_textures::generate`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GenerateSettings {
    pub service: ImageService,
    pub url: String,
    pub model: String,
    pub workflow_file: Option<PathBuf>,
    pub size: u32,
    pub tileable: bool,
}

impl Default for GenerateSettings {
    fn default() -> Self {
        Self {
            service: ImageService::default(),
            url: ImageService::default().default_url().to_owned(),
            model: String::new(),
            workflow_file: None,
            size: 1024,
            tileable: true,
        }
    }
}
