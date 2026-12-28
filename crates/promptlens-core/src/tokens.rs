//! Contagem e corte de tokens BPE offline (`o200k_base` e `cl100k_base`).
//!
//! Usa tabelas embutidas carregadas sob demanda (`OnceLock`) via `tiktoken-rs`,
//! sem chamadas de rede e sem dependências externas. Apenas `o200k_base` e
//! `cl100k_base` são referenciados para manter o tamanho do binário controlado.

use crate::remote::sha256::digest;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::sync::{Mutex, OnceLock};
use tiktoken_rs::{CoreBPE, cl100k_base_singleton, o200k_base_singleton};

/// Codificação BPE suportada para contagem e orçamento de tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum TokenEncoding {
    #[default]
    #[serde(rename = "o200k_base")]
    O200kBase,
    #[serde(rename = "cl100k_base")]
    Cl100kBase,
}

impl TokenEncoding {
    pub const ALL: [TokenEncoding; 2] = [TokenEncoding::O200kBase, TokenEncoding::Cl100kBase];

    /// Nome estável usado em configuração, JSON e fixtures.
    pub fn as_str(self) -> &'static str {
        match self {
            TokenEncoding::O200kBase => "o200k_base",
            TokenEncoding::Cl100kBase => "cl100k_base",
        }
    }

    /// Converte nome serializado para `TokenEncoding`, caindo no padrão `o200k_base`.
    pub fn from_wire_name(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "cl100k_base" => TokenEncoding::Cl100kBase,
            _ => TokenEncoding::O200kBase,
        }
    }
}

impl fmt::Display for TokenEncoding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Capacidade máxima do cache em memória de contagem por hash de conteúdo.
const TOKEN_CACHE_CAPACITY: usize = 2048;

type CacheKey = (TokenEncoding, [u8; 32]);

#[derive(Default)]
struct TokenCountCache {
    map: HashMap<CacheKey, usize>,
    order: VecDeque<CacheKey>,
}

impl TokenCountCache {
    fn get(&self, key: &CacheKey) -> Option<usize> {
        self.map.get(key).copied()
    }

    fn insert(&mut self, key: CacheKey, count: usize) {
        if self.map.contains_key(&key) {
            return;
        }
        if self.map.len() >= TOKEN_CACHE_CAPACITY
            && let Some(oldest) = self.order.pop_front()
        {
            self.map.remove(&oldest);
        }
        self.order.push_back(key);
        self.map.insert(key, count);
    }
}

fn token_cache() -> &'static Mutex<TokenCountCache> {
    static CACHE: OnceLock<Mutex<TokenCountCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(TokenCountCache::default()))
}

fn bpe_for(encoding: TokenEncoding) -> &'static CoreBPE {
    match encoding {
        TokenEncoding::O200kBase => o200k_base_singleton(),
        TokenEncoding::Cl100kBase => cl100k_base_singleton(),
    }
}

/// Conta tokens BPE exatos de `text` usando `encoding` (sem tokens especiais), com cache por hash.
pub fn count_tokens(text: &str, encoding: TokenEncoding) -> usize {
    if text.is_empty() {
        return 0;
    }
    let key = (encoding, digest(text.as_bytes()));
    if let Some(cached) = token_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
    {
        return cached;
    }
    let bpe = bpe_for(encoding);
    let count = bpe.encode_ordinary(text).len();
    token_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, count);
    count
}

/// Conta tokens BPE usando a codificação padrão (`o200k_base`).
pub fn count_tokens_default(text: &str) -> usize {
    count_tokens(text, TokenEncoding::O200kBase)
}

/// Trunca `text` para no máximo `max_tokens` tokens na codificação `encoding`, garantindo corte
/// limpo em fronteira UTF-8 válida e `count_tokens(&saida, encoding) <= max_tokens`.
pub fn truncate_to_tokens(text: &str, max_tokens: usize, encoding: TokenEncoding) -> String {
    if max_tokens == 0 || text.is_empty() {
        return String::new();
    }
    let bpe = bpe_for(encoding);
    let ranks = bpe.encode_ordinary(text);
    if ranks.len() <= max_tokens {
        return text.to_string();
    }
    let mut k = max_tokens;
    while k > 0 {
        if let Ok(bytes) = bpe
            ._decode_native_and_split(ranks[..k].to_vec())
            .collect::<Vec<Vec<u8>>>()
            .concat()
            .pipe_utf8()
            && count_tokens(&bytes, encoding) <= max_tokens
        {
            return bytes;
        }
        k -= 1;
    }
    String::new()
}

trait PipeUtf8 {
    fn pipe_utf8(self) -> Result<String, std::string::FromUtf8Error>;
}

impl PipeUtf8 for Vec<u8> {
    fn pipe_utf8(self) -> Result<String, std::string::FromUtf8Error> {
        String::from_utf8(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_string_has_zero_tokens_for_all_encodings() {
        for enc in TokenEncoding::ALL {
            assert_eq!(count_tokens("", enc), 0);
            assert_eq!(truncate_to_tokens("", 10, enc), "");
        }
    }

    #[test]
    fn o200k_and_cl100k_count_code_json_and_portuguese() {
        let rust = "pub fn entrar(usuario: &str) -> bool {\n    !usuario.is_empty()\n}";
        let pt = "Configuração de autenticação com acentuação e cedilha: não falhar.";
        let json = r#"{"encoding":"o200k_base","budget":3000,"items":["src/main.rs"]}"#;

        for text in [rust, pt, json] {
            let o200k = count_tokens(text, TokenEncoding::O200kBase);
            let cl100k = count_tokens(text, TokenEncoding::Cl100kBase);
            assert!(o200k > 0);
            assert!(cl100k > 0);
            // Segunda chamada deve acertar o cache e devolver o mesmo valor.
            assert_eq!(count_tokens(text, TokenEncoding::O200kBase), o200k);
            assert_eq!(count_tokens(text, TokenEncoding::Cl100kBase), cl100k);
        }
    }

    #[test]
    fn special_token_literals_are_counted_as_ordinary_text() {
        let text = "literal <|endoftext|> marker inside code";
        for enc in TokenEncoding::ALL {
            assert!(count_tokens(text, enc) > 1);
        }
    }

    #[test]
    fn truncate_to_tokens_respects_utf8_boundaries_and_limit() {
        let text = "Olá 🚀 ação coração ção — função em Rust com emojis 🔥🎉 e acentos áéíóú!";
        for enc in TokenEncoding::ALL {
            let total = count_tokens(text, enc);
            for limit in [0, 1, 2, 3, 5, 8, total / 2, total, total + 10] {
                let cut = truncate_to_tokens(text, limit, enc);
                assert!(
                    count_tokens(&cut, enc) <= limit,
                    "enc={enc} limit={limit} got={}",
                    count_tokens(&cut, enc)
                );
                assert!(text.starts_with(&cut), "cut must be a prefix of text");
            }
        }
    }

    #[test]
    fn shared_tokens_fixture_matches_rust_implementation() {
        use crate::context::{Item, build_token_tree, fit_budget_with_options};
        use std::path::Path;

        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/qa/android/fixtures/tokens.json");
        let raw = std::fs::read_to_string(&path).expect("ler tokens.json");
        let doc: serde_json::Value = serde_json::from_str(&raw).expect("parse tokens.json");

        for row in doc["token_counts"].as_array().expect("token_counts") {
            let texto = row["texto"].as_str().unwrap();
            let o200k = row["o200k_base"].as_u64().unwrap() as usize;
            let cl100k = row["cl100k_base"].as_u64().unwrap() as usize;
            assert_eq!(count_tokens(texto, TokenEncoding::O200kBase), o200k);
            assert_eq!(count_tokens(texto, TokenEncoding::Cl100kBase), cl100k);
        }

        for row in doc["fit_budget_tokens"]
            .as_array()
            .expect("fit_budget_tokens")
        {
            let enc = TokenEncoding::from_wire_name(row["encoding"].as_str().unwrap());
            let budget = row["budget_tokens"].as_u64().unwrap() as usize;
            let itens: Vec<Item> = row["entrada"]
                .as_array()
                .unwrap()
                .iter()
                .map(|i| {
                    Item::new(
                        i["id"].as_str().unwrap(),
                        i["kind"].as_str().unwrap(),
                        i["id"].as_str().unwrap(),
                        i["text"].as_str().unwrap().to_string(),
                    )
                })
                .collect();
            let (mantidos, omitidos) = fit_budget_with_options(itens, budget, enc);
            let exp_mantidos = row["mantidos"].as_array().unwrap();
            assert_eq!(mantidos.len(), exp_mantidos.len());
            for (got, exp) in mantidos.iter().zip(exp_mantidos.iter()) {
                assert_eq!(got.id, exp["id"].as_str().unwrap());
                assert_eq!(got.content, exp["content"].as_str().unwrap());
                assert_eq!(got.tokens, exp["tokens"].as_u64().unwrap() as usize);
            }
            let exp_omitidos = row["omitidos"].as_array().unwrap();
            assert_eq!(omitidos.len(), exp_omitidos.len());
            for (got, exp) in omitidos.iter().zip(exp_omitidos.iter()) {
                assert_eq!(got.id, exp["id"].as_str().unwrap());
                assert_eq!(got.tokens, exp["tokens"].as_u64().unwrap() as usize);
            }
        }

        let entrada_arvore: Vec<Item> = doc["token_tree_entrada"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| {
                Item::new(
                    i["id"].as_str().unwrap(),
                    "file",
                    i["label"].as_str().unwrap(),
                    i["text"].as_str().unwrap().to_string(),
                )
            })
            .collect();
        for row in doc["token_tree"].as_array().expect("token_tree") {
            let enc = TokenEncoding::from_wire_name(row["encoding"].as_str().unwrap());
            let min_tokens = row["min_tokens"].as_u64().unwrap() as usize;
            let got = serde_json::to_value(build_token_tree(&entrada_arvore, enc, min_tokens))
                .expect("serialize tree");
            assert_eq!(got, row["tree"]);
        }
    }
}
