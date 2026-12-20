use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub type Progress = dyn Fn(&str, u64, u64) + Send + Sync;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub repo: String,
    pub source: String,
    pub url: String,
    pub kind: String,
    pub categories: Vec<String>,
    pub quant: String,
    pub params_b: f64,
    pub active_b: f64,
    pub size: u64,
    pub files: Vec<Asset>,
    pub folder: String,
    pub gated: bool,
    pub mtp: bool,
    pub published: String,
    pub modified: String,
    pub file_date: String,
    pub revision: String,
    pub description: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Installed {
    pub model: Model,
    pub path: PathBuf,
    pub server_id: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Hardware {
    pub cpu: String,
    pub cores: u32,
    pub threads: u32,
    pub ram: u64,
    pub available: u64,
    pub gpu: String,
    pub vram: u64,
    pub free_disk: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Launch {
    pub root: PathBuf,
    pub engine: String,
    pub client: String,
    pub context: u32,
    pub mtp: bool,
    pub selected: Installed,
    pub installed: Vec<Installed>,
    pub hardware: Hardware,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct OptionInfo {
    pub id: String,
    pub name: String,
    pub repo: String,
    pub description: String,
    pub blocked: String,
    pub kinds: Vec<String>,
    pub installed: bool,
}
