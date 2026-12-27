//! The JSON in the READMEs and guides, such as MCP client configurations, is valid JSON, and the
//! guides of the language packages have the same layout.

#[cfg(test)]
mod readme_snippets {
    use std::fs;
    use std::path::Path;

    const READMES: [&str; 7] = [
        "README.md",
        "crates/core/README.md",
        "docs/fetch.md",
        "docs/cli.md",
        "docs/mcp.md",
        "bindings/python/README.md",
        "bindings/node/README.md",
    ];

    #[test]
    fn json_snippets_parse() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut snippets = 0;
        for readme in READMES {
            let text = fs::read_to_string(root.join(readme))
                .unwrap_or_else(|error| panic!("cannot read {readme}: {error}"));
            for (index, block) in text.split("```json\n").skip(1).enumerate() {
                let json = block.split("```").next().unwrap_or_default();
                if let Err(error) = serde_json::from_str::<serde_json::Value>(json) {
                    panic!("{readme}, JSON snippet {}: {error}", index + 1);
                }
                snippets += 1;
            }
        }
        assert!(snippets >= 2, "only {snippets} JSON snippets found");
    }

    /// The packages, and whether each comes with the `htm` command.
    const GUIDES: [(&str, bool); 8] = [
        ("crates/core", true),
        ("bindings/python", true),
        ("bindings/node", true),
        ("bindings/go", false),
        ("bindings/dotnet", false),
        ("bindings/java", false),
        ("bindings/ruby", false),
        ("bindings/php", false),
    ];

    /// The headings of a guide, outside code blocks.
    fn headings(text: &str) -> Vec<&str> {
        let mut in_code = false;
        text.lines()
            .filter(|line| {
                in_code ^= line.starts_with("```");
                !in_code && (line.starts_with("## ") || line.starts_with("### "))
            })
            .collect()
    }

    #[test]
    fn package_guides_have_the_same_layout() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        for (package, has_command) in GUIDES {
            let text = fs::read_to_string(root.join(package).join("README.md"))
                .unwrap_or_else(|error| panic!("cannot read the guide of {package}: {error}"));
            let headings = headings(&text);
            let sections: Vec<&str> = headings
                .iter()
                .filter_map(|heading| heading.strip_prefix("## "))
                .map(|section| match section {
                    // Each language's own word for it.
                    "Threads and async" | "Async" | "Concurrency" | "Processes" => "Threads",
                    section => section,
                })
                .collect();
            let mut expected = vec!["Install", "Quick start", "API"];
            // The Rust crate is built from source on every platform.
            if package != "crates/core" {
                expected.push("Platforms");
            }
            expected.extend(["Options", "Results", "Blocked and empty pages"]);
            expected.extend(["Fetching pages", "Threads"]);
            if has_command {
                expected.push("Command line and MCP server");
            }
            expected.extend(["Links", "License"]);
            assert_eq!(sections, expected, "{package}");
            for part in ["### Errors", "### Settings"] {
                assert!(headings.contains(&part), "{package}: no {part:?}");
            }
            let opening = text.split("\n## ").next().unwrap_or_default();
            assert!(
                opening.contains("Clean Markdown from web pages in milliseconds."),
                "{package}"
            );
            let count = |needle: &str| opening.matches(needle).count();
            assert!(count("https://img.shields.io/") >= 5, "{package}: badges");
            assert!(count("\n- ") >= 7, "{package}: opening list");
        }
    }
}
