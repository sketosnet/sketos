//! Nonessential per-account display preferences. Keep the Core settings and
//! recovery formats compatible with earlier household builds.
use crate::{
    core::{Core, sync_published, valid_id},
    files,
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{fs, io::Write};
use tempfile::NamedTempFile;

#[derive(Default, Clone, Copy, Deserialize, Serialize, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Accent {
    #[default]
    Cobalt,
    Green,
    Purple,
}
#[derive(Default, Clone, Copy, Deserialize, Serialize, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Density {
    Comfy,
    Tight,
    #[default]
    Normal,
}
#[derive(Default, Clone, Copy, Deserialize, Serialize, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
pub struct Appearance {
    pub accent: Accent,
    pub density: Density,
}

impl Core {
    pub fn appearance(&self, user: &str) -> Result<Appearance> {
        ensure!(valid_id(user) && self.active(user), "unknown account");
        let path = self.root().join(format!("appearance-{user}.json"));
        if !path.try_exists()? {
            return Ok(Appearance::default());
        }
        let value: serde_json::Value = serde_json::from_slice(&files::read(&path, 1024)?)?;
        // An older reader can still apply a known choice in the other field.
        Ok(Appearance {
            accent: serde_json::from_value(value["accent"].clone()).unwrap_or_default(),
            density: serde_json::from_value(value["density"].clone()).unwrap_or_default(),
        })
    }
    pub fn save_appearance(&mut self, user: &str, choice: Appearance) -> Result<()> {
        self.check_identity()?;
        ensure!(valid_id(user) && self.active(user), "unknown account");
        let path = self.root().join(format!("appearance-{user}.json"));
        match fs::symlink_metadata(&path) {
            Ok(meta) => ensure!(meta.is_file(), "unexpected preference file"),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => (),
            Err(err) => return Err(err.into()),
        }
        let mut staged = NamedTempFile::new_in(self.root())?;
        staged.write_all(&serde_json::to_vec(&choice)?)?;
        staged.as_file().sync_all()?;
        staged.persist(path)?;
        sync_published(self.root())
    }
}
