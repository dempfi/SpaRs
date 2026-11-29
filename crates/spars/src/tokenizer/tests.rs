use super::*;

fn config(matcher_patterns: serde_json::Value) -> TokenizerConfig {
    serde_json::from_value(serde_json::json!({
        "prefix": "^\\(",
        "suffix": "\\)$",
        "infix": "-",
        "url": "^https?://",
        "regex_dialect": "fancy-regex",
        "rules": {"(hi)": [{"ORTH": "(hi)"}]},
        "matcher_patterns": matcher_patterns,
    }))
    .unwrap()
}

#[test]
fn cached_patterns_with_an_empty_pattern_are_rejected() {
    assert!(Tokenizer::new(&config(serde_json::json!({"hello": [[]]}))).is_err());
    assert!(Tokenizer::new(&config(serde_json::json!({"(": [["(", "hi", ")"]]}))).is_ok());
}

#[test]
fn cached_patterns_replace_the_built_ones() {
    let built = Tokenizer::new(&config(serde_json::Value::Null)).unwrap();
    assert_eq!(
        built.matcher_patterns,
        HashMap::from([("(".into(), vec![vec!["(".into(), "hi".into(), ")".into()]])])
    );
    let cached = Tokenizer::new(&config(serde_json::json!({}))).unwrap();
    assert!(cached.matcher_patterns.is_empty());
}
