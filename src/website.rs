use std::cell::OnceCell;
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::{fs, io};

use anyhow::{anyhow, Context as _, Result};
use chrono_tz::Tz;
use glob::glob;
use gray_matter::ParsedEntity;
use kuchikiki::traits::TendrilSink;
use lightningcss::stylesheet::{MinifyOptions, ParserOptions, PrinterOptions, StyleSheet};
use markdown::{CompileOptions, ParseOptions};
use rayon::prelude::*;
use regex::Regex;
use tera::{Context, Tera};

use crate::checksum::Checksum;
use crate::config::Config;
use crate::page::{Page, PageFrontMatter};
use crate::page_bundle::PageBundle;
use crate::shortcode::ShortcodeManager;
use crate::state::StateManager;
use crate::{html, Args, FULL_REBUILD_GLOBS};

// Default directory/file names
const CONTENT_DIR: &str = "content";
const TEMPLATE_DIR: &str = "templates";
const STATIC_DIR: &str = "static";
const OUTPUT_DIR: &str = "website";
const THEME_DIR: &str = "themes";
const STATE_CACHE_FILE: &str = "state-cache.json";

static BODY_START_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<body[^>]*>\s*").unwrap());
static BODY_END_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*</body>").unwrap());

fn yaml_matter() -> &'static gray_matter::Matter<gray_matter::engine::YAML> {
    use gray_matter::engine::YAML;
    use gray_matter::Matter;
    static MATTER: LazyLock<Matter<YAML>> = LazyLock::new(Matter::<YAML>::new);
    &MATTER
}

fn create_tera<P: AsRef<Path>>(template_path: P, config: &Config) -> Tera {
    let mut tera = Tera::new();
    // Expose site config globals
    tera.global_context().insert(
        "site",
        &serde_json::json!({
            "base_url": config.base_url,
            "domain": config.domain,
            "title": config.title,
            "time_zone": config.time_zone.name(),
        }),
    );
    // Register filters before loading templates
    tera.register_filter("date", tera_contrib::dates::date);
    tera.register_filter("urlencode", tera_contrib::urlencode::urlencode);
    tera.load_from_glob(&template_path.as_ref().join("*.html").to_string_lossy())
        .unwrap_or_else(|e| panic!("{e}"));
    // Load templates
    tera.add_template_file(
        template_path.as_ref().join("robots.txt"),
        Some("robots.txt"),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    // Load conditional templates
    if config.generate_sitemap {
        tera.add_template_file(
            template_path.as_ref().join("sitemap.xml"),
            Some("sitemap.xml"),
        )
        .unwrap_or_else(|e| panic!("{e}"));
    }
    if config.generate_atom_feed {
        tera.add_template_file(template_path.as_ref().join("atom.xml"), Some("atom.xml"))
            .unwrap_or_else(|e| panic!("{e}"));
    }
    tera
}

fn markdown_options() -> markdown::Options {
    markdown::Options {
        parse: ParseOptions::gfm(),
        compile: CompileOptions {
            allow_dangerous_html: true,
            allow_dangerous_protocol: true,
            gfm_footnote_label: Some("References".into()),
            gfm_footnote_back_label: Some("Jump up".into()),
            ..CompileOptions::default()
        },
    }
}

fn ts<P: AsRef<Path>>(theme_path: P) -> syntect::highlighting::ThemeSet {
    syntect::highlighting::ThemeSet::load_from_folder(theme_path).unwrap_or_else(|e| panic!("{e}"))
}

#[allow(dead_code)]
fn load_syntax_theme<P: AsRef<Path>>(theme: &str, theme_path: P, output_path: P) -> Result<()> {
    let theme_set = ts(theme_path);
    let theme = &theme_set.themes[theme];
    let css = syntect::html::css_for_theme_with_class_style(theme, html::SYNTECT_CLASSSTYLE)?;

    let css_path = output_path.as_ref().join("syntax.css");
    fs::write(css_path, css)?;

    Ok(())
}

fn write_minified_css(src: &Path, dest: &Path) -> Result<()> {
    let contents = fs::read_to_string(src)?;
    let mut stylesheet = StyleSheet::parse(
        &contents,
        ParserOptions {
            filename: src.display().to_string(),
            ..ParserOptions::default()
        },
    )
    .map_err(|e| anyhow!("{e}"))?;
    stylesheet.minify(MinifyOptions::default())?;
    let code = stylesheet
        .to_css(PrinterOptions {
            minify: true,
            ..PrinterOptions::default()
        })?
        .code;
    fs::write(dest, code)?;
    Ok(())
}

fn markdown_to_body_html(markdown: &str, options: &markdown::Options) -> (String, bool) {
    let html = markdown::to_html_with_options(markdown, options).unwrap();
    let html_document = kuchikiki::parse_html().one(html);

    let has_code_blocks = html::has_code_blocks(&html_document);
    if has_code_blocks {
        html::syntax_highlight_code_blocks(&html_document);
    }
    html::add_id_to_headings(&html_document);

    // Get just what's inside the <body> tag
    let body_content = html::get_body_children_of_document(&html_document)
        .map(|nr| nr.to_string())
        .collect();
    (body_content, has_code_blocks)
}

/// - copy referenced images to output directory
/// - add dimensions to images
/// - wraps images with figure tags
/// - updates references section
///
/// Returns (processed html, copied images).
fn postprocess_html<P: AsRef<Path>, Q: AsRef<Path>, R: AsRef<Path>>(
    html: String,
    page_dir: P,
    content_dir: Q,
    static_dir: R,
) -> Result<(String, Vec<OsString>)> {
    // Find body content boundaries to avoid parsing the full document
    // Exclude leading/trailing whitespace from parsing since kuchikiki/html5ever
    // drops them
    let Some(start_match) = BODY_START_RE.find(&html) else {
        return Ok((html, vec![]));
    };
    let Some(end_match) = BODY_END_RE.find(&html[start_match.end()..]) else {
        return Ok((html, vec![]));
    };
    let start = start_match.end();
    let end = start + end_match.start();

    // Parse the body
    let body_content = kuchikiki::parse_html().one(&html[start..end]);
    html::add_dimensions_to_images(&body_content, &content_dir, static_dir);
    // TODO: this should really be done around markdown parsing time instead
    html::wrap_images_with_figure_tags(&body_content);
    let copied_images =
        html::copy_relative_path_images_and_update_image_src(&body_content, content_dir, page_dir)?;
    html::update_references_section(&body_content);

    // Re-serialize the body
    let new_body: String = html::get_body_children_of_document(&body_content)
        .map(|nr| nr.to_string())
        .collect();

    // Re-join
    let rejoined_html = format!("{}{}{}", &html[..start], new_body, &html[end..]);
    Ok((rejoined_html, copied_images))
}

struct PageJob {
    path: PathBuf,
    page: Page,
    content: String,
}

pub struct Website {
    #[allow(dead_code)]
    base_path: PathBuf,
    content_path: PathBuf,
    template_path: PathBuf,
    static_path: PathBuf,
    output_path: PathBuf,
    #[allow(dead_code)]
    theme_path: PathBuf,
    state_manager: Option<StateManager>,
    shortcode_manager: OnceCell<ShortcodeManager>,
    tera: OnceCell<Tera>,
    config: Config,
    #[allow(dead_code)]
    args: Args,
}

impl Website {
    pub fn init<P: AsRef<Path>, Q: AsRef<Path>>(
        path: P,
        config_path: Q,
        args: Args,
    ) -> Result<Self> {
        let base_path = path.as_ref().to_path_buf();
        let state_path = base_path.join(STATE_CACHE_FILE);
        let content_path = base_path.join(CONTENT_DIR);
        let template_path = base_path.join(TEMPLATE_DIR);
        let static_path = base_path.join(STATIC_DIR);
        let output_path = base_path.join(OUTPUT_DIR);
        let theme_path = base_path.join(THEME_DIR);

        let config = Config::from_file(config_path)?;
        let state_manager = if args.fresh {
            println!("Ignoring state cache...");
            None
        } else {
            Some(StateManager::from_file(&state_path)?)
        };

        Ok(Self {
            base_path,
            content_path,
            template_path,
            static_path,
            output_path,
            theme_path,
            state_manager,
            shortcode_manager: OnceCell::new(),
            tera: OnceCell::new(),
            config,
            args,
        })
    }

    pub fn time_zone(&self) -> Tz {
        self.config.time_zone
    }

    fn tera(&self) -> &Tera {
        self.tera
            .get_or_init(|| create_tera(&self.template_path, &self.config))
    }

    fn shortcode_manager(&self) -> &ShortcodeManager {
        self.shortcode_manager
            .get_or_init(|| ShortcodeManager::new(&self.template_path))
    }

    #[allow(clippy::too_many_lines)]
    pub fn bake(&mut self, build_time: Option<&str>) -> Result<()> {
        // Ensure output directory exists
        let output_existed = self.output_path.exists();
        fs::create_dir_all(&self.output_path)?;
        if !output_existed {
            if let Some(sm) = &mut self.state_manager {
                println!("Output directory missing, full rebuild required...");
                sm.reset();
            }
        }

        // Check if any files that can trigger a full rebuild have changed
        let full_rebuild_paths: Vec<PathBuf> = FULL_REBUILD_GLOBS
            .iter()
            .flat_map(|pattern| {
                glob(pattern)
                    .into_iter()
                    .flatten()
                    .filter_map(|p| p.ok().filter(|p| p.is_file()))
            })
            .collect();
        let should_full_rebuild = match &mut self.state_manager {
            Some(sm) => sm.fast_set_next_bulk_and_check_if_changed(full_rebuild_paths),
            None => true,
        };
        if should_full_rebuild {
            println!("Full rebuild required...");
        }

        let mut page_bundle = PageBundle::default();

        // Build articles in three phases.

        // Phase 1 (sequential):
        // - read file
        // - parse front matter
        // - decide whether or not it needs to be rebuilt

        let mut page_jobs = Vec::new();
        let mut seen_page_slugs = HashMap::new();

        for path in glob(self.content_path.join("*.md").to_string_lossy().as_ref())?
            .filter_map(std::result::Result::ok)
        {
            let file_contents = match fs::read_to_string(&path) {
                Ok(contents) => contents,
                Err(e) => {
                    eprintln!("cannot read {}:\n{e}", path.to_string_lossy());
                    continue;
                }
            };
            let parsed_file: ParsedEntity = match yaml_matter().parse(&file_contents) {
                Ok(pf) => pf,
                Err(e) => {
                    eprintln!("cannot parse {}:\n{e}", path.to_string_lossy());
                    continue;
                }
            };
            let Some(front_matter_data) = parsed_file.data else {
                eprintln!("cannot find front matter in {}", path.to_string_lossy());
                continue;
            };

            let page_front_matter =
                match serde_path_to_error::deserialize::<_, PageFrontMatter>(&front_matter_data) {
                    Ok(fm) => fm,
                    Err(e) => {
                        eprintln!(
                            "cannot parse front matter in {}:\n{e}",
                            path.to_string_lossy()
                        );
                        continue;
                    }
                };
            if page_front_matter.draft() && !self.config.include_drafts {
                // println!("skipped (draft)");
                continue;
            }

            let page = match Page::try_from_front_matter(page_front_matter, &path) {
                Ok(page) => page,
                Err(e) => {
                    eprintln!("cannot create page from {}:\n{e}", path.to_string_lossy());
                    continue;
                }
            };
            let page_slug = page.slug();
            match seen_page_slugs.entry(caseless::default_case_fold_str(page_slug)) {
                Entry::Occupied(other) => {
                    eprintln!(
                        "cannot build {}:\nslug \"{page_slug}\" conflicts with slug \"{}\" of another page",
                        path.display(),
                        other.get(),
                    );
                    continue;
                }
                Entry::Vacant(entry) => {
                    entry.insert(page_slug.to_string());
                }
            }

            let file_checksum = Checksum::from_data(&file_contents);
            let should_rebuild = if let Some(sm) = &mut self.state_manager {
                sm.set_checksum(page_slug.to_string(), file_checksum);
                sm.should_rebuild(page_slug)
            } else {
                true
            };
            // Skip if page does not need to be rebuilt
            if !should_rebuild {
                page_bundle.add_page(page);
                // println!("skipped (no changes)");
                continue;
            }
            page_jobs.push(PageJob {
                path,
                page,
                content: parsed_file.content,
            });
        }

        // Delete stale page directories
        // Run before Phase 2: if a slug changes only in case, the old and new
        // slugs could be the same directory on a case-insensitive file system.
        if let Some(sm) = &self.state_manager {
            for slug in &sm.get_slugs_to_delete() {
                let delete_path = self.output_path.join(slug);
                if let Err(e) = fs::remove_dir_all(&delete_path) {
                    eprintln!("cannot delete dir {}/:\n{e}", delete_path.to_string_lossy());
                    continue;
                }
                println!("DELETE {}/", delete_path.to_string_lossy());
            }
        }

        // Phase 2 (parallel):
        // - build pages that need to be rebuilt
        // - write page dir (index.html, copied images)
        // - delete stale files in page dir
        // - collect logs and results

        let tera = self.tera();
        let shortcode_manager = self.shortcode_manager();

        let page_build_results: Vec<(Page, Vec<String>)> = page_jobs
            .into_par_iter()
            .map(|page_job| -> Result<(Page, Vec<String>)> {
                let PageJob {
                    path,
                    mut page,
                    content: markdown,
                } = page_job;
                let result_inner = (|| -> Result<Vec<String>> {
                    let mut logs: Vec<String> = vec![];

                    // Create new page directory, or collect existing files for cleanup later
                    let page_dir = self.output_path.join(page.slug());
                    let existing_files: HashSet<OsString> = match fs::read_dir(&page_dir) {
                        Ok(entries) => entries
                            .filter_map(std::result::Result::ok)
                            .map(|entry| entry.file_name())
                            .filter(|name| name != "index.html")
                            .collect(),
                        Err(e) if e.kind() == io::ErrorKind::NotFound => {
                            fs::create_dir(&page_dir).with_context(|| {
                                format!("cannot create page directory {}", page_dir.display())
                            })?;
                            HashSet::new()
                        }
                        Err(e) => {
                            return Err(e).with_context(|| {
                                format!("cannot read page directory {}", page_dir.display())
                            });
                        }
                    };

                    // Markdown -> HTML pipeline:
                    // 1. Process shortcodes in markdown.
                    let markdown: String = match shortcode_manager.render_shortcodes(markdown) {
                        Ok(markdown) => markdown,
                        Err(e) => {
                            return Err(e).with_context(|| {
                                format!("cannot render shortcodes in {}", path.to_string_lossy())
                            });
                        }
                    };
                    // 2. Convert processed markdown to HTML. Because `markdown-rs`
                    // outputs a full HTML page, we grab only its <body> content
                    // before passing it to Tera.
                    let (body_contents, has_code_blocks) =
                        markdown_to_body_html(&markdown, &markdown_options());
                    // Set some page metadata.
                    page.set_content(body_contents)
                        .set_has_code_block(has_code_blocks);
                    // 3. Render ("bake") the HTML contents into a full-formed page.
                    let rendered_page = page.parbake(tera)?;
                    // 4. Perform some post-processing on the HTML page.
                    let (rendered_page, copied_images) = match postprocess_html(
                        rendered_page,
                        &page_dir,
                        &self.content_path,
                        &self.static_path,
                    ) {
                        Ok(result) => result,
                        Err(e) => {
                            return Err(e)
                                .with_context(|| format!("cannot postprocess {}", page.slug()));
                        }
                    };
                    for copied_image in &copied_images {
                        logs.push(format!(
                            "  COPY {}",
                            page_dir.join(copied_image).to_string_lossy()
                        ));
                    }
                    // 5. Create the index.html file!
                    let output_path = page_dir.join("index.html");
                    fs::write(&output_path, rendered_page)?;

                    logs.push(format!("  WRITE {}", output_path.to_string_lossy()));

                    // Delete leftover (stale) files in the page directory.
                    for stale_file in
                        existing_files.difference(&copied_images.into_iter().collect())
                    {
                        let stale_path = page_dir.join(stale_file);
                        if let Err(e) = fs::remove_file(&stale_path) {
                            eprintln!("cannot delete stale file {}:\n{e}", stale_path.display());
                        } else {
                            logs.push(format!("  DELETE {}", stale_path.display()));
                        }
                    }

                    Ok(logs)
                })();

                match result_inner {
                    Ok(logs) => Ok((page, logs)),
                    Err(e) => Err(e.context(format!("cannot build {}", page.slug()))),
                }
            })
            .collect::<Result<_>>()?;

        // Phase 3 (sequential):
        // - print collected logs
        // - push successfully built pages to page bundle
        for (page, logs) in page_build_results {
            page_bundle.add_page(page);
            for l in &logs {
                println!("{l}");
            }
        }

        // Build home page (index).
        page_bundle.sort_pages();
        let index_checksum = Checksum::from_data(&serde_json::to_string(&page_bundle.pages())?);
        let should_rebuild_index = if let Some(sm) = &mut self.state_manager {
            sm.set_index_checksum(index_checksum);
            sm.should_rebuild_index()
        } else {
            true
        };
        if should_rebuild_index {
            let rendered_index = page_bundle.parbake(self.tera(), build_time)?;
            let (rendered_index, _) = postprocess_html(
                rendered_index,
                &self.output_path,
                &self.content_path,
                &self.static_path,
            )?;

            let index_path = self.output_path.join("index.html");
            fs::write(&index_path, rendered_index)?;

            println!("WRITE {}", index_path.to_string_lossy());
        }

        if should_full_rebuild {
            // Build 404 page
            self.bake_404()?;
        }

        // Copy files in static directory
        self.copy_static_files()?;

        let mut robots_context = Context::new();
        robots_context.insert("generate_sitemap", &self.config.generate_sitemap);
        let rendered_robots = self.tera().render("robots.txt", &robots_context)?;
        let robots_path = self.output_path.join("robots.txt");
        fs::write(&robots_path, rendered_robots)?;
        println!("WRITE {}", robots_path.display());

        if self.config.generate_sitemap {
            let rendered_sitemap = page_bundle.bake_sitemap(self.tera())?;
            let sitemap_path = self.output_path.join("sitemap.xml");
            fs::write(&sitemap_path, rendered_sitemap)?;
            println!("WRITE {}", sitemap_path.display());
        }

        if self.config.generate_atom_feed {
            let rendered_feed = page_bundle.bake_atom_feed(self.tera())?;
            let feed_path = self.output_path.join("atom.xml");
            fs::write(&feed_path, rendered_feed)?;
            println!("WRITE {}", feed_path.display());
        }

        // Save new state file
        if let Some(sm) = &mut self.state_manager {
            sm.write_state_file_and_commit(self.config.pretty_print_state_cache)?;
        }

        // load_syntax_theme("gruvbox (Light) (Hard)", &self.theme_path, &self.output_path)?;

        Ok(())
    }

    fn bake_404(&self) -> Result<()> {
        let mut context = Context::new();
        context.insert("title", "404");
        let rendered = match self.tera().render("404.html", &context) {
            Ok(r) => r,
            Err(e) => {
                if matches!(e.kind(), tera::ErrorKind::TemplateNotFound(_)) {
                    println!("cannot find template '404.html', consider adding one");
                    return Ok(());
                }
                return Err(e.into());
            }
        };
        let path = self.output_path.join("404.html");
        fs::write(&path, rendered)?;
        println!("WRITE {}", path.display());
        Ok(())
    }

    /// Copies files from the static directory to the output directory.
    ///
    /// - preserves directory structure
    /// - only copies directories and regular files
    /// - only copies files that have changed
    /// - overwrites existing files
    /// - continues on individual file errors
    /// - deletes stale files (deleted) and directories (empty)
    fn copy_static_files(&mut self) -> Result<()> {
        if !self.static_path.exists() {
            return Ok(());
        }
        let Ok(metadata) = fs::symlink_metadata(&self.static_path) else {
            return Ok(());
        };
        if !metadata.is_dir() {
            return Ok(());
        }
        let output_path = self.output_path.clone();
        self.copy_static_dir_recursive(Path::new(""), &output_path)?;

        // delete stale static files
        if let Some(sm) = &self.state_manager {
            let stale_files = sm.get_stale_static_files_in_order_of_deletion();
            for (stale_file, is_file) in stale_files {
                let stale_path = output_path.join(stale_file);
                if is_file {
                    if let Err(e) = fs::remove_file(&stale_path) {
                        eprintln!("cannot delete stale file {}:\n{e}", stale_file.display());
                    } else {
                        println!("DELETE [static file] {}", stale_file.display());
                    }
                } else {
                    // empty directory (unless theres a page with the same name)
                    // try to delete the directory
                    if fs::remove_dir(&stale_path).is_ok() {
                        println!("DELETE [static dir ] {}/", stale_file.display());
                    }
                }
            }
        }

        Ok(())
    }

    /// Recursively copies a static source directory to `dest`.
    ///
    /// - `src_relative_path`: source directory, relative to `self.static_path`
    /// - `dest`: destination directory to copy to
    fn copy_static_dir_recursive(&mut self, src_relative_path: &Path, dest: &Path) -> Result<()> {
        let dir_path = self.static_path.join(src_relative_path);
        let entries = match fs::read_dir(&dir_path) {
            Ok(e) => e,
            Err(e) => {
                eprintln!("cannot read dir {}: {e}", dir_path.display());
                return Ok(());
            }
        };

        for entry in entries {
            let entry = match entry {
                Ok(e) => e,
                Err(e) => {
                    eprintln!("cannot read direntry in {}: {e}", dir_path.display());
                    continue;
                }
            };
            let entry_path = entry.path();
            let file_type = match entry.file_type() {
                Ok(m) => m,
                Err(e) => {
                    eprintln!("cannot get filetype of {}: {e}", entry_path.display());
                    continue;
                }
            };

            // don't copy symlinks
            if file_type.is_symlink() {
                eprintln!("skipping symlink: {}", entry_path.display());
                continue;
            }

            let entry_file_name = entry.file_name();
            let dest_path = dest.join(&entry_file_name);

            let entry_relative_path = src_relative_path.join(entry_file_name);

            if file_type.is_file() {
                // Copy regular file (overwrites existing)
                let has_changed = match &mut self.state_manager {
                    Some(sm) => sm.fast_set_next_static_file_state_and_check_if_changed(
                        &entry_path,
                        entry_relative_path,
                    )?,
                    None => true,
                };
                // TODO: toggling minify_css in the config does not invalidate
                // unchanged .css files, you then have to run w/ --fresh. fix this
                if !has_changed {
                    continue;
                }
                let should_copy = if self.config.minify_css
                    && entry_path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("css"))
                {
                    match write_minified_css(&entry_path, &dest_path) {
                        Ok(()) => {
                            println!("COPY [static file] {} (MINIFIED)", dest_path.display());
                            false
                        }
                        Err(e) => {
                            eprintln!(
                                "cannot minify {}, copying instead: {e}",
                                entry_path.display()
                            );
                            true
                        }
                    }
                } else {
                    true
                };
                if !should_copy {
                    continue;
                }
                match fs::copy(&entry_path, &dest_path) {
                    Ok(_) => {
                        println!("COPY [static file] {}", dest_path.display());
                    }
                    Err(e) => {
                        eprintln!(
                            "cannot copy {} to {}: {e}",
                            entry_path.display(),
                            dest_path.display()
                        );
                    }
                }
            } else if file_type.is_dir() {
                // Create destination directory if needed
                let does_not_exist = match &mut self.state_manager {
                    Some(sm) => sm.fast_set_next_static_file_state_and_check_if_changed(
                        &entry_path,
                        entry_relative_path.clone(),
                    )?,
                    None => true,
                };
                if does_not_exist {
                    // NOTE: a directory could be marked as removed according
                    // to its updated state in the static map, but it could
                    // still correctly exist if there was a page with the same
                    // name that created that directory.
                    println!("COPY [static dir ] {}/", dest_path.display());
                    if let Err(e) = fs::create_dir_all(&dest_path) {
                        eprintln!("cannot create dir {}: {e}", dest_path.display());
                        continue;
                    }
                }
                // TODO: optimization: if the directory doesn't exist,
                // Recurse into subdirectory
                self.copy_static_dir_recursive(&entry_relative_path, &dest_path)?;
            }
        }

        Ok(())
    }
}
