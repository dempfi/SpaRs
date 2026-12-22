use super::*;

fn config() -> TokenizerConfig {
    serde_json::from_value(serde_json::json!({
        "prefix": "^\\(",
        "suffix": "\\)$",
        "infix": "-",
        "url": "^https?://",
        "regex_dialect": "fancy-regex",
        "rules": {"(hi)": [{"ORTH": "(hi)"}]},
    }))
    .unwrap()
}

fn patterns() -> HashMap<String, Vec<Vec<String>>> {
    HashMap::from([("(".into(), vec![vec!["(".into(), "hi".into(), ")".into()]])])
}

fn cached(patterns: HashMap<String, Vec<Vec<String>>>) -> TokenizerConfig {
    let mut config = config();
    config.cache = Some(TokenizerCache {
        source_sha256: config.cache_source(),
        patterns,
    });
    config
}

#[test]
fn a_cache_holds_the_built_patterns_and_replaces_building_them() {
    let built = Tokenizer::new(&mut config()).unwrap();
    assert_eq!(built.cache(&config()).patterns, patterns());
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
    let changes: [fn(&mut TokenizerConfig); 5] = [
        |config| config.prefix.push('x'),
        |config| config.suffix.push('x'),
        |config| config.infix.push('x'),
        |config| config.url.push('x'),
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
