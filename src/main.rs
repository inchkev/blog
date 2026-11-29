use std::time::Instant;

use anyhow::Result;
use chrono::Utc;
use clap::Parser;

mod checksum;
mod config;
mod html;
mod page;
mod page_bundle;
mod shortcode;
mod state;
mod website;

use website::Website;

#[derive(Parser)]
pub struct Args {
    /// Fresh build: ignore state cache (do not read or write)
    #[arg(long)]
    fresh: bool,
}

/// File patterns that trigger a full site rebuild when any matching file changes.
pub static FULL_REBUILD_GLOBS: &[&str] = &["templates/**/*.html", "src/*.rs"];

fn main() -> Result<()> {
    let args = Args::parse();
    let start = Instant::now();

    let mut site = Website::init("", "config.toml", args)?;
    site.bake(Some(
        &Utc::now()
            .with_timezone(&chrono_tz::America::New_York)
            .to_rfc2822(),
    ))?;

    println!("Done in {:.2?}", start.elapsed());

    Ok(())
}

// todos:
// - sitemap.xml
// - datetime parsing and filters
