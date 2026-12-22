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
    assert!(Tokenizer::new(&mut config(serde_json::json!({"hello": [[]]}))).is_err());
    assert!(Tokenizer::new(&mut config(serde_json::json!({"(": [["(", "hi", ")"]]}))).is_ok());
}

#[test]
fn cached_patterns_replace_the_built_ones() {
    let built = Tokenizer::new(&mut config(serde_json::Value::Null)).unwrap();
    let pattern = HashMap::from([("(".into(), vec![vec!["(".into(), "hi".into(), ")".into()]])]);
    assert_eq!(built.matcher_patterns, pattern);
    let empty = Tokenizer::new(&mut config(serde_json::json!({}))).unwrap();
    assert!(empty.matcher_patterns.is_empty());
}

fn words(token_match: Option<&str>, text: &str) -> Vec<String> {
    let mut config = config(serde_json::Value::Null);
    config.token_match = token_match.map(str::to_owned);
    let tokenizer = Tokenizer::new(&mut config).unwrap();
    let spans = tokenizer.split_whitespace(text, true).unwrap();
    spans
        .into_iter()
        .map(|(a, b, _)| text[a..b].to_owned())
        .collect()
}

#[test]
fn a_token_match_keeps_its_text_whole() {
    let compound = Some(r"^after-[a-z)]+$");
    assert_eq!(words(None, "after-hours"), ["after", "-", "hours"]);
    assert_eq!(words(compound, "after-hours"), ["after-hours"]);
    assert_eq!(words(compound, "long-hours"), ["long", "-", "hours"]);
}

#[test]
fn a_token_match_is_tried_before_each_round_of_affixes() {
    let compound = Some(r"^after-[a-z)]+$");
    assert_eq!(words(compound, "after-hours)"), ["after-hours)"]);
    assert_eq!(words(compound, "(after-hours)"), ["(", "after-hours", ")"]);
}

#[test]
fn a_token_match_starts_where_the_text_starts() {
    assert_eq!(words(Some("b-c"), "a-b-c"), ["a", "-", "b", "-", "c"]);
}

#[test]
fn a_special_case_wins_over_a_token_match() {
    let mut config = config(serde_json::Value::Null);
    config.token_match = Some(r"^\(hi\)$".into());
    config.rules = serde_json::from_value(serde_json::json!({
        "(hi)": [{"ORTH": "(h"}, {"ORTH": "i)"}]
    }))
    .unwrap();
    let tokenizer = Tokenizer::new(&mut config).unwrap();
    let spans = tokenizer.split_whitespace("(hi)", true).unwrap();
    assert_eq!(spans.len(), 2);
}

#[test]
fn cached_patterns_move_into_the_tokenizer() {
    let mut cached = config(serde_json::json!({"(": [["(", "hi", ")"]]}));
    let tokenizer = Tokenizer::new(&mut cached).unwrap();
    assert!(cached.matcher_patterns.is_none());
    assert_eq!(tokenizer.matcher_patterns.len(), 1);
}
