use std::fs;
use std::path::Path;

use anyhow::Result;
use chrono_tz::Tz;
use serde::Deserialize;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
#[allow(clippy::struct_excessive_bools)]
pub struct Config {
    pub time_zone: Tz,
    pub minify_css: bool,
    pub include_drafts: bool,
    pub pretty_print_state_cache: bool,
    pub generate_sitemap: bool,
    pub generate_atom_feed: bool,
}

impl Config {
    pub fn from_file<P: AsRef<Path>>(path: P) -> Result<Self> {
        let contents = fs::read_to_string(path)?;
        let config: Config = toml::from_str(&contents)?;
        Ok(config)
    }
}
