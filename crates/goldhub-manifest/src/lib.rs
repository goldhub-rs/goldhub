//! Declarative package and configuration manifest schemas for GoldHub.

pub mod error;
pub mod kdl_graph;
pub mod package;

pub use error::ManifestError;
pub use kdl_graph::InputBindingsGraph;
pub use package::{
    CURRENT_SCHEMA_VERSION, EnvironmentSpec, GamePackageManifest, NetworkSpec, PackageMeta,
    RenderSpec,
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn test_valid_game_package_manifest_parsing() {
        let toml_str = r#"
[package]
id = "valve.cstrike"
name = "Counter-Strike"
version = "1.6.0"
schema = 1
description = "Tactical Counter-Terrorist simulation"
authors = ["Valve", "Minh Le", "Jess Cliffe"]

[environment]
base = "valve.hl"
mount_point = "cstrike"
priority = 200

[render]
fov = 90.0
gamma = 1.8
clear_color = [0.0, 0.0, 0.0, 1.0]

[network]
default_port = 27015
protocols = ["48", "goldhub-v1"]
"#;

        let manifest = GamePackageManifest::parse_str(toml_str).expect("parse valid toml");
        assert_eq!(manifest.package.id, "valve.cstrike");
        assert_eq!(manifest.package.name, "Counter-Strike");
        assert_eq!(manifest.environment.base.as_deref(), Some("valve.hl"));
        assert_eq!(manifest.environment.mount_point, PathBuf::from("cstrike"));
        assert_eq!(manifest.environment.priority, 200);
        assert_eq!(manifest.render.fov, 90.0);
        assert_eq!(manifest.network.default_port, 27015);
    }

    #[test]
    fn test_rejects_path_traversal() {
        let toml_str = r#"
[package]
id = "evil.mod"
name = "Malicious Mod"
version = "1.0.0"
schema = 1

[environment]
mount_point = "../../../windows/system32"
"#;

        let err = GamePackageManifest::parse_str(toml_str).unwrap_err();
        assert!(matches!(err, ManifestError::PathTraversal { .. }));
    }

    #[test]
    fn test_rejects_self_dependency_cycle() {
        let toml_str = r#"
[package]
id = "valve.cstrike"
name = "Counter-Strike"
version = "1.6.0"
schema = 1

[environment]
base = "valve.cstrike"
mount_point = "cstrike"
"#;

        let err = GamePackageManifest::parse_str(toml_str).unwrap_err();
        assert_eq!(
            err,
            ManifestError::CyclicDependency {
                id: "valve.cstrike".to_string()
            }
        );
    }

    #[test]
    fn test_rejects_unknown_fields() {
        let toml_str = r#"
[package]
id = "valve.cstrike"
name = "Counter-Strike"
version = "1.6.0"
schema = 1
unknown_junk_field = "hacked"

[environment]
mount_point = "cstrike"
"#;

        let err = GamePackageManifest::parse_str(toml_str).unwrap_err();
        assert!(matches!(err, ManifestError::TomlDeserialization(_)));
    }

    #[test]
    fn test_kdl_input_bindings_parsing() {
        let kdl_str = r#"
context "in_game" {
    action "move_forward" {
        trigger key="W"
        trigger key="Up"
    }
    action "fire" {
        trigger mouse="Left"
    }
}
"#;

        let graph = InputBindingsGraph::parse_str(kdl_str).expect("parse kdl");
        assert_eq!(graph.contexts.len(), 1);
        assert_eq!(graph.contexts[0].name, "in_game");
        assert_eq!(graph.contexts[0].actions.len(), 2);
        assert_eq!(graph.contexts[0].actions[0].action_name, "move_forward");
        assert_eq!(
            graph.contexts[0].actions[0].triggers,
            vec!["key:W", "key:Up"]
        );
    }

    #[test]
    fn test_workspace_valve_and_cstrike_manifests_are_valid() {
        let crate_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let manifests_dir = crate_dir.join("..").join("..").join("manifests");

        let valve_manifest = GamePackageManifest::from_file(&manifests_dir.join("valve/game.toml"))
            .expect("manifests/valve/game.toml should parse and validate");
        assert_eq!(valve_manifest.package.id, "valve.hl");
        assert_eq!(
            valve_manifest.environment.mount_point,
            PathBuf::from("valve")
        );
        assert!(valve_manifest.environment.base.is_none());

        let cs_manifest = GamePackageManifest::from_file(&manifests_dir.join("cstrike/game.toml"))
            .expect("manifests/cstrike/game.toml should parse and validate");
        assert_eq!(cs_manifest.package.id, "valve.cstrike");
        assert_eq!(cs_manifest.environment.base.as_deref(), Some("valve.hl"));
        assert_eq!(
            cs_manifest.environment.mount_point,
            PathBuf::from("cstrike")
        );
        assert!(cs_manifest.environment.priority > valve_manifest.environment.priority);

        let bindings = InputBindingsGraph::from_file(&manifests_dir.join("cstrike/bindings.kdl"))
            .expect("manifests/cstrike/bindings.kdl should parse and validate");
        assert_eq!(bindings.action_for_trigger("key:M"), Some("chooseteam"));
        assert_eq!(bindings.action_for_trigger("key:B"), Some("buy"));
        assert_eq!(bindings.action_for_trigger("key:Tab"), Some("+showscores"));
        assert_eq!(bindings.action_for_trigger("key:E"), Some("+use"));
        assert_eq!(
            bindings.action_for_trigger("key:Backquote"),
            Some("toggleconsole")
        );
        assert_eq!(
            bindings.action_for_trigger("key:Escape"),
            Some("cancelselect")
        );
        assert_eq!(bindings.action_for_trigger("key:1"), Some("slot1"));
        assert_eq!(bindings.action_for_trigger("key:0"), Some("slot10"));
        assert_eq!(bindings.action_for_trigger("mouse:Left"), Some("+attack"));
        assert_eq!(bindings.action_for_trigger("mouse:Right"), Some("+attack2"));
        assert_eq!(bindings.action_for_trigger("key:R"), Some("+reload"));
        assert_eq!(bindings.action_for_trigger("key:G"), Some("drop"));
        assert!(
            bindings.triggers_for_action("noclip").is_empty(),
            "noclip must not be bound in canonical CS 1.6 bindings"
        );
    }

    #[test]
    fn test_rejects_duplicate_kdl_context_and_action() {
        let dup_ctx = r#"
context "in_game" {
    action "a" {
        trigger key="A"
    }
}
context "in_game" {
    action "b" {
        trigger key="B"
    }
}
"#;
        assert!(matches!(
            InputBindingsGraph::parse_str(dup_ctx),
            Err(ManifestError::DuplicateIdentifier {
                scope: "bindings.context",
                ..
            })
        ));

        let dup_action = r#"
context "in_game" {
    action "buy" {
        trigger key="B"
    }
    action "buy" {
        trigger key="O"
    }
}
"#;
        assert!(matches!(
            InputBindingsGraph::parse_str(dup_action),
            Err(ManifestError::DuplicateIdentifier {
                scope: "bindings.action",
                ..
            })
        ));
    }

    #[test]
    fn test_rejects_unexpected_kdl_top_level_and_invalid_triggers() {
        let bad_top = r#"unknown_node "foo""#;
        assert!(matches!(
            InputBindingsGraph::parse_str(bad_top),
            Err(ManifestError::KdlParse(_))
        ));

        let both_triggers = r#"
context "in_game" {
    action "+attack" { trigger key="F" mouse="Left" }
}
"#;
        assert!(matches!(
            InputBindingsGraph::parse_str(both_triggers),
            Err(ManifestError::KdlParse(_))
        ));
    }

    #[test]
    fn test_rejects_invalid_fov_gamma_and_schema_version() {
        let bad_fov = r#"
[package]
id = "valve.cstrike"
name = "Counter-Strike"
version = "1.6.0"
schema = 1
[environment]
mount_point = "cstrike"
[render]
fov = 200.0
"#;
        assert!(matches!(
            GamePackageManifest::parse_str(bad_fov),
            Err(ManifestError::FloatOutOfRange {
                field: "render.fov",
                ..
            })
        ));

        let bad_schema = r#"
[package]
id = "valve.cstrike"
name = "Counter-Strike"
version = "1.6.0"
schema = 99
[environment]
mount_point = "cstrike"
"#;
        assert!(matches!(
            GamePackageManifest::parse_str(bad_schema),
            Err(ManifestError::UnsupportedSchemaVersion { found: 99, .. })
        ));
    }
}
