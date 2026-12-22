use crate::config::{Dtype, Manifest, TensorRef};
use crate::{tokenizer::Tokenizer, Error, Result};
use std::{collections::HashMap, path::Path};
#[derive(Debug)]
pub(crate) struct Tensor {
    pub shape: Vec<usize>,
    pub data: Vec<f32>,
}
impl Tensor {
    fn admit(format_version: u32, name: &str, shape: Vec<usize>, data: Vec<f32>) -> Result<Self> {
        let empty_vectors = format_version == 2 && name == "vectors" && shape == [0, 0];
        let len = shape.iter().try_fold(1usize, |n, &d| n.checked_mul(d));
        if (shape.contains(&0) && !empty_vectors) || len != Some(data.len()) {
            return Err(Error::Model(format!("invalid shape/dtype for {name}")));
        }
        if data.iter().any(|v| !v.is_finite()) {
            return Err(Error::Model(format!("nonfinite {name}")));
        }
        Ok(Self { shape, data })
    }
}
pub(crate) struct VectorKeys {
    keys: Vec<u64>,
    pub(crate) rows: Vec<u32>,
}
impl VectorKeys {
    fn new(sorted: impl IntoIterator<Item = (u64, usize)>) -> Result<Self> {
        let sorted = sorted.into_iter();
        let mut keys = Vec::with_capacity(sorted.size_hint().0);
        let mut rows = Vec::with_capacity(sorted.size_hint().0);
        for (key, row) in sorted {
            if keys.last().is_some_and(|last| *last >= key) {
                return Err(Error::Model(
                    "vector keys must be strictly increasing".into(),
                ));
            }
            let row =
                u32::try_from(row).map_err(|_| Error::Model("vector row out of bounds".into()))?;
            keys.push(key);
            rows.push(row);
        }
        Ok(Self { keys, rows })
    }
    fn from_map(map: HashMap<u64, usize>) -> Result<Self> {
        let mut pairs: Vec<_> = map.into_iter().collect();
        pairs.sort_unstable();
        Self::new(pairs)
    }
    fn get(&self, key: u64) -> Option<usize> {
        self.keys
            .binary_search(&key)
            .ok()
            .map(|i| self.rows[i] as usize)
    }
}
pub struct Model {
    pub(crate) config: Manifest,
    pub(crate) tensors: HashMap<String, Tensor>,
    pub(crate) tokenizer: Tokenizer,
    pub(crate) vector_keys: VectorKeys,
    pub(crate) norms: HashMap<u64, String>,
    pub(crate) lexicon: crate::Lexicon,
    pub(crate) symbols: HashMap<String, u64>,
}
impl Model {
    /// Upstream nlp.batch_size, or spaCy's constructor default when absent.
    pub fn default_batch_size(&self) -> u32 {
        self.config.processing.batch_size
    }

    pub fn load(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        if let Some(name) = path
            .to_str()
            .filter(|name| crate::model_store::validate_name(name).is_ok())
        {
            return crate::ModelStore::discover()?.load(name);
        }
        Self::load_path(path)
    }
    pub(crate) fn load_path(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let config = Self::manifest(&std::fs::read(path.join("manifest.json"))?)?;
        Self::load_weights(config, std::fs::read(path.join("weights.safetensors"))?)
    }
    fn manifest(manifest: &[u8]) -> Result<Manifest> {
        let config: Manifest = serde_json::from_slice(manifest)?;
        match config.format_version {
            1 if config.model == "en_core_web_md"
                && config.model_version == "3.8.0"
                && config.capabilities.is_none()
                && config.tok2vec.static_vectors.is_some()
                && config.ner.tok2vec.static_vectors.is_some() => {}
            1 => {
                return Err(Error::Unsupported(
                    "legacy v1 requires en_core_web_md 3.8.0 and its static encoders".into(),
                ))
            }
            2 => {
                config
                    .capabilities
                    .as_ref()
                    .ok_or_else(|| {
                        Error::Unsupported("v2 requires explicit runtime capabilities".into())
                    })?
                    .validate();
                if config.model.trim().is_empty() || config.model_version.trim().is_empty() {
                    return Err(Error::Model("missing model identity".into()));
                }
            }
            _ => return Err(Error::Unsupported("format_version".into())),
        }
        crate::validation::resources(&config)?;
        Ok(config)
    }
    /// Load a model from its manifest and tensors that are already decoded.
    ///
    /// Use this on a host that cannot hold the weights file and its decoded tensors at the same
    /// time. Otherwise prefer [`load_bytes`](Self::load_bytes): this function does **not** verify
    /// the weights checksum, because there is no file to hash, so the caller must make sure that
    /// the tensors belong to the manifest.
    ///
    /// `tensors` maps each name in the manifest's `tensors` to its values in row-major order; other
    /// names are ignored. `vector_rows` pairs the hash of each word that has a vector with its row
    /// in the `vectors` tensor, in strictly increasing hash order. It is empty for a model without
    /// static vectors. The manifest's own `vector_keys` are ignored and can be left out.
    ///
    /// Returns [`Error::Model`] for a missing tensor, one whose length does not match its shape or
    /// that holds a non-finite value, hashes that are repeated or out of order, a row past the end
    /// of `vectors`, or no rows for a model that has static vectors. The manifest is checked as in
    /// [`load`](Self::load).
    pub fn load_parts(
        manifest: &[u8],
        tensors: HashMap<String, Vec<f32>>,
        vector_rows: impl IntoIterator<Item = (u64, usize)>,
    ) -> Result<Self> {
        let mut parts = tensors;
        let mut config = Self::manifest(manifest)?;
        config.vector_keys = HashMap::new();
        let mut tensors = HashMap::new();
        for (name, spec) in &config.tensors {
            let data = parts
                .remove(name)
                .ok_or_else(|| Error::Model(format!("missing tensor {name}")))?;
            if spec.dtype != Dtype::F32 {
                return Err(Error::Model(format!("invalid shape/dtype for {name}")));
            }
            let tensor = Tensor::admit(config.format_version, name, spec.shape.clone(), data)?;
            tensors.insert(name.clone(), tensor);
        }
        Self::assemble(config, tensors, VectorKeys::new(vector_rows)?)
    }
    /// Load a model from the contents of its `manifest.json` and `weights.safetensors`.
    ///
    /// The result is the same as [`load`](Self::load) on a directory with these files. Unlike
    /// [`load_parts`](Self::load_parts), this verifies the weights against the manifest's checksum
    /// and returns [`Error::Model`] when they do not match.
    pub fn load_bytes(manifest: &[u8], weights: Vec<u8>) -> Result<Self> {
        Self::load_weights(Self::manifest(manifest)?, weights)
    }
    fn load_weights(mut config: Manifest, bytes: Vec<u8>) -> Result<Self> {
        if crate::hash::sha256([&bytes]) != config.weights_sha256 {
            return Err(Error::Model("weights checksum mismatch".into()));
        }
        let st = safetensors::SafeTensors::deserialize(&bytes)
            .map_err(|e| Error::Model(e.to_string()))?;
        let specs = &config.tensors;
        let mut tensors = HashMap::new();
        for (name, spec) in specs {
            let t = st.tensor(name).map_err(|e| Error::Model(e.to_string()))?;
            let shape = spec.shape.clone();
            if spec.dtype != Dtype::F32
                || t.dtype() != safetensors::Dtype::F32
                || shape != t.shape()
            {
                return Err(Error::Model(format!("invalid shape/dtype for {name}")));
            }
            let data: Vec<f32> = t
                .data()
                .chunks_exact(4)
                .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
                .collect();
            let tensor = Tensor::admit(config.format_version, name, shape, data)?;
            tensors.insert(name.clone(), tensor);
        }
        drop(st);
        drop(bytes);
        let vector_keys = VectorKeys::from_map(std::mem::take(&mut config.vector_keys))?;
        Self::assemble(config, tensors, vector_keys)
    }
    fn assemble(
        mut config: Manifest,
        tensors: HashMap<String, Tensor>,
        vector_keys: VectorKeys,
    ) -> Result<Self> {
        let tokenizer = Tokenizer::new(&mut config.tokenizer)?;
        let norms = config.norms.clone();
        let symbols = config.symbols.clone();
        let lexicon = crate::Lexicon::new(std::sync::Arc::clone(&config.lexical), tokenizer.url())?;
        let model = Self {
            lexicon,
            config,
            tensors,
            tokenizer,
            vector_keys,
            norms,
            symbols,
        };
        model.validate()?;
        Ok(model)
    }
    pub(crate) fn tensor(&self, key: &TensorRef) -> &Tensor {
        &self.tensors[&key.0]
    }
    pub(crate) fn string_id(&self, s: &str) -> u64 {
        if s.is_empty() {
            0
        } else {
            self.symbols
                .get(s)
                .copied()
                .unwrap_or_else(|| crate::hash::hash(s))
        }
    }
    pub(crate) fn norm(&self, s: &str) -> String {
        self.norms
            .get(&crate::hash::hash(s))
            .cloned()
            .unwrap_or_else(|| self.lower(s))
    }
    /// JSON that makes later loads of this model faster when stored in its manifest as
    /// `tokenizer.cache`.
    ///
    /// It holds the token sequences of the tokenizer's special cases, which are otherwise computed
    /// on every load. Tokenization is the same with and without it. Treat it as opaque: its contents
    /// can change between releases. Loading returns [`Error::Model`] when the manifest's tokenizer
    /// settings are not the ones the cache was built from.
    pub fn tokenizer_cache(&self) -> Result<String> {
        let cache = self.tokenizer.cache(&self.config.tokenizer);
        Ok(serde_json::to_value(cache)?.to_string())
    }
    pub fn vector(&self, word: &str) -> Option<&[f32]> {
        let row = self.vector_keys.get(self.string_id(word))?;
        let t = &self.tensors["vectors"];
        let d = t.shape[1];
        Some(&t.data[row * d..(row + 1) * d])
    }
    pub fn document_vector(&self, doc: &crate::Doc) -> Vec<f32> {
        self.span_vector(
            doc,
            crate::TokenIndex(0),
            crate::TokenIndex(doc.tokens.len()),
        )
        .expect("valid document span")
    }
    pub fn span_vector(
        &self,
        doc: &crate::Doc,
        start: crate::TokenIndex,
        end: crate::TokenIndex,
    ) -> Result<Vec<f32>> {
        doc.span_text(start, end)?;
        let static_width = self.tensors["vectors"].shape[1];
        let contextual = static_width == 0 && start != end && !doc.tensor.is_empty();
        let mut v = vec![
            0.;
            if contextual {
                doc.tensor[0].len()
            } else {
                static_width
            }
        ];
        for i in start.0..end.0 {
            let vector = if contextual {
                Some(doc.tensor[i].as_slice())
            } else {
                self.vector(doc.token_text(crate::TokenIndex(i))?)
            };
            if let Some(x) = vector {
                for (a, b) in v.iter_mut().zip(x) {
                    *a += b
                }
            }
        }
        if start != end {
            for x in &mut v {
                *x /= (end.0 - start.0) as f32
            }
        }
        Ok(v)
    }
    pub fn similarity(&self, a: &crate::Doc, b: &crate::Doc) -> f32 {
        if a.tokens.len() == b.tokens.len()
            && (0..a.tokens.len()).all(|i| {
                a.token_text(crate::TokenIndex(i)).unwrap()
                    == b.token_text(crate::TokenIndex(i)).unwrap()
            })
        {
            return 1.;
        }
        let a = self.document_vector(a);
        let b = self.document_vector(b);
        let dot: f32 = a.iter().zip(&b).map(|(x, y)| x * y).sum();
        let norm =
            (a.iter().map(|x| x * x).sum::<f32>() * b.iter().map(|x| x * x).sum::<f32>()).sqrt();
        if norm == 0. {
            0.
        } else {
            dot / norm
        }
    }
    fn validate(&self) -> Result<()> {
        crate::neural::validate(self)
    }
}
impl Model {
    pub fn token_vector<'a>(&'a self, token: crate::TokenView<'a>) -> Option<&'a [f32]> {
        if self.tensors["vectors"].shape[1] == 0 {
            token
                .span()
                .doc
                .tensor
                .get(token.index().0)
                .map(Vec::as_slice)
        } else {
            self.vector(token.text())
        }
    }
    pub fn span_similarity(&self, a: crate::SpanView<'_>, b: crate::SpanView<'_>) -> f32 {
        if a.end.0 - a.start.0 == b.end.0 - b.start.0
            && a.tokens()
                .zip(b.tokens())
                .all(|(a, b)| a.text() == b.text())
        {
            return 1.;
        }
        let a = self
            .span_vector(a.doc, a.start, a.end)
            .expect("checked span");
        let b = self
            .span_vector(b.doc, b.start, b.end)
            .expect("checked span");
        let dot: f32 = a.iter().zip(&b).map(|(a, b)| a * b).sum();
        let norm =
            (a.iter().map(|a| a * a).sum::<f32>() * b.iter().map(|b| b * b).sum::<f32>()).sqrt();
        if norm == 0. {
            0.
        } else {
            dot / norm
        }
    }
}
#[cfg(test)]
mod tests;
