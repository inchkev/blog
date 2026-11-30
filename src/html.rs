use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use anyhow::Result;
use kuchikiki::iter::Siblings;
use kuchikiki::traits::TendrilSink;
use kuchikiki::NodeRef;
use markup5ever::{local_name, namespace_url, ns, QualName};
use syntect::html::{ClassStyle, ClassedHTMLGenerator};
use syntect::util::LinesWithEndings;

pub const SYNTECT_CLASSSTYLE: ClassStyle = ClassStyle::SpacedPrefixed { prefix: "_" };

#[must_use]
pub fn ss() -> &'static syntect::parsing::SyntaxSet {
    static PS: LazyLock<syntect::parsing::SyntaxSet> =
        LazyLock::new(syntect::parsing::SyntaxSet::load_defaults_newlines);
    &PS
}

fn get_image_dims<P: AsRef<Path>>(path: P) -> Result<imagesize::ImageSize> {
    let size = imagesize::size(path)?;
    Ok(size)
}

pub fn get_body_children_of_document(document: &NodeRef) -> Siblings {
    document.select_first("body").unwrap().as_node().children()
}

/// Adds width/height attributes to image tags
pub fn add_dimensions_to_images<P: AsRef<Path>, Q: AsRef<Path>>(
    document: &NodeRef,
    image_dir: P,
    static_dir: Q,
) {
    for img_tag in document.select("img").unwrap() {
        let src_str = {
            let attributes = img_tag.attributes.borrow();
            let Some(src_str) = attributes.get("src").map(ToOwned::to_owned) else {
                continue;
            };
            if src_str.is_empty() {
                continue;
            }
            src_str
        };
        let img_path = Path::new(&src_str);
        let img_path = if img_path.is_absolute() {
            static_dir
                .as_ref()
                .join(img_path.strip_prefix("/").unwrap())
        } else {
            image_dir.as_ref().join(img_path)
        };
        let Ok(img_canonical_path) = img_path.canonicalize() else {
            continue;
        };
        if let Ok(img_dims) = get_image_dims(img_canonical_path) {
            let mut attributes = img_tag.attributes.borrow_mut();
            attributes.insert("loading", "lazy".to_string());
            attributes.insert("decoding", "async".to_string());
            attributes.insert("width", img_dims.width.to_string());
            attributes.insert("height", img_dims.height.to_string());
        }
    }
}

pub fn wrap_images_with_figure_tags(document: &NodeRef) {
    for img_tag in document.select("img[title]").unwrap() {
        let img_node = img_tag.as_node();

        // Get the title attribute value
        let maybe_title = {
            let attributes = img_tag.attributes.borrow();
            attributes.get("title").map(ToOwned::to_owned)
        };
        let Some(caption_text) = maybe_title else {
            continue;
        };

        {
            // Remove the title attribute
            let mut attributes = img_tag.attributes.borrow_mut();
            attributes.remove("title");

            // If there is no alt text, set it as the caption text
            if attributes.get("alt").is_none_or(str::is_empty) {
                attributes.insert("alt", caption_text.clone());
            }
        }

        // Create figure and figcaption elements
        let figure =
            NodeRef::new_element(QualName::new(None, ns!(html), local_name!("figure")), None);
        let figcaption = NodeRef::new_element(
            QualName::new(None, ns!(html), local_name!("figcaption")),
            None,
        );
        figcaption.append(NodeRef::new_text(&caption_text));

        // Insert figure before img, move img into figure, add figcaption
        img_node.insert_before(figure.clone());
        img_node.detach();
        figure.append(img_node.clone());
        figure.append(figcaption);
    }
}

/// Copies images with relative filepaths in the document to the output
/// directory and updates the src attributes to use the new location.
///
/// Returns a list of copied filenames.
pub fn copy_relative_path_images_and_update_image_src<P: AsRef<Path>, Q: AsRef<Path>>(
    document: &NodeRef,
    src_dir: P,
    dest_dir: Q,
) -> Result<Vec<OsString>> {
    let mut copied_files = Vec::new();

    for img_tag in document.select("img").unwrap() {
        let src_str = {
            let attributes = img_tag.attributes.borrow();
            let Some(src_str) = attributes.get("src").map(ToOwned::to_owned) else {
                continue;
            };
            if src_str.is_empty() {
                continue;
            }
            src_str
        };
        let img_src_path = Path::new(&src_str);
        if img_src_path.is_absolute() {
            continue;
        }
        let Some(img_src_file_name) = img_src_path.file_name() else {
            continue;
        };
        let Ok(img_canonical_path) = src_dir.as_ref().join(img_src_path).canonicalize() else {
            continue;
        };

        let img_dest = dest_dir.as_ref().join(img_src_file_name);
        fs::copy(&img_canonical_path, &img_dest)?;
        {
            let mut attributes = img_tag.attributes.borrow_mut();
            attributes.insert("src", img_src_file_name.to_string_lossy().into());
        }
        copied_files.push(img_src_file_name.to_os_string());
    }
    Ok(copied_files)
}

pub fn update_references_section(document: &NodeRef) {
    for backref in document.select("a[data-footnote-backref]").unwrap() {
        let backref_node = backref.as_node();

        let backref_symbol_node = backref_node.first_child().unwrap();
        let mut backref_symbol_text = backref_symbol_node.as_text().unwrap().borrow_mut();
        *backref_symbol_text = backref_symbol_text.replace('\u{21A9}', "^");
        // NOTE: If you'd like to keep U+21A9, read the following:
        // Add the U+FE0F "text varation selector" character after
        // the backref symbol (U+21A9 leftwards arrow with hook)

        // Move backref to the beginning of the paragraph
        let Some(parent) = backref_node.parent() else {
            continue;
        };

        // Make sure parent is a <p> tag
        if parent.as_element().map(|e| e.name.local.as_ref()) != Some("p") {
            continue;
        }

        // Remove trailing space before backref if it exists
        if let Some(prev_sibling) = backref_node.previous_sibling() {
            if let Some(prev_text) = prev_sibling.as_text() {
                let mut prev_text = prev_text.borrow_mut();
                if prev_text.ends_with(' ') {
                    *prev_text = prev_text.trim_end().into();
                }
            }
        }

        // Move backref node to the beginning of the <p> tag
        backref_node.detach();
        if parent.first_child().is_some() {
            parent.prepend(backref_node.clone());
            // Add a space after the backref
            let space_node = NodeRef::new_text(" ");
            backref_node.insert_after(space_node);
        } else {
            // If paragraph is somehow empty, just append
            parent.append(backref_node.clone());
        }
    }
}

pub fn has_code_blocks(document: &NodeRef) -> bool {
    document.select("pre code").unwrap().next().is_some()
}

pub fn syntax_highlight_code_blocks(document: &NodeRef) {
    for code_tag in document.select("pre code").unwrap() {
        let Some(class) = ({
            let attributes = code_tag.attributes.borrow();
            attributes.get("class").map(ToOwned::to_owned)
        }) else {
            continue;
        };

        // generated class names take on the form "language-[LANG]"
        let Some(language) = class.split_once('-').map(|p| p.1.to_owned()) else {
            continue;
        };

        // dbg!(&language);

        let syntax = ss().find_syntax_by_token(&language).unwrap_or_else(|| {
            eprintln!("unknown code language \"{language}\"");
            ss().find_syntax_plain_text()
        });

        let mut html_generator =
            ClassedHTMLGenerator::new_with_class_style(syntax, ss(), SYNTECT_CLASSSTYLE);

        let code = code_tag.text_contents();
        for line in LinesWithEndings::from(&code) {
            html_generator
                .parse_html_for_line_which_includes_newline(line)
                .unwrap();
        }

        let output_html = html_generator.finalize();
        let code_document = kuchikiki::parse_html().one(output_html);

        let Some(node) = code_tag.as_node().first_child() else {
            continue;
        };
        // remove all existing text
        if let Some(text) = node.as_text() {
            text.borrow_mut().clear();
        }
        for code_node in get_body_children_of_document(&code_document) {
            node.insert_after(code_node);
        }
    }
}

pub fn add_id_to_headings(document: &NodeRef) {
    let mut seen: HashMap<_, usize> = HashMap::new();
    for heading in document.select("h1, h2, h3, h4, h5, h6").unwrap() {
        let mut attributes = heading.attributes.borrow_mut();
        if attributes.contains("id") {
            continue;
        }
        let slug = slug_intl::slugify(&heading.text_contents());
        let count = seen.entry(slug.clone()).or_default();
        *count += 1;
        let id = if *count == 1 {
            slug
        } else {
            format!("{slug}-{count}")
        };
        attributes.insert("id", id);
    }
}
