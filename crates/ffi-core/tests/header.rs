//! `include/htm.h`, written by hand, matches the exported functions and the status constants of
//! the Rust source, and the PHP package's own declarations match it.
// Miri cannot run these tests: they read files.
#![cfg(not(miri))]

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::Path;

    /// A function: its return type and its parameters (name, type), in C.
    type Signature = (String, Vec<(String, String)>);

    fn read(path: &str) -> String {
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap()
    }

    /// The C type of a Rust type of the interface (in [`words`]); any other type fails.
    fn c_type(rust: &str) -> &'static str {
        match rust {
            "* const u8" => "const uint8_t *",
            "usize" => "size_t",
            "* mut usize" => "size_t *",
            "i32" => "int32_t",
            "u32" => "uint32_t",
            "u64" => "uint64_t",
            "* mut HtmResult" => "htm_result *",
            "* const HtmResult" => "const htm_result *",
            "HtmStr" => "htm_str",
            "* const HtmStr" => "const htm_str *",
            "* const HtmProperty" => "const htm_property *",
            "* const HtmReason" => "const htm_reason *",
            "* const HtmWarning" => "const htm_warning *",
            "* const HtmView" => "const htm_view *",
            "()" => "void",
            other => panic!("the interface uses a type with no C mapping: {other}"),
        }
    }

    /// The C struct name of a Rust `#[repr(C)]` struct of the interface.
    fn c_struct_name(rust: &str) -> &'static str {
        match rust {
            "HtmStr" => "htm_str",
            "HtmProperty" => "htm_property",
            "HtmReason" => "htm_reason",
            "HtmWarning" => "htm_warning",
            "HtmView" => "htm_view",
            other => panic!("the interface defines a #[repr(C)] struct with no C mapping: {other}"),
        }
    }

    /// Splits a flattened C header into top-level `;`-terminated declarations without splitting
    /// inside `{ ... }` struct or enum bodies.
    fn top_level_declarations(flat: &str) -> Vec<String> {
        let mut decls = Vec::new();
        let mut depth = 0usize;
        let mut current = String::new();
        for ch in flat.chars() {
            match ch {
                '{' => {
                    depth += 1;
                    current.push(ch);
                }
                '}' => {
                    depth = depth.checked_sub(1).expect("unbalanced braces in header");
                    current.push(ch);
                }
                ';' if depth == 0 => {
                    let decl = words(&current);
                    current.clear();
                    if !decl.is_empty() {
                        decls.push(decl);
                    }
                }
                _ => current.push(ch),
            }
        }
        assert_eq!(depth, 0, "unclosed brace in header");
        decls
    }

    /// The `#[repr(C)]` structs of the Rust source: C name -> ordered `(field_name, c_type)`.
    fn rust_structs() -> BTreeMap<String, Vec<(String, String)>> {
        let mut structs = BTreeMap::new();
        for entry in std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("src")).unwrap() {
            let source = std::fs::read_to_string(entry.unwrap().path()).unwrap();
            let stripped: String = source
                .lines()
                .map(|line| line.split_once("//").map_or(line, |(code, _)| code))
                .collect::<Vec<_>>()
                .join("\n");
            for item in stripped.split("#[repr(C)]").skip(1) {
                let (_, after_struct) = item.split_once("pub struct ").unwrap_or_else(|| {
                    panic!("expected `pub struct` after #[repr(C)]: {item:.80}")
                });
                let (name, rest) = after_struct.split_once('{').unwrap();
                let (body, _) = rest.split_once('}').unwrap();
                let fields: Vec<(String, String)> = body
                    .split(',')
                    .map(str::trim)
                    .filter(|field| !field.is_empty())
                    .map(|field| {
                        let field = field
                            .strip_prefix("pub ")
                            .unwrap_or_else(|| panic!("struct field must be pub: {field}"));
                        let (fname, ftype) = field.split_once(':').unwrap();
                        (fname.trim().to_owned(), c_type(&words(ftype)).to_owned())
                    })
                    .collect();
                assert!(
                    structs
                        .insert(c_struct_name(name.trim()).to_owned(), fields)
                        .is_none()
                );
            }
        }
        structs
    }

    /// The defined `typedef struct htm_* { ... } htm_*;` types in the header.
    fn header_structs(flat: &str) -> BTreeMap<String, Vec<(String, String)>> {
        let mut structs = BTreeMap::new();
        for decl in top_level_declarations(flat) {
            let Some(rest) = decl.strip_prefix("typedef struct ") else {
                continue;
            };
            let Some((tag, body_and_alias)) = rest.split_once('{') else {
                continue;
            };
            let (body, alias) = body_and_alias.split_once('}').unwrap();
            let tag = tag.trim();
            let alias = alias.trim();
            assert_eq!(tag, alias, "struct tag and typedef alias must match");
            let fields: Vec<(String, String)> = body
                .split(';')
                .map(words)
                .filter(|field| !field.is_empty())
                .map(|field| {
                    let (c, name) = field.rsplit_once(' ').unwrap();
                    (name.to_owned(), c.to_owned())
                })
                .collect();
            assert!(structs.insert(alias.to_owned(), fields).is_none());
        }
        structs
    }

    /// Single spaces, with `*` a word of its own.
    fn words(text: &str) -> String {
        text.replace('*', " * ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// The exported functions of the thin C library (`crates/ffi/src`). Also asserts
    /// `crates/ffi-core/src` defines no `#[unsafe(no_mangle)]` symbols so `htmjni` does not
    /// re-export C symbols.
    fn rust_functions() -> BTreeMap<String, Signature> {
        for entry in std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("src")).unwrap() {
            let path = entry.unwrap().path();
            let source = std::fs::read_to_string(&path).unwrap();
            let code: String = source
                .lines()
                .map(|line| line.split_once("//").map_or(line, |(code, _)| code))
                .collect::<Vec<_>>()
                .join("\n");
            assert!(
                !code.contains("#[unsafe(no_mangle)]"),
                "{} must not define #[unsafe(no_mangle)] symbols",
                path.display()
            );
        }
        let mut functions = BTreeMap::new();
        for entry in
            std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../ffi/src")).unwrap()
        {
            let source = std::fs::read_to_string(entry.unwrap().path()).unwrap();
            for item in source.split("#[unsafe(no_mangle)]").skip(1) {
                let item = words(item);
                let rest = item
                    .strip_prefix("pub extern \"C\" fn ")
                    .or_else(|| item.strip_prefix("pub unsafe extern \"C\" fn "))
                    .unwrap_or_else(|| panic!("not a `pub extern \"C\" fn`: {item:.80}"));
                let (name, rest) = rest.split_once('(').unwrap();
                let (params, rest) = rest.split_once(')').unwrap();
                let returns = match rest.split_once('{').unwrap().0.trim() {
                    "" => "()",
                    arrow => arrow.strip_prefix("-> ").unwrap(),
                };
                let params = params
                    .split(',')
                    .map(str::trim)
                    .filter(|param| !param.is_empty())
                    .map(|param| {
                        let (name, rust) = param.split_once(':').unwrap();
                        (name.trim().to_owned(), c_type(&words(rust)).to_owned())
                    })
                    .collect();
                let signature = (c_type(&words(returns)).to_owned(), params);
                assert!(
                    functions
                        .insert(name.trim().to_owned(), signature)
                        .is_none()
                );
            }
        }
        functions
    }

    /// The header without preprocessor lines, comments and the C++ `extern "C"` wrapper.
    fn flattened(header: &str) -> String {
        let mut text = String::new();
        let mut rest = header;
        while let Some((before, after)) = rest.split_once("/*") {
            text.push_str(before);
            rest = after.split_once("*/").unwrap().1;
        }
        text.push_str(rest);
        text.lines()
            .filter(|line| !line.trim_start().starts_with('#'))
            .filter(|line| !matches!(line.trim(), "extern \"C\" {" | "}"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn header_functions(flat: &str) -> BTreeMap<String, Signature> {
        let mut functions = BTreeMap::new();
        for declaration in top_level_declarations(flat) {
            if declaration.is_empty() || declaration.starts_with("typedef ") {
                continue;
            }
            let (head, params) = declaration
                .strip_suffix(')')
                .and_then(|text| text.split_once('('))
                .unwrap_or_else(|| panic!("neither a typedef nor a prototype: {declaration}"));
            let (returns, name) = head.rsplit_once(' ').unwrap();
            let params = if params == "void" {
                Vec::new()
            } else {
                params
                    .split(',')
                    .map(|param| {
                        let (c, name) = param.trim().rsplit_once(' ').unwrap();
                        (name.to_owned(), c.to_owned())
                    })
                    .collect()
            };
            let signature = (returns.to_owned(), params);
            assert!(functions.insert(name.to_owned(), signature).is_none());
        }
        functions
    }

    #[test]
    fn the_header_declares_exactly_the_exported_functions() {
        let rust = rust_functions();
        let header = header_functions(&flattened(&read("../ffi/include/htm.h")));
        assert_eq!(rust.len(), 11, "{:?}", rust.keys());
        assert!(rust.keys().all(|name| name.starts_with("htm_")));
        assert_eq!(header, rust);
    }

    #[test]
    fn the_header_declares_exactly_the_view_structs() {
        let rust = rust_structs();
        let header = header_structs(&flattened(&read("../ffi/include/htm.h")));
        assert_eq!(rust.len(), 5, "{:?}", rust.keys());
        assert_eq!(header, rust);
    }

    #[test]
    fn the_status_values_are_the_rust_constants() {
        let flat = flattened(&read("../ffi/include/htm.h"));
        let body = flat
            .split_once("typedef enum htm_status {")
            .and_then(|(_, rest)| rest.split_once("} htm_status;"))
            .unwrap()
            .0;
        let header: BTreeMap<String, String> = body
            .split(',')
            .map(|pair| {
                let (name, value) = pair.split_once('=').unwrap();
                (name.trim().to_owned(), value.trim().to_owned())
            })
            .collect();
        let rust: BTreeMap<String, String> = read("src/lib.rs")
            .lines()
            .filter_map(|line| line.strip_prefix("pub const "))
            .filter_map(|line| line.split_once(": i32 = "))
            .map(|(name, value)| (name.to_owned(), value.trim_end_matches(';').to_owned()))
            .collect();
        assert_eq!(header.len(), 12);
        assert_eq!(header, rust);
    }

    /// PHP's `FFI::cdef` reads `bindings/php/resources/htm.h`: typedefs and prototypes only,
    /// the functions of `include/htm.h`, with `const char *` for input pointers so that PHP
    /// strings pass without a copy.
    #[test]
    fn the_php_package_declares_the_same_functions() {
        let php = read("../../bindings/php/resources/htm.h");
        let php = flattened(&php);
        assert!(!php.contains('#') && !php.contains("//") && !php.contains("extern"));
        let mut php = header_functions(&php);
        for (_, params) in php.values_mut() {
            for (_, c) in params.iter_mut().filter(|(_, c)| c == "const char *") {
                *c = "const uint8_t *".to_owned();
            }
        }
        assert_eq!(
            php,
            header_functions(&flattened(&read("../ffi/include/htm.h")))
        );
    }
}
