use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use glob::glob;
use regex::Regex;
use tera::{Context, Kwargs, State, Tera, TeraResult};

static SHORTCODE_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{\{-?\s*[a-zA-Z_][a-zA-Z0-9_]*\s*\(").unwrap());

const SHORTCODE_DIR: &str = "_shortcodes";

struct Shortcode {
    tera: Tera,
}

impl Shortcode {
    fn new(content: &str) -> TeraResult<Self> {
        let mut tera = Tera::default();
        tera.autoescape_on(Vec::<&str>::new());
        tera.add_raw_template("main", content)?;
        Ok(Shortcode { tera })
    }
}

impl tera::Function<TeraResult<tera::Value>> for Shortcode {
    fn call(&self, kwargs: Kwargs, _: &State) -> TeraResult<tera::Value> {
        let mut context = Context::new();
        for (k, v) in kwargs.iter() {
            context.insert_value(k.to_string(), v.clone());
        }
        let html = self.tera.render("main", &context)?;
        Ok(tera::Value::safe_string(&html))
    }
}

pub struct ShortcodeManager {
    tera: Option<Tera>,
}

impl ShortcodeManager {
    pub fn new<P: AsRef<Path>>(template_path: P) -> Self {
        let shortcode_dir_path = template_path.as_ref().join(SHORTCODE_DIR);

        let shortcode_paths: Vec<_> =
            glob(shortcode_dir_path.join("*.html").to_string_lossy().as_ref())
                .unwrap()
                .flatten()
                .collect();
        if shortcode_paths.is_empty() {
            return ShortcodeManager { tera: None };
        }

        let mut tera = Tera::default();
        let mut shortcode_names = Vec::new();

        for path in shortcode_paths {
            let content = match fs::read_to_string(&path) {
                Ok(content) => content,
                Err(e) => {
                    eprintln!("cannot read shortcode template {}: {}", path.display(), e);
                    continue;
                }
            };

            let name = path.file_stem().unwrap().to_string_lossy();
            let shortcode = match Shortcode::new(content.trim()) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("cannot parse shortcode template {}: {}", path.display(), e);
                    continue;
                }
            };
            tera.register_function(name.to_string(), shortcode);
            shortcode_names.push(name.to_string());
        }

        println!("Shortcodes: {}", shortcode_names.join(", "));

        ShortcodeManager { tera: Some(tera) }
    }

    pub fn render_shortcodes(&self, content: String) -> TeraResult<String> {
        // No shortcodes templates defined
        let Some(ref tera) = self.tera else {
            return Ok(content);
        };
        // No shortcodes found in `content`
        if !SHORTCODE_REGEX.is_match(&content) {
            return Ok(content);
        }
        tera.render_str(&content, &Context::new(), false)
    }
}
