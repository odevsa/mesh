use serde::{Deserialize, Serialize};
use directories::ProjectDirs;
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ModelPosition {
    #[default]
    #[serde(alias = "above_grid", alias = "Above")]
    Above,
    #[serde(alias = "center_grid", alias = "Center")]
    Center,
    #[serde(alias = "below_grid", alias = "Below")]
    Below,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum MaterialMode {
    #[default]
    Material,
    Solid,
    Wireframe,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Projection {
    #[default]
    Perspective,
    Orthographic,
}

use crate::i18n::Language;

use glam::Vec3;

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Config {
    pub background: [u8; 3],
    pub object_color: [u8; 3],
    pub light_color: [u8; 3],
    pub shadow_color: [u8; 3],
    pub object_scale: f32,
    pub camera_eye: [f64; 3],
    pub smooth_orbit: bool,
    pub scroll_speed: f32,
    pub invert_scroll: bool,
    pub scroll_min: f32,
    pub scroll_max: f32,
    pub show_grid: bool,
    pub grid_size: f32,
    pub grid_divisions: u32,
    pub grid_color: [u8; 3],
    pub show_axes: [bool; 3],
    pub show_axis_direction: bool,
    pub model_position: ModelPosition,
    pub show_dummy_box: bool,
    pub show_dimensions: bool,
    pub material_mode: MaterialMode,
    #[serde(default)]
    pub projection: Projection,
    pub language: Language,
    #[serde(default)]
    pub file_assoc_prompted: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            background: [0x22, 0x22, 0x22],
            object_color: [0xCC, 0xCC, 0xCC],
            light_color: [0xCC, 0xCC, 0xCC],
            shadow_color: [0x00, 0x00, 0x00],
            object_scale: 1.0,
            camera_eye: [-1.0, -1.0, 0.8165], // Z: 1.4142(3 STEPS), 0.8165(2 STEPS)
            smooth_orbit: true,
            scroll_speed: 0.05,
            invert_scroll: false,
            scroll_min: 0.5,
            scroll_max: 5.0,
            show_grid: true,
            grid_size: 1.0,
            grid_divisions: 10,
            grid_color: [0x33, 0x33, 0x33],
            show_axes: [true, true, false],
            show_axis_direction: true,
            model_position: ModelPosition::Above,
            show_dummy_box: false,
            show_dimensions: true,
            material_mode: MaterialMode::Material,
            projection: Projection::Perspective,
            language: Language::Auto,
            file_assoc_prompted: false,
        }
    }
}

impl Config {
    pub fn camera_eye_vec(&self) -> Vec3 {
        Vec3::new(
            self.camera_eye[0] as f32,
            self.camera_eye[1] as f32,
            self.camera_eye[2] as f32,
        )
    }

    pub fn path() -> Option<PathBuf> {
        if let Some(proj) = ProjectDirs::from("com", "mesh", "mesh") {
            let cfg_dir = proj.config_dir();
            Some(cfg_dir.join("config.json"))
        } else {
            None
        }
    }

    pub fn load_or_create() -> Result<Config, String> {
        let p = Self::path().ok_or_else(|| "couldn't determine config path".to_string())?;
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("create dir: {}", e))?;
        }
        if p.exists() {
            let s = std::fs::read_to_string(&p).map_err(|e| format!("read cfg: {}", e))?;
            let default = serde_json::to_value(Config::default()).map_err(|e| format!("serialize default: {}", e))?;
            let mut loaded: serde_json::Value = serde_json::from_str(&s).map_err(|e| format!("parse cfg: {}", e))?;
            fn merge(a: &serde_json::Value, b: &mut serde_json::Value) {
                match (a, b) {
                    (serde_json::Value::Object(ma), serde_json::Value::Object(mb)) => {
                        for (k, v) in ma {
                            if !mb.contains_key(k) {
                                mb.insert(k.clone(), v.clone());
                            } else {
                                merge(v, mb.get_mut(k).unwrap());
                            }
                        }
                    }
                    _ => {}
                }
            }
            merge(&default, &mut loaded);
            let s2 = serde_json::to_string_pretty(&loaded).map_err(|e| format!("serialize cfg: {}", e))?;
            std::fs::write(&p, s2).map_err(|e| format!("write cfg: {}", e))?;
            let c: Config = serde_json::from_value(loaded).map_err(|e| format!("final parse cfg: {}", e))?;
            Ok(c)
        } else {
            let c = Config::default();
            let s = serde_json::to_string_pretty(&c).map_err(|e| format!("serialize cfg: {}", e))?;
            std::fs::write(&p, s).map_err(|e| format!("write cfg: {}", e))?;
            Ok(c)
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let p = Self::path().ok_or_else(|| "couldn't determine config path".to_string())?;
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("create dir: {}", e))?;
        }
        let s = serde_json::to_string_pretty(self).map_err(|e| format!("serialize cfg: {}", e))?;
        std::fs::write(&p, s).map_err(|e| format!("write cfg: {}", e))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_camera_eye_clean_serialization() {
        let cfg = Config::default();
        let json = serde_json::to_string(&cfg).unwrap();
        assert!(json.contains("0.8165"));
        assert!(!json.contains("0.81599998"));
    }

    #[test]
    fn test_config_camera_eye_vec() {
        let cfg = Config::default();
        let vec = cfg.camera_eye_vec();
        assert!((vec.x - (-1.0)).abs() < 1e-5);
        assert!((vec.y - (-1.0)).abs() < 1e-5);
        assert!((vec.z - 0.8165).abs() < 1e-4);
    }

    #[test]
    fn test_config_from_older_version_was_not_prompted() {
        let mut json = serde_json::to_value(Config::default()).unwrap();
        json.as_object_mut().unwrap().remove("file_assoc_prompted");
        let cfg: Config = serde_json::from_value(json).unwrap();
        assert!(!cfg.file_assoc_prompted);
    }
}