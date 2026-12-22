use super::*;

fn config(token_match: Option<&str>) -> TokenizerConfig {
    serde_json::from_value(serde_json::json!({
        "prefix": "^\\(",
        "suffix": "\\)$",
        "infix": "-",
        "url": "^https?://",
        "token_match": token_match,
        "regex_dialect": "fancy-regex",
        "rules": {"(hi)": [{"ORTH": "(h"}, {"ORTH": "i)"}]},
    }))
    .unwrap()
}

fn patterns() -> HashMap<String, Vec<Vec<String>>> {
    HashMap::from([("(".into(), vec![vec!["(".into(), "hi".into(), ")".into()]])])
}

fn cached(patterns: HashMap<String, Vec<Vec<String>>>) -> TokenizerConfig {
    let mut config = config(None);
    config.cache = Some(TokenizerCache {
        source_sha256: config.cache_source(),
        patterns,
    });
    config
}

#[test]
fn a_cache_holds_the_built_patterns_and_replaces_building_them() {
    let built = Tokenizer::new(&mut config(None)).unwrap();
    assert_eq!(built.cache(&config(None)).patterns, patterns());
    let empty = Tokenizer::new(&mut cached(HashMap::new())).unwrap();
    assert!(empty.matcher_patterns.is_empty());
}

#[test]
fn a_cache_with_an_empty_pattern_is_rejected() {
    let empty = HashMap::from([("hello".into(), vec![vec![]])]);
    assert!(Tokenizer::new(&mut cached(empty)).is_err());
    assert!(Tokenizer::new(&mut cached(patterns())).is_ok());
}

#[test]
fn a_cache_built_from_other_settings_is_rejected() {
    let changes: [fn(&mut TokenizerConfig); 6] = [
        |config| config.prefix.push('x'),
        |config| config.suffix.push('x'),
        |config| config.infix.push('x'),
        |config| config.url.push('x'),
        |config| config.token_match = Some("x".into()),
        |config| {
            config.rules.insert("(bye)".into(), vec![]);
        },
    ];
    for change in changes {
        let mut config = cached(patterns());
        change(&mut config);
        assert!(Tokenizer::new(&mut config).is_err());
    }
}

#[test]
fn a_cache_moves_into_the_tokenizer() {
    let mut config = cached(patterns());
    let tokenizer = Tokenizer::new(&mut config).unwrap();
    assert!(config.cache.is_none());
    assert_eq!(tokenizer.matcher_patterns, patterns());
}

fn words(token_match: Option<&str>, text: &str) -> Vec<String> {
    let tokenizer = Tokenizer::new(&mut config(token_match)).unwrap();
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
    assert_eq!(words(Some(r"^\(hi\)$"), "(hi)"), ["(h", "i)"]);
}

#[test]
fn an_invalid_token_match_is_rejected() {
    assert!(Tokenizer::new(&mut config(Some("("))).is_err());
}
