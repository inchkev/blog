use std::fs;
use std::path::Path;

use anyhow::{anyhow, Result};
use chrono_tz::Tz;
use serde::Deserialize;
use url::Url;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(clippy::struct_excessive_bools)]
pub struct Config {
    pub base_url: String,
    pub title: String,
    #[serde(skip)]
    pub domain: String,
    #[serde(default)]
    pub time_zone: Tz,
    #[serde(default)]
    pub minify_css: bool,
    #[serde(default)]
    pub include_drafts: bool,
    #[serde(default)]
    pub pretty_print_state_cache: bool,
    #[serde(default)]
    pub generate_sitemap: bool,
    #[serde(default)]
    pub generate_atom_feed: bool,
}

impl Config {
    pub fn from_file<P: AsRef<Path>>(path: P) -> Result<Self> {
        let contents = fs::read_to_string(path)?;
        let mut config: Config = toml::from_str(&contents)?;
        config.base_url = config.base_url.trim_end_matches('/').to_owned();
        config.domain = Url::parse(&config.base_url)
            .map_err(|e| anyhow!("config: base_url \"{}\" is invalid: {e}", config.base_url))?
            .domain()
            .ok_or_else(|| anyhow!("config: base_url \"{}\" has no domain", config.base_url))?
            .to_owned();
        Ok(config)
    }
}
