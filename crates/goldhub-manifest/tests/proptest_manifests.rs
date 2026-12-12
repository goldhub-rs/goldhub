//! Property-based fuzzing and chaos tests for `goldhub-manifest` TOML/KDL parsers.

use goldhub_manifest::{GamePackageManifest, InputBindingsGraph, ManifestError};
use proptest::prelude::*;

proptest! {
    #[test]
    fn fuzz_arbitrary_toml_never_panics(raw in ".*") {
        let _ = GamePackageManifest::parse_str(&raw);
    }

    #[test]
    fn fuzz_arbitrary_kdl_never_panics(raw in ".*") {
        let _ = InputBindingsGraph::parse_str(&raw);
    }

    #[test]
    fn fuzz_rejects_path_traversal_mount_points(
        prefix in prop::sample::select(vec![
            "../",
            "..\\",
            "/",
            "\\",
            "C:\\",
            "D:/",
            "a/../../",
        ]),
        suffix in "[a-zA-Z0-9_]{1,16}",
    ) {
        let mount = format!("{prefix}{suffix}").replace('\\', "\\\\");
        let toml_str = format!(
            r#"
[package]
id = "fuzz.mod"
name = "Fuzz Mod"
version = "1.0.0"
schema = 1

[environment]
mount_point = "{mount}"
"#
        );
        let err = GamePackageManifest::parse_str(&toml_str).unwrap_err();
        let is_traversal = matches!(err, ManifestError::PathTraversal { .. });
        prop_assert!(is_traversal);
    }

    #[test]
    fn fuzz_rejects_non_finite_or_out_of_range_render_floats(
        bad_float in prop::sample::select(vec!["nan", "inf", "-inf", "-1.0", "9999.0"]),
    ) {
        let toml_fov = format!(
            r#"
[package]
id = "fuzz.mod"
name = "Fuzz Mod"
version = "1.0.0"
schema = 1

[environment]
mount_point = "cstrike"

[render]
fov = {bad_float}
"#
        );
        prop_assert!(GamePackageManifest::parse_str(&toml_fov).is_err());

        let toml_gamma = format!(
            r#"
[package]
id = "fuzz.mod"
name = "Fuzz Mod"
version = "1.0.0"
schema = 1

[environment]
mount_point = "cstrike"

[render]
gamma = {bad_float}
"#
        );
        prop_assert!(GamePackageManifest::parse_str(&toml_gamma).is_err());
    }
}
