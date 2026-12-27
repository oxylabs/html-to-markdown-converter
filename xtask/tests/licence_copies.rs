//! Language packages carry copies of the license files and the third-party notices; the copies
//! must stay identical to the originals.

#[cfg(test)]
mod licence_copies {
    use std::fs;
    use std::path::Path;

    #[test]
    fn package_licences_match_the_repository_licences() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        for package in ["bindings/python", "bindings/node"] {
            for name in ["LICENSE-MIT", "LICENSE-APACHE", "THIRD-PARTY-NOTICES.md"] {
                let original = fs::read(root.join(name)).unwrap_or_default();
                let copy = fs::read(root.join(package).join(name)).unwrap_or_default();
                assert!(!original.is_empty(), "{name} is missing");
                assert!(original == copy, "{package}/{name} differs from {name}");
            }
        }
    }

    #[test]
    fn the_notice_copies_match_the_repository_notice() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let original = fs::read(root.join("NOTICE")).unwrap_or_default();
        assert!(!original.is_empty(), "NOTICE is missing");
        for package in ["crates/core", "bindings/python", "bindings/node"] {
            let copy = fs::read(root.join(package).join("NOTICE")).unwrap_or_default();
            assert!(original == copy, "{package}/NOTICE differs from NOTICE");
        }
    }
}
