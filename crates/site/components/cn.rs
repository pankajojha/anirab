//! Class-name joiner used in place of upstream rust-ui's `tw_merge!`.
//!
//! Upstream resolves conflicting Tailwind utilities at runtime with the
//! `tw_merge` crate. Here the caller's `class` is appended last and callers
//! avoid passing conflicting utilities, which keeps the WASM bundle smaller.

/// Joins non-empty class lists with single spaces.
pub fn cn(parts: &[&str]) -> String {
    parts
        .iter()
        .flat_map(|p| p.split_whitespace())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::cn;

    #[test]
    fn joins_and_trims() {
        assert_eq!(cn(&["a  b", "", " c "]), "a b c");
        assert_eq!(cn(&[]), "");
    }
}
