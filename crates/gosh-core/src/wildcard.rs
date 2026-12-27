//! Whole-string wildcard matching with Godot `String.match` semantics:
//! `*` matches any sequence (including empty), `?` matches exactly one
//! character, everything else matches literally. Case-sensitive.
//! Used for ZIP exclude patterns, which are matched against entry names.

pub fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    // Classic two-pointer match with star backtracking.
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star, mut mark) = (usize::MAX, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = pi;
            mark = ti;
            pi += 1;
        } else if star != usize::MAX {
            pi = star + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// True when `name` matches any of the exclude patterns.
pub fn is_excluded(name: &str, patterns: &[String]) -> bool {
    patterns.iter().any(|p| wildcard_match(p, name))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::{is_excluded, wildcard_match};

    #[test]
    fn literal_and_stars() {
        assert!(wildcard_match("node_modules", "node_modules"));
        assert!(!wildcard_match("node_modules", "node_module"));
        assert!(wildcard_match("*.tmp", "skip.tmp"));
        assert!(wildcard_match("*.tmp", ".tmp"));
        assert!(!wildcard_match("*.tmp", "skip.tmpx"));
        assert!(wildcard_match("*", "anything at all"));
        assert!(wildcard_match("*", ""));
        assert!(wildcard_match("", ""));
        assert!(!wildcard_match("", "x"));
        assert!(wildcard_match("a*c*e", "abcde"));
        assert!(!wildcard_match("a*c*e", "abde"));
        assert!(wildcard_match("**", "x"));
        assert!(wildcard_match(".git", ".git"));
        assert!(!wildcard_match(".git", ".gitignore"));
    }

    #[test]
    fn question_mark_and_case() {
        assert!(wildcard_match("a?c", "abc"));
        assert!(!wildcard_match("a?c", "ac"));
        assert!(!wildcard_match("*.TMP", "skip.tmp"));
        assert!(wildcard_match("Thumbs.db", "Thumbs.db"));
    }

    #[test]
    fn exclude_list() {
        let patterns = vec!["node_modules".to_string(), "*.tmp".to_string()];
        assert!(is_excluded("node_modules", &patterns));
        assert!(is_excluded("a.tmp", &patterns));
        assert!(!is_excluded("main.rs", &patterns));
        assert!(!is_excluded("main.rs", &[]));
    }
}
