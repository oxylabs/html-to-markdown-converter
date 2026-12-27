//! The agent skill that comes with the server: how to use the tools, as `SKILL.md`. It is served
//! as a resource and through the MCP skills extension, and `htm skill` prints it.

use rmcp::model::{
    ReadResourceResult, Resource, ResourceContents, Skill, SkillFrontmatter, SkillResource,
    SkillResources,
};

/// The skill's `SKILL.md`, frontmatter included.
pub const SKILL: &str = include_str!("../../skills/converting-html-to-markdown/SKILL.md");

/// The skill's name, as its frontmatter gives it.
pub(crate) const NAME: &str = "converting-html-to-markdown";

/// The resource URI of `SKILL.md`.
pub(crate) const URI: &str = "skill://converting-html-to-markdown/SKILL.md";

const MIME_TYPE: &str = "text/markdown";

/// The value of a frontmatter field: one line, `name: value`.
fn field(name: &str) -> &'static str {
    SKILL
        .strip_prefix("---\n")
        .and_then(|text| text.split_once("\n---\n"))
        .and_then(|(frontmatter, _)| {
            frontmatter
                .lines()
                .find_map(|line| line.strip_prefix(name)?.strip_prefix(": "))
        })
        .unwrap_or_default()
}

/// The resource that lists `SKILL.md`.
pub(crate) fn resource() -> Resource {
    Resource::new(URI, NAME)
        .with_title("How to use the html-to-markdown tools")
        .with_description(field("description"))
        .with_mime_type(MIME_TYPE)
        .with_size(SKILL.len() as u64)
}

/// The contents of `uri`, if it is the skill's.
pub(crate) fn read(uri: &str) -> Option<ReadResourceResult> {
    (uri == URI).then(|| {
        ReadResourceResult::new(vec![
            ResourceContents::text(SKILL, URI).with_mime_type(MIME_TYPE),
        ])
    })
}

/// The skill's entry for `skills/list` and `skills/get`.
pub(crate) fn entry() -> Skill {
    Skill::new(
        URI,
        SkillFrontmatter::new(field("name"), field("description")),
        SkillResources::Files(vec![SkillResource::from_bytes(URI, SKILL.as_bytes())]),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_entry_matches_the_file() {
        let entry = entry();
        assert_eq!(entry.validate(), Ok(()));
        assert_eq!(entry.name(), NAME);
        let description = field("description");
        assert!(
            description.starts_with("Converts web pages"),
            "{description}"
        );
        // The Agent Skills limits: a name of at most 64 characters, a description of 1,024.
        assert!(NAME.len() <= 64 && description.len() <= 1024);
        // Only the two fields, so the entry's frontmatter is the file's.
        let frontmatter = SKILL
            .strip_prefix("---\n")
            .and_then(|text| text.split_once("\n---\n"))
            .map(|(frontmatter, _)| frontmatter.lines().count());
        assert_eq!(frontmatter, Some(2));
        assert!(read(URI).is_some() && read("skill://other/SKILL.md").is_none());
    }

    #[test]
    fn the_skill_names_only_real_tools_and_arguments() {
        for tool in crate::mcp::tools::NAMES {
            assert!(SKILL.contains(&format!("`{tool}`")), "{tool}");
        }
        for argument in [
            "url",
            "path",
            "html",
            "source_url",
            "mode",
            "start",
            "output_path",
            "overwrite",
            "links",
            "images",
            "metadata_header",
            "js_render",
            "location",
        ] {
            assert!(
                crate::mcp::tools::argument_names()
                    .iter()
                    .any(|name| name == argument),
                "{argument}"
            );
            assert!(SKILL.contains(&format!("`{argument}`")), "{argument}");
        }
    }
}
