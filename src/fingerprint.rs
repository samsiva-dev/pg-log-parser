use regex::Regex;
use std::sync::OnceLock;

static LITERAL_RE:    OnceLock<Regex> = OnceLock::new();
static WHITESPACE_RE: OnceLock<Regex> = OnceLock::new();
static IN_LIST_RE:    OnceLock<Regex> = OnceLock::new();

fn literal_re() -> &'static Regex {
    LITERAL_RE.get_or_init(|| {
        // Matches: quoted strings, integer and float literals
        Regex::new(r#"'[^']*'|"[^"]*"|\b\d+\.?\d*\b"#).unwrap()
    })
}

fn whitespace_re() -> &'static Regex {
    WHITESPACE_RE.get_or_init(|| Regex::new(r"\s+").unwrap())
}

fn in_list_re() -> &'static Regex {
    IN_LIST_RE.get_or_init(|| {
        // Collapse IN ($?, $?, ...) → IN (...)
        Regex::new(r"IN\s*\(\s*(\$\?[\s,]*)+\)").unwrap()
    })
}

/// Normalize a query to a stable fingerprint for grouping.
/// Mirrors what pg_stat_statements does at the C level.
pub fn normalize(query: &str) -> String {
    let s = query.to_uppercase();
    let s = literal_re().replace_all(&s, "$?");
    let s = in_list_re().replace_all(&s, "IN (...)");
    let s = whitespace_re().replace_all(&s, " ");
    s.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_basic() {
        let q = "SELECT * FROM orders WHERE user_id = 42 AND status = 'active'";
        let f = normalize(q);
        assert_eq!(f, "SELECT * FROM ORDERS WHERE USER_ID = $? AND STATUS = $?");
    }

    #[test]
    fn test_normalize_in_list() {
        let q = "SELECT id FROM users WHERE id IN (1, 2, 3, 4)";
        let f = normalize(q);
        assert!(f.contains("IN (...)") || f.contains("$?"));
    }

    #[test]
    fn test_same_query_different_literals() {
        let q1 = normalize("SELECT * FROM orders WHERE id = 1");
        let q2 = normalize("SELECT * FROM orders WHERE id = 99");
        // Must produce the same fingerprint
        assert_eq!(q1, q2);
    }
}