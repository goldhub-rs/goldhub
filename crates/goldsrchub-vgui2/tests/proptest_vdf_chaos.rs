//! Property-based fuzzing and recursion-depth chaos tests for `goldsrchub-vgui2` VDF parser.

use std::fmt::Write as _;

use goldsrchub_vgui2::vdf::{
    MAX_VDF_DEPTH, VdfParseError, decode_vdf_bytes, parse_vdf, try_parse_vdf,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn fuzz_arbitrary_vdf_never_panics(raw in ".*") {
        let _ = try_parse_vdf(&raw);
        let _ = parse_vdf(&raw);
    }

    #[test]
    fn fuzz_arbitrary_vdf_bytes_never_panics(bytes in prop::collection::vec(any::<u8>(), 0..512)) {
        let decoded = decode_vdf_bytes(&bytes);
        let _ = try_parse_vdf(&decoded);
    }

    #[test]
    fn chaos_deep_brace_nesting_returns_explicit_depth_error(
        extra_depth in 1usize..=128usize,
    ) {
        let depth = MAX_VDF_DEPTH + extra_depth;
        let mut payload = String::with_capacity(depth * 4 + 16);
        for i in 0..depth {
            write!(payload, "k{i} {{ ").expect("write to String");
        }
        for _ in 0..depth {
            payload.push_str("} ");
        }

        let err = try_parse_vdf(&payload).unwrap_err();
        prop_assert_eq!(err, VdfParseError::MaxDepthExceeded { max_depth: MAX_VDF_DEPTH });

        // Safe wrapper must not panic or overflow stack
        let fallback = parse_vdf(&payload);
        prop_assert!(fallback.is_empty());
    }
}

#[test]
fn valid_vdf_at_exact_max_depth_succeeds() {
    let mut payload = String::new();
    for i in 0..MAX_VDF_DEPTH {
        write!(payload, "k{i} {{ ").expect("write to String");
    }
    payload.push_str("\"leaf\" \"ok\" ");
    for _ in 0..MAX_VDF_DEPTH {
        payload.push_str("} ");
    }

    let nodes = try_parse_vdf(&payload).expect("exact MAX_VDF_DEPTH must succeed");
    assert_eq!(nodes.len(), 1);
}
