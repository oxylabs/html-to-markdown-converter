//! Generated benchmark inputs: realistic pages in three sizes, and worst-case malformed HTML
//! shapes. Deterministic, so instruction counts are comparable between runs.

use std::path::Path;

/// A named HTML input.
#[derive(Clone, Debug)]
pub struct Input {
    /// A short, stable name, used as the benchmark id.
    pub name: String,
    /// The HTML.
    pub html: String,
}

impl Input {
    fn new(name: &str, html: String) -> Input {
        Input {
            name: name.to_owned(),
            html,
        }
    }
}

/// Inputs for wall-clock and memory benchmarks.
pub fn standard() -> Vec<Input> {
    vec![
        Input::new("article-10k", article(10_000)),
        Input::new("article-100k", article(100_000)),
        Input::new("article-1m", article(1_000_000)),
        Input::new("nested-div-10k", nested("div", 10_000)),
        Input::new("unclosed-b-100k", nested("b", 100_000)),
        Input::new("nested-list-5k", nested_lists(5_000)),
        Input::new("table-10k-rows", table(10_000)),
        Input::new("text-1m", long_text(1_000_000)),
        Input::new("attribute-1m", long_attribute(1_000_000)),
    ]
}

/// Smaller inputs for instruction counting under Valgrind, which runs far slower than a native run.
pub fn small() -> Vec<Input> {
    vec![
        Input::new("article-10k", article(10_000)),
        Input::new("article-100k", article(100_000)),
        Input::new("nested-div-1k", nested("div", 1_000)),
        Input::new("unclosed-b-10k", nested("b", 10_000)),
        Input::new("nested-list-1k", nested_lists(1_000)),
        Input::new("table-1k-rows", table(1_000)),
        Input::new("text-100k", long_text(100_000)),
    ]
}

/// The small input called `name`, or an empty document if there is none.
pub fn small_by_name(name: &str) -> String {
    small()
        .into_iter()
        .find(|i| i.name == name)
        .map(|i| i.html)
        .unwrap_or_default()
}

/// Real pages for local measurements: every `*.html` file in the directory named by
/// `HTM_BENCH_PAGES`, sorted by name. Empty when the variable is not set.
pub fn local_pages() -> Vec<Input> {
    let Some(dir) = std::env::var_os("HTM_BENCH_PAGES") else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(Path::new(&dir)) else {
        return Vec::new();
    };
    let mut paths: Vec<_> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "html"))
        .collect();
    paths.sort();
    paths
        .into_iter()
        .filter_map(|path| {
            let html = std::fs::read_to_string(&path).ok()?;
            let name = path.file_stem()?.to_string_lossy().into_owned();
            Some(Input { name, html })
        })
        .collect()
}

/// A page with navigation, headings, paragraphs, links, lists, code, a table and a quote,
/// repeated until it reaches about `target` bytes.
fn article(target: usize) -> String {
    let mut html = String::with_capacity(target + 2_048);
    html.push_str(
        "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Benchmark article</title></head><body>\
         <header><nav><a href=\"/\">Home</a> <a href=\"/docs\">Docs</a> <a href=\"/blog\">Blog</a></nav></header>\
         <main><article><h1>Benchmark article</h1>",
    );
    let mut section = 0usize;
    while html.len() < target {
        section += 1;
        html.push_str(&format!(
            "<h2>Section {section}</h2>\
             <p>Paragraph {section} has <a href=\"/page/{section}\">a link</a>, <em>emphasis</em>, <strong>strong text</strong> \
             and <code>inline code</code>. The quick brown fox jumps over the lazy dog, again and again, until the line wraps.</p>\
             <ul><li>First item</li><li>Second item with <a href=\"https://example.com/{section}\">an absolute link</a></li><li>Third item</li></ul>\
             <pre><code class=\"language-rust\">fn main() {{\n    println!(\"section {section}\");\n}}</code></pre>\
             <table><thead><tr><th>Name</th><th>Value</th></tr></thead><tbody><tr><td>alpha</td><td>{section}</td></tr>\
             <tr><td>beta</td><td>{}</td></tr></tbody></table>\
             <blockquote><p>A quotation in section {section}.</p></blockquote>",
            section * 2
        ));
    }
    html.push_str("</article></main><footer><p>Footer text</p></footer></body></html>");
    html
}

/// `n` nested, unclosed `tag` elements around one line of text.
fn nested(tag: &str, n: usize) -> String {
    let open = format!("<{tag}>");
    let mut html = String::with_capacity(n * open.len() + 64);
    html.push_str("<!DOCTYPE html><html><body>");
    for _ in 0..n {
        html.push_str(&open);
    }
    html.push_str("deep text</body></html>");
    html
}

/// `n` nested lists, each with one unclosed item.
fn nested_lists(n: usize) -> String {
    let mut html = String::with_capacity(n * 8 + 64);
    html.push_str("<!DOCTYPE html><html><body>");
    for _ in 0..n {
        html.push_str("<ul><li>");
    }
    html.push_str("item</body></html>");
    html
}

/// An unclosed table with `rows` rows.
fn table(rows: usize) -> String {
    let mut html = String::with_capacity(rows * 40 + 64);
    html.push_str("<!DOCTYPE html><html><body><table>");
    for row in 0..rows {
        html.push_str(&format!("<tr><td>cell {row}</td><td>{}</td>", row * 3));
    }
    html.push_str("</body></html>");
    html
}

/// One paragraph holding a single text node of about `bytes` bytes.
fn long_text(bytes: usize) -> String {
    let mut html = String::with_capacity(bytes + 64);
    html.push_str("<!DOCTYPE html><html><body><p>");
    while html.len() < bytes {
        html.push_str("words and more words ");
    }
    html.push_str("</p></body></html>");
    html
}

/// One element with an attribute value of `bytes` bytes.
fn long_attribute(bytes: usize) -> String {
    let mut html = String::with_capacity(bytes + 64);
    html.push_str("<!DOCTYPE html><html><body><p title=\"");
    html.push_str(&"x".repeat(bytes));
    html.push_str("\">text</p></body></html>");
    html
}
