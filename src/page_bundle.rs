use anyhow::Result;
use serde::Serialize;
use tera::{Context, Tera};

use crate::page::{Page, PartialPage};

#[derive(Default, Debug, Serialize)]
pub struct PageBundle {
    pages: Vec<PartialPage>,
}

impl PageBundle {
    pub fn pages(&self) -> &[PartialPage] {
        &self.pages
    }

    pub fn add_page(&mut self, page: Page) -> &mut Self {
        self.pages.push(page.into());
        self
    }

    pub fn sort_pages(&mut self) {
        self.pages
            .sort_by(|a, b| b.date().cmp(&a.date()).then_with(|| a.slug().cmp(b.slug())));
    }

    /// Note: to ensure a consistent order of pages, call `sort_pages` first.
    pub fn parbake(&self, tera: &Tera, build_time: Option<&str>) -> Result<String> {
        let mut context = Context::new();
        context.insert("pages", &self.pages);
        context.insert("build_time", build_time.unwrap_or_default());
        Ok(tera.render("index.html", &context)?)
    }

    pub fn bake_sitemap(&self, tera: &Tera) -> Result<String> {
        let mut context = Context::new();
        context.insert("pages", &self.pages);
        Ok(tera.render("sitemap.xml", &context)?)
    }

    /// like `parbake()`, you should call `sort_pages` first.
    pub fn bake_atom_feed(&self, tera: &Tera) -> Result<String> {
        let mut context = Context::new();
        context.insert("pages", &self.pages);
        Ok(tera.render("atom.xml", &context)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page::PageFrontMatter;

    fn page(slug: &str, date: Option<&str>) -> Page {
        let mut fm = serde_json::json!({ "slug": slug });
        if let Some(date) = date {
            fm["date"] = date.into();
        }
        let fm: PageFrontMatter = serde_json::from_value(fm).unwrap();
        Page::try_from_front_matter(fm, "").unwrap()
    }

    #[test]
    fn sort_pages_by_date_and_slug() {
        let mut bundle = PageBundle::default();
        bundle
            .add_page(page("undated", None))
            .add_page(page("b-tie", Some("2026-01-01")))
            .add_page(page("older", Some("2025-06-01")))
            .add_page(page("a-tie", Some("2026-01-01")))
            .add_page(page("newest", Some("2026-11-26")));
        bundle.sort_pages();
        let slugs: Vec<_> = bundle.pages().iter().map(PartialPage::slug).collect();
        assert_eq!(slugs, ["newest", "a-tie", "b-tie", "older", "undated"]);
    }
}
