//! Árvore hierárquica de contagem de tokens por diretório e arquivo
//! (inspirada em `buildTokenCountStructure.ts` do Repomix).

use super::Item;
use crate::tokens::{TokenEncoding, count_tokens};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Nó da árvore de tokens (diretório ou arquivo/item folha).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenTreeNode {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub tokens: usize,
    pub chars: usize,
    pub file_count: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<TokenTreeNode>,
}

#[derive(Default)]
struct MutableNode {
    name: String,
    path: String,
    is_dir: bool,
    own_tokens: usize,
    own_chars: usize,
    own_files: usize,
    children: BTreeMap<String, MutableNode>,
}

fn item_tree_path(item: &Item) -> String {
    let raw = item
        .id
        .strip_prefix("mention:file:")
        .or_else(|| item.id.strip_prefix("file:"))
        .or_else(|| item.id.strip_prefix("extra:"))
        .or_else(|| item.id.strip_prefix("rules:"))
        .or_else(|| item.id.strip_prefix("spec:"))
        .unwrap_or(&item.label);
    let normalized = raw
        .trim()
        .replace('\\', "/")
        .trim_start_matches("./")
        .trim_start_matches('/')
        .trim_end_matches('/')
        .to_string();
    if normalized.is_empty() {
        item.id.clone()
    } else {
        normalized
    }
}

impl MutableNode {
    fn insert(&mut self, segments: &[&str], full_path: &str, tokens: usize, chars: usize) {
        if segments.is_empty() {
            return;
        }
        let head = segments[0];
        let is_leaf = segments.len() == 1;
        let child_path = if self.path.is_empty() {
            head.to_string()
        } else {
            format!("{}/{head}", self.path)
        };
        let entry = self
            .children
            .entry(head.to_string())
            .or_insert_with(|| MutableNode {
                name: head.to_string(),
                path: if is_leaf {
                    full_path.to_string()
                } else {
                    child_path
                },
                is_dir: !is_leaf,
                ..Default::default()
            });
        if is_leaf {
            entry.own_tokens += tokens;
            entry.own_chars += chars;
            entry.own_files += 1;
        } else {
            entry.is_dir = true;
            entry.insert(&segments[1..], full_path, tokens, chars);
        }
    }

    fn finalize(self, min_tokens: usize, is_root: bool) -> Option<TokenTreeNode> {
        let mut children_nodes = Vec::new();
        let mut total_tokens = self.own_tokens;
        let mut total_chars = self.own_chars;
        let mut total_files = self.own_files;

        for (_, child) in self.children {
            let (ct, cc, cf, maybe_node) = child.finalize_with_totals(min_tokens);
            total_tokens += ct;
            total_chars += cc;
            total_files += cf;
            if let Some(node) = maybe_node {
                children_nodes.push(node);
            }
        }

        children_nodes.sort_by(|a, b| b.tokens.cmp(&a.tokens).then_with(|| a.name.cmp(&b.name)));

        if !is_root && min_tokens > 0 && total_tokens < min_tokens {
            return None;
        }

        Some(TokenTreeNode {
            name: self.name,
            path: self.path,
            is_dir: self.is_dir || is_root,
            tokens: total_tokens,
            chars: total_chars,
            file_count: total_files,
            children: children_nodes,
        })
    }

    fn finalize_with_totals(
        self,
        min_tokens: usize,
    ) -> (usize, usize, usize, Option<TokenTreeNode>) {
        let mut children_nodes = Vec::new();
        let mut total_tokens = self.own_tokens;
        let mut total_chars = self.own_chars;
        let mut total_files = self.own_files;

        for (_, child) in self.children {
            let (ct, cc, cf, maybe_node) = child.finalize_with_totals(min_tokens);
            total_tokens += ct;
            total_chars += cc;
            total_files += cf;
            if let Some(node) = maybe_node {
                children_nodes.push(node);
            }
        }

        children_nodes.sort_by(|a, b| b.tokens.cmp(&a.tokens).then_with(|| a.name.cmp(&b.name)));

        let kept = if min_tokens > 0 && total_tokens < min_tokens {
            None
        } else {
            Some(TokenTreeNode {
                name: self.name,
                path: self.path,
                is_dir: self.is_dir,
                tokens: total_tokens,
                chars: total_chars,
                file_count: total_files,
                children: children_nodes,
            })
        };

        (total_tokens, total_chars, total_files, kept)
    }
}

/// Constrói a árvore hierárquica de tokens BPE a partir dos itens empacotados, somando
/// bottom-up por pasta e aplicando filtro opcional `min_tokens`.
pub fn build_token_tree(
    items: &[Item],
    encoding: TokenEncoding,
    min_tokens: usize,
) -> TokenTreeNode {
    let mut root = MutableNode {
        name: String::new(),
        path: String::new(),
        is_dir: true,
        ..Default::default()
    };

    for item in items {
        let path = item_tree_path(item);
        let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        if segments.is_empty() {
            continue;
        }
        let tokens = count_tokens(&item.content, encoding);
        let chars = item.content.chars().count();
        root.insert(&segments, &path, tokens, chars);
    }

    root.finalize(min_tokens, true).unwrap_or(TokenTreeNode {
        name: String::new(),
        path: String::new(),
        is_dir: true,
        tokens: 0,
        chars: 0,
        file_count: 0,
        children: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_bottom_up_and_sorts_by_tokens_desc() {
        let items = vec![
            Item::new(
                "file:src/auth/login.rs",
                "file",
                "src/auth/login.rs",
                "pub fn login(user: &str) -> bool { !user.is_empty() }".into(),
            ),
            Item::new(
                "file:src/auth/token.rs",
                "file",
                "src/auth/token.rs",
                "pub fn issue_token(id: u64) -> String { format!(\"tok-{id}\") }".into(),
            ),
            Item::new(
                "file:docs/readme.md",
                "file",
                "docs/readme.md",
                "Short doc".into(),
            ),
        ];

        let tree = build_token_tree(&items, TokenEncoding::O200kBase, 0);
        assert!(tree.is_dir);
        assert_eq!(tree.file_count, 3);
        let sum_items: usize = items
            .iter()
            .map(|i| count_tokens(&i.content, TokenEncoding::O200kBase))
            .sum();
        assert_eq!(tree.tokens, sum_items);
        assert_eq!(tree.children.len(), 2);
        assert_eq!(tree.children[0].name, "src");
        assert!(tree.children[0].is_dir);
        assert_eq!(tree.children[0].file_count, 2);
        assert_eq!(tree.children[1].name, "docs");
    }

    #[test]
    fn min_tokens_threshold_filters_small_entries_while_preserving_heavy_folders() {
        let items = vec![
            Item::new(
                "file:heavy/a.rs",
                "file",
                "heavy/a.rs",
                "fn alpha() { println!(\"hello world\"); }".into(),
            ),
            Item::new(
                "file:heavy/b.rs",
                "file",
                "heavy/b.rs",
                "fn beta() { println!(\"goodbye world\"); }".into(),
            ),
            Item::new("file:tiny/x.rs", "file", "tiny/x.rs", "x".into()),
        ];

        let tree_all = build_token_tree(&items, TokenEncoding::O200kBase, 0);
        let heavy_tokens = tree_all.children[0].tokens;
        let filtered = build_token_tree(&items, TokenEncoding::O200kBase, heavy_tokens);
        assert_eq!(filtered.children.len(), 1);
        assert_eq!(filtered.children[0].name, "heavy");
        assert_eq!(filtered.children[0].tokens, heavy_tokens);
        // Individual files are smaller than heavy_tokens, so they are pruned while the folder stays.
        assert!(filtered.children[0].children.is_empty());
    }
}
