//! Options read from JSON, as every language passes them: `null` leaves an option at its
//! default, as an absent option does.

use html_to_markdown_converter::{Mode, Options};

#[test]
fn null_leaves_every_option_at_its_default() {
    let text = r#"{"mode": null, "url": null, "charset": null, "http_status": null,
        "max_input_bytes": null, "max_depth": null, "links": null, "images": null,
        "metadata_header": null, "max_tokens": null}"#;
    let options: Options = serde_json::from_str(text).unwrap();
    assert_eq!(options, Options::new());
}

#[test]
fn set_values_are_read_and_unknown_names_refused() {
    let options: Options = serde_json::from_str(r#"{"mode": "full", "max_depth": 9}"#).unwrap();
    assert_eq!(
        options,
        Options::new().with_mode(Mode::Full).with_max_depth(9)
    );
    assert!(serde_json::from_str::<Options>(r#"{"maxTokens": 5}"#).is_err());
}
