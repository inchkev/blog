use std::fs;
use std::path::Path;

use anyhow::{anyhow, Result};
use lightningcss::stylesheet::{MinifyOptions, ParserOptions, PrinterOptions, StyleSheet};
use oxc_allocator::Allocator;
use oxc_codegen::{Codegen, CodegenOptions, CommentOptions};
use oxc_minifier::{CompressOptions, MangleOptions, Minifier, MinifierOptions};
use oxc_parser::Parser;
use oxc_span::SourceType;

use crate::config::MinifyConfig;

pub fn maybe_write_minified(config: &MinifyConfig, src: &Path, dest: &Path) -> Option<Result<()>> {
    let ext = src
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "css" if config.css => Some(try_write_minified_css(src, dest)),
        "js" if config.js => Some(try_write_minified_js(src, dest)),
        _ => None,
    }
}

fn try_write_minified_css(src: &Path, dest: &Path) -> Result<()> {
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

fn try_write_minified_js(src: &Path, dest: &Path) -> Result<()> {
    let source_text = fs::read_to_string(src)?;
    let allocator = Allocator::default();
    // Not a module: templates/page.html loads plain <script> tags, so top-level
    // names are shared globals. The mangler would rename them if we parsed as a module.
    let parsed = Parser::new(&allocator, &source_text, SourceType::script()).parse();
    if !parsed.diagnostics.is_empty() {
        let messages: Vec<String> = parsed.diagnostics.iter().map(ToString::to_string).collect();
        return Err(anyhow!("{}", messages.join("; ")));
    }
    let mut program = parsed.program;
    let result = Minifier::new(MinifierOptions {
        mangle: Some(MangleOptions::default()),
        mangle_properties: None,
        compress: Some(CompressOptions::smallest()),
    })
    .minify(&allocator, &mut program);
    let output = Codegen::new()
        .with_options(CodegenOptions {
            minify: true,
            comments: CommentOptions::disabled(),
            ..CodegenOptions::default()
        })
        .with_scoping(result.scoping)
        .with_private_member_mappings(result.class_private_mappings)
        .build(&program);
    fs::write(dest, output.code)?;
    Ok(())
}
