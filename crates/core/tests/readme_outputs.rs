//! The `links` and `images` outputs the package READMEs show are what the converter gives.

use html_to_markdown_converter::{Images, Links, Mode, Options, convert};

/// The HTML of the READMEs' `links` and `images` example.
const HTML: &str = concat!(
    "<main><h1>New wing</h1>",
    "<p>Read the <a href=\"https://example.com/news?utm_source=feed&amp;page=2\">announcement</a>.</p>",
    "<p><img src=\"https://example.com/wing.jpg\" alt=\"The new wing\"></p>",
    "<p><img src=\"https://example.com/map.png\"></p>",
    "<p>Opens on Saturday.</p></main>",
);

const READMES: [&str; 8] = [
    "crates/core/README.md",
    "bindings/python/README.md",
    "bindings/node/README.md",
    "bindings/go/README.md",
    "bindings/dotnet/README.md",
    "bindings/java/README.md",
    "bindings/ruby/README.md",
    "bindings/php/README.md",
];

/// How each language starts the name of an option's value, such as `Links::Keep` (Rust),
/// `LinkMode.KEEP` (Java) or `links: :keep` (Ruby). The first that fits counts.
const VALUES: [(&str, &str); 14] = [
    ("links: :", "links"),
    ("images: :", "images"),
    ("links: ", "links"),
    ("images: ", "images"),
    ("links=", "links"),
    ("images=", "images"),
    ("Links::", "links"),
    ("Images::", "images"),
    ("LinkMode::", "links"),
    ("ImageMode::", "images"),
    ("LinkMode.", "links"),
    ("ImageMode.", "images"),
    ("Links", "links"),
    ("Images", "images"),
];

/// The option a README line names, as (`links` or `images`, the value in snake_case), and the
/// rest of the line.
fn option(line: &str) -> Option<(&'static str, String, &str)> {
    let (kind, rest) = VALUES
        .iter()
        .find_map(|(start, kind)| Some((*kind, line.strip_prefix(start)?)))?;
    let (value, shown) = rest.split_once(char::is_whitespace)?;
    let value = value.trim_matches(['"', '\'']);
    let constant = !value.contains(|character: char| character.is_ascii_lowercase());
    let mut snake = String::new();
    for (index, character) in value.chars().enumerate() {
        if character.is_ascii_uppercase() && index > 0 && !constant {
            snake.push('_');
        }
        snake.push(character.to_ascii_lowercase());
    }
    Some((kind, snake, shown.trim()))
}

/// The `full` Markdown with one option set, or `None` for an option the converter lacks.
fn markdown(kind: &str, value: &str) -> Option<String> {
    let mut options = Options::new().with_mode(Mode::Full);
    options = match (kind, value) {
        ("links", "keep") => options.with_links(Links::Keep),
        ("links", "clean") => options.with_links(Links::Clean),
        ("links", "text") => options.with_links(Links::Text),
        ("images", "keep") => options.with_images(Images::Keep),
        ("images", "with_alt") => options.with_images(Images::WithAlt),
        ("images", "alt") => options.with_images(Images::Alt),
        ("images", "drop") => options.with_images(Images::Drop),
        _ => return None,
    };
    convert(HTML, &options)
        .ok()
        .map(|result| result.to_string())
}

#[test]
fn the_links_and_images_outputs_in_the_readmes_are_real() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../");
    let mut failures = Vec::new();
    for readme in READMES {
        let text = std::fs::read_to_string(format!("{root}{readme}")).unwrap_or_default();
        assert!(text.contains("utm_source=feed&amp;page=2"), "{readme}");
        let mut shown: Vec<(&str, String, Vec<&str>)> = Vec::new();
        let mut in_text = false;
        for line in text.lines() {
            if line.starts_with("```") {
                in_text = line == "```text";
                continue;
            }
            if !in_text {
                continue;
            }
            if let Some((kind, value, rest)) = option(line) {
                shown.push((kind, value, vec![rest]));
            } else if line.starts_with("    ")
                && !line.trim().is_empty()
                && let Some(last) = shown.last_mut()
            {
                last.2.push(line.trim());
            }
        }
        // Three links lines and four images lines, each checked.
        assert_eq!(shown.len(), 7, "{readme}: {shown:?}");
        for (kind, value, lines) in &shown {
            let Some(output) = markdown(kind, value) else {
                failures.push(format!("{readme}: no such option {kind}={value}"));
                continue;
            };
            for line in lines {
                let good = if *line == "(nothing)" {
                    !output.contains("![") && !output.contains("The new wing")
                } else {
                    output.contains(line)
                };
                if !good {
                    failures.push(format!(
                        "{readme}: {kind}={value} shows {line:?}:\n{output}"
                    ));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
