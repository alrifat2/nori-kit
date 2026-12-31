use std::{
    fs,
    path::{Path, PathBuf},
};

use nori_core::{
    context::FileKind,
    tool::{CancelToken, Outcome, Plan, Tool, ToolError},
};
use pulldown_cmark::{Options, Parser, html::push_html};

use super::{check_readable, fonts::file_link};
use crate::{
    docx::escaped,
    each::{plan_each, run_each},
    text_file::read_text,
};

const STYLE: &str = "body{font:15px/1.55 -apple-system,'Helvetica Neue',sans-serif;color:#1d1d1f;max-width:46em;margin:2em auto;padding:0 1.5em;overflow-wrap:anywhere}h1,h2,h3,h4{line-height:1.25;margin:1.4em 0 .5em;break-after:avoid}h1:first-child{margin-top:0}pre,code{font:.88em Menlo,monospace;background:#f5f5f7;border-radius:4px}code{padding:.1em .3em}pre{padding:.8em 1em;white-space:pre-wrap}pre code{padding:0;background:none;font-size:1em}blockquote{margin:1em 0;padding-left:1em;border-left:3px solid #d2d2d7;color:#6e6e73}table{border-collapse:collapse;margin:1em 0}td,th{border:1px solid #d2d2d7;padding:.35em .7em}th{background:#f5f5f7}img{max-width:100%}a{color:#0066cc}hr{border:0;border-top:1px solid #d2d2d7;margin:2em 0}@media print{*{-webkit-print-color-adjust:exact!important}body{max-width:none;margin:0;padding:0}pre,blockquote,table,img{break-inside:avoid}}";

fn body_from(markdown: &str) -> String {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    let mut body = String::new();
    push_html(&mut body, Parser::new_ext(markdown, options));
    body
}

fn page(head: &str, markdown: &str) -> String {
    format!(
        "<!doctype html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n{head}<style>{STYLE}</style>\n</head>\n<body>\n{}</body>\n</html>\n",
        body_from(markdown)
    )
}

pub fn page_from_markdown(markdown: &str, input: &Path) -> String {
    let folder = fs::canonicalize(input)
        .ok()
        .and_then(|input| Some(file_link(input.parent()?)))
        .unwrap_or_default();
    page(&format!("<base href=\"{folder}/\">\n"), markdown)
}

pub struct MarkdownToHtml;

impl Tool for MarkdownToHtml {
    fn id(&self) -> &str {
        "markdown-to-html"
    }

    fn name(&self) -> &str {
        "HTML"
    }

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        plan_each(inputs, "html", |input| {
            check_readable(input, |kind| kind == FileKind::Markdown)
        })
    }

    fn run(
        &self,
        plan: &Plan,
        progress: &dyn Fn(f32),
        cancel: &CancelToken,
    ) -> Result<Outcome, ToolError> {
        run_each(plan, progress, cancel, |input, output| {
            let title = escaped(&input.file_stem().unwrap_or_default().to_string_lossy());
            let head = format!("<title>{title}</title>\n");
            fs::write(output, page(&head, &read_text(input)?))
                .map_err(|error| ToolError::io(output, error))
        })
    }
}

#[cfg(test)]
#[path = "markdown_test.rs"]
mod tests;
