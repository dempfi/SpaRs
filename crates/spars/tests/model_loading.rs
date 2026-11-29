use serde_json::{json, Value};
use spars::Model;
use std::{collections::HashMap, fs, path::PathBuf};

struct Export(PathBuf);
impl Export {
    fn from_manifest(manifest: &Value) -> Self {
        let path = PathBuf::from(format!(
            "../../target/model-loading-{}-{}",
            std::process::id(),
            ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        fs::write(
            path.join("manifest.json"),
            serde_json::to_vec(manifest).unwrap(),
        )
        .unwrap();
        fs::hard_link(
            "../../assets/en_core_web_md-3.8.0/weights.safetensors",
            path.join("weights.safetensors"),
        )
        .unwrap();
        Self(path)
    }
}
static ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
#[derive(serde::Deserialize)]
struct ReorderedFixture {
    reordered_model: String,
    reordered_pipeline: Vec<String>,
    reordered: Vec<ReorderedCase>,
}
#[derive(serde::Deserialize)]
struct ReorderedCase {
    text: String,
    tokens: Vec<spars::Token>,
    entities: Vec<spars::Span>,
    sentences: Vec<spars::Span>,
    noun_chunks: Vec<spars::Span>,
}
impl Drop for Export {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn manifest() -> Value {
    let mut value: Value = serde_json::from_slice(
        &fs::read("../../assets/en_core_web_md-3.8.0/manifest.json").unwrap(),
    )
    .unwrap();
    value["format_version"] = json!(2);
    value["model"] = json!("independent_model_identity");
    value["model_version"] = json!("1.0.0");
    value["capabilities"] = json!({
        "language": "en", "tok2vec": "spacy.Tok2Vec.v2",
        "embed": "spacy.MultiHashEmbed.v2", "encode": "spacy.MaxoutWindowEncoder.v2",
        "tagger": "spacy.Tagger.v2", "transition": "spacy.TransitionBasedParser.v2",
        "lemmatizer": "en-rule-v1"
    });
    value
}

const OFFICIAL: &str = "../../assets/en_core_web_md-3.8.0";
const TEXTS: [&str; 4] = [
    "",
    "Alice visited London.",
    "Wait—didn't we meet yesterday?",
    "  I'm (re-)reading e-mails at 3:30p.m.\n\tdon't  you?  ",
];

fn official_manifest() -> Value {
    serde_json::from_slice(&fs::read(format!("{OFFICIAL}/manifest.json")).unwrap()).unwrap()
}

fn weights() -> Vec<u8> {
    fs::read(format!("{OFFICIAL}/weights.safetensors")).unwrap()
}

fn parts(manifest: &mut Value) -> (HashMap<String, Vec<f32>>, Vec<u64>, Vec<u32>) {
    let bytes = weights();
    let st = safetensors::SafeTensors::deserialize(&bytes).unwrap();
    let tensors = st
        .tensors()
        .into_iter()
        .map(|(name, view)| {
            let data = view
                .data()
                .chunks_exact(4)
                .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
                .collect();
            (name, data)
        })
        .collect();
    let mut pairs: Vec<(u64, u32)> = manifest
        .as_object_mut()
        .unwrap()
        .remove("vector_keys")
        .unwrap()
        .as_object()
        .unwrap()
        .iter()
        .map(|(key, row)| (key.parse().unwrap(), row.as_u64().unwrap() as u32))
        .collect();
    pairs.sort_unstable();
    let (keys, rows) = pairs.into_iter().unzip();
    (tensors, keys, rows)
}

fn assert_same_output(nlp: &Model, baseline: &Model) {
    for text in TEXTS {
        assert_eq!(nlp.process(text).unwrap(), baseline.process(text).unwrap());
    }
    for word in ["London", "apple", "zzzqx"] {
        assert_eq!(nlp.vector(word), baseline.vector(word), "{word}");
    }
}

#[test]
#[ignore = "requires official export; mandatory acceptance test"]
fn bytes_and_parts_load_the_same_model_as_the_path() {
    let baseline = Model::load(OFFICIAL).unwrap();
    let manifest = official_manifest();
    let raw = serde_json::to_vec(&manifest).unwrap();
    assert_same_output(&Model::load_bytes(&raw, weights()).unwrap(), &baseline);
    let mut stripped = manifest.clone();
    let (tensors, keys, rows) = parts(&mut stripped);
    let stripped = serde_json::to_vec(&stripped).unwrap();
    assert_same_output(
        &Model::load_parts(&stripped, tensors, keys, rows).unwrap(),
        &baseline,
    );
}

#[test]
#[ignore = "requires official export; mandatory acceptance test"]
fn cached_matcher_patterns_tokenize_like_built_ones() {
    let baseline = Model::load(OFFICIAL).unwrap();
    let mut manifest = official_manifest();
    manifest["tokenizer"]["matcher_patterns"] =
        serde_json::to_value(baseline.tokenizer_matcher_patterns()).unwrap();
    let raw = serde_json::to_vec(&manifest).unwrap();
    let nlp = Model::load_bytes(&raw, weights()).unwrap();
    for text in TEXTS {
        assert_eq!(
            nlp.tokenize(text).unwrap(),
            baseline.tokenize(text).unwrap()
        );
    }
}

#[test]
#[ignore = "requires official export; mandatory acceptance test"]
fn malformed_in_memory_inputs_are_rejected() {
    let mut corrupt = weights();
    let last = corrupt.len() - 1;
    corrupt[last] ^= 1;
    let raw = serde_json::to_vec(&official_manifest()).unwrap();
    assert!(Model::load_bytes(&raw, corrupt)
        .err()
        .unwrap()
        .to_string()
        .contains("checksum"));

    let mut stripped = official_manifest();
    let (tensors, keys, rows) = parts(&mut stripped);
    let stripped = serde_json::to_vec(&stripped).unwrap();
    assert!(Model::load_bytes(&stripped, weights()).is_err());
    assert!(Model::load_parts(&stripped, tensors.clone(), vec![], vec![]).is_err());
    let mut unsorted = keys.clone();
    unsorted.swap(0, 1);
    assert!(Model::load_parts(&stripped, tensors.clone(), unsorted, rows.clone()).is_err());
    assert!(
        Model::load_parts(&stripped, tensors.clone(), keys.clone(), rows[1..].to_vec()).is_err()
    );
    let mut missing = tensors;
    missing.remove("vectors");
    assert!(Model::load_parts(&stripped, missing, keys, rows).is_err());
}

#[test]
#[ignore = "requires official export; mandatory acceptance test"]
fn model_identity_is_independent_of_native_capabilities() {
    let directory = Export::from_manifest(&manifest());
    let nlp = Model::load(&directory.0).unwrap();
    let baseline = Model::load("../../assets/en_core_web_md-3.8.0").unwrap();
    for text in [
        "",
        "Alice visited London.",
        "Wait—didn't we meet yesterday?",
    ] {
        assert_eq!(nlp.process(text).unwrap(), baseline.process(text).unwrap());
    }
}

#[test]
#[ignore = "requires official export; mandatory acceptance test"]
fn component_order_comes_from_configuration() {
    let mut config = manifest();
    config["pipeline"] = json!([
        "ner",
        "tok2vec",
        "tagger",
        "parser",
        "attribute_ruler",
        "lemmatizer"
    ]);
    let directory = Export::from_manifest(&config);
    let nlp = Model::load(&directory.0).unwrap();
    let baseline = Model::load("../../assets/en_core_web_md-3.8.0").unwrap();
    assert_eq!(
        nlp.process("Alice visited London.").unwrap(),
        baseline.process("Alice visited London.").unwrap()
    );
    let doc = nlp
        .process_until("Alice visited London.", spars::Stage::Ner)
        .unwrap();
    assert!(doc.entities().is_some());
    assert!(doc.tokens()[0].tag.is_none());
    let reference: ReorderedFixture = serde_json::from_slice(
        &fs::read("../../fixtures/model-capabilities-v1.expected.json").unwrap(),
    )
    .unwrap();
    assert_eq!(reference.reordered_model, "en_core_web_md 3.8.0");
    assert_eq!(config["pipeline"], json!(reference.reordered_pipeline));
    assert_eq!(reference.reordered.len(), 3);
    for case in reference.reordered {
        let doc = nlp.process(&case.text).unwrap();
        assert_eq!(doc.tokens(), case.tokens, "{}", case.text);
        assert_eq!(doc.entities(), Some(case.entities.as_slice()));
        assert_eq!(doc.sentences(), Some(case.sentences.as_slice()));
        assert_eq!(doc.noun_chunks(), Some(case.noun_chunks.as_slice()));
    }
}

#[test]
#[ignore = "requires official export; mandatory acceptance test"]
fn unsupported_capabilities_and_dependencies_fail_before_inference() {
    for omit in [true, false] {
        let mut config = manifest();
        if omit {
            config.as_object_mut().unwrap().remove("capabilities");
        } else {
            config["capabilities"] = Value::Null;
        }
        let directory = Export::from_manifest(&config);
        assert!(Model::load(&directory.0)
            .err()
            .unwrap()
            .to_string()
            .contains("v2 requires explicit runtime capabilities"));
    }
    for (field, value) in [("language", "de"), ("encode", "unknown.encoder.v1")] {
        let mut config = manifest();
        config["capabilities"][field] = json!(value);
        let directory = Export::from_manifest(&config);
        assert!(Model::load(&directory.0).is_err());
    }
    for pipeline in [
        json!(["tagger", "tok2vec"]),
        json!(["tok2vec", "tok2vec"]),
        json!(["lemmatizer"]),
    ] {
        let mut config = manifest();
        config["pipeline"] = pipeline;
        let directory = Export::from_manifest(&config);
        assert!(Model::load(&directory.0).is_err());
    }
    let mut legacy = manifest();
    legacy["format_version"] = json!(1);
    let directory = Export::from_manifest(&legacy);
    assert!(Model::load(&directory.0).is_err());
}

#[test]
#[ignore = "requires official export; mandatory acceptance test"]
fn absent_component_keeps_annotations_unavailable_and_stage_request_fails() {
    let mut config = manifest();
    config["pipeline"] = json!(["tok2vec", "tagger"]);
    let directory = Export::from_manifest(&config);
    let nlp = Model::load(&directory.0).unwrap();
    let doc = nlp.process("Alice visited London.").unwrap();
    assert!(doc.tokens()[0].tag.is_some());
    assert!(doc.tokens()[0].head.is_none());
    assert!(doc.entities().is_none());
    assert!(nlp
        .process_until("hello", spars::Stage::Ner)
        .err()
        .unwrap()
        .to_string()
        .contains("pipeline does not contain Ner"));
}
