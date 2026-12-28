use super::config::Ai;

/// Returns whether a selection is eligible for an automatic rewrite action.
///
/// The assistant must be enabled and consented to, automatic rewrites must be
/// enabled, and the selection must meet the configured character minimum.
pub fn allows_automatic_rewrite(ai: &Ai, selection: &str) -> bool {
    ai.on()
        && ai.rewrite_enabled
        && selection.chars().take(ai.rewrite_min_length).count() >= ai.rewrite_min_length
        && !selection.trim().is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enabled_ai() -> Ai {
        Ai { enabled: true, consent: true, rewrite_enabled: true, ..Ai::default() }
    }

    #[test]
    fn automatic_rewrite_requires_the_assistant_and_rewrite_gates() {
        let mut ai = enabled_ai();
        assert!(allows_automatic_rewrite(&ai, "x"));

        ai.enabled = false;
        assert!(!allows_automatic_rewrite(&ai, "x"));
        ai.enabled = true;
        ai.consent = false;
        assert!(!allows_automatic_rewrite(&ai, "x"));
        ai.consent = true;
        ai.rewrite_enabled = false;
        assert!(!allows_automatic_rewrite(&ai, "x"));
    }

    #[test]
    fn automatic_rewrite_counts_unicode_characters() {
        let ai = Ai { rewrite_min_length: 2, ..enabled_ai() };
        assert!(!allows_automatic_rewrite(&ai, "猫"));
        assert!(allows_automatic_rewrite(&ai, "猫狗"));
    }

    #[test]
    fn automatic_rewrite_never_accepts_an_empty_selection() {
        let ai = Ai { rewrite_min_length: 0, ..enabled_ai() };
        assert!(!allows_automatic_rewrite(&ai, ""));
    }
}
