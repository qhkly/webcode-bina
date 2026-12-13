//! # binary-symbol
//!
//! A codec between human text and `NodeId`. Nothing more.
//!
//! ```text
//! "WebClaw" <-> #183
//! "Docker"  <-> #214
//! ```
//!
//! This table is an **index**, not a semantic primitive. Delete
//! `symbols.bin` and the binary world is still complete and still correct;
//! humans simply lose the ability to read node names. Nothing in
//! `binary-core`, `binary-pattern`, `binary-query` or `binary-rule` may
//! make a semantic decision based on a label.
//!
//! (A fully pure system would encode the UTF-8 bytes of a label as a node
//! graph too. That is deliberately out of scope for v1: simple and correct
//! first.)

#![forbid(unsafe_code)]

use binary_core::NodeId;
use std::collections::HashMap;

/// Lookup key for a label: trimmed, lowercased, inner whitespace collapsed.
/// `"  WebClaw "` and `"webclaw"` resolve to the same node.
pub fn normalize(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    let mut last_space = true;
    for ch in label.trim().chars() {
        if ch.is_whitespace() {
            if !last_space {
                out.push(' ');
                last_space = true;
            }
        } else {
            for lower in ch.to_lowercase() {
                out.push(lower);
            }
            last_space = false;
        }
    }
    out
}

#[derive(Debug, Clone, Default)]
pub struct SymbolTable {
    /// normalized label -> node
    fwd: HashMap<String, NodeId>,
    /// node -> display labels, first one is canonical
    rev: HashMap<NodeId, Vec<String>>,
}

impl SymbolTable {
    pub fn new() -> Self {
        Self::default()
    }

    /// Point a label at a node. A label resolves to exactly one node; a node
    /// may carry several labels (aliases).
    pub fn bind(&mut self, label: &str, node: NodeId) {
        let key = normalize(label);
        if key.is_empty() {
            return;
        }
        if let Some(prev) = self.fwd.insert(key, node) {
            if prev != node {
                if let Some(labels) = self.rev.get_mut(&prev) {
                    labels.retain(|l| normalize(l) != normalize(label));
                }
            }
        }
        let labels = self.rev.entry(node).or_default();
        if !labels.iter().any(|l| normalize(l) == normalize(label)) {
            labels.push(label.trim().to_string());
        }
    }

    pub fn unbind(&mut self, label: &str) {
        let key = normalize(label);
        if let Some(node) = self.fwd.remove(&key) {
            if let Some(labels) = self.rev.get_mut(&node) {
                labels.retain(|l| normalize(l) != key);
                if labels.is_empty() {
                    self.rev.remove(&node);
                }
            }
        }
    }

    /// Drop every label of a node (used when a node is physically removed).
    pub fn forget_node(&mut self, node: NodeId) {
        if let Some(labels) = self.rev.remove(&node) {
            for l in labels {
                self.fwd.remove(&normalize(&l));
            }
        }
    }

    pub fn resolve(&self, label: &str) -> Option<NodeId> {
        self.fwd.get(&normalize(label)).copied()
    }

    /// The canonical (first bound) display label of a node.
    pub fn label_of(&self, node: NodeId) -> Option<&str> {
        self.rev.get(&node).and_then(|l| l.first()).map(|s| s.as_str())
    }

    pub fn labels_of(&self, node: NodeId) -> &[String] {
        self.rev.get(&node).map(|v| v.as_slice()).unwrap_or(&[])
    }

    /// A readable name for a node, falling back to its raw id.
    pub fn display(&self, node: NodeId) -> String {
        match self.label_of(node) {
            Some(l) => l.to_string(),
            None => node.to_string(),
        }
    }

    pub fn len(&self) -> usize {
        self.fwd.len()
    }

    pub fn is_empty(&self) -> bool {
        self.fwd.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, NodeId)> {
        self.fwd.iter().map(|(k, v)| (k.as_str(), *v))
    }

    /// All bindings as `(display label, node)`, sorted by label. Used for
    /// snapshots so the on-disk file is deterministic.
    pub fn entries(&self) -> Vec<(String, NodeId)> {
        let mut out: Vec<(String, NodeId)> = self
            .rev
            .iter()
            .flat_map(|(node, labels)| labels.iter().map(move |l| (l.clone(), *node)))
            .collect();
        out.sort();
        out
    }

    /// Substring search over labels, for `memory_inspect` and the viewer.
    pub fn search(&self, needle: &str, limit: usize) -> Vec<(String, NodeId)> {
        let needle = normalize(needle);
        let mut hits: Vec<(String, NodeId)> = self
            .entries()
            .into_iter()
            .filter(|(label, _)| normalize(label).contains(&needle))
            .collect();
        hits.sort_by_key(|(label, _)| (label.chars().count(), label.clone()));
        hits.truncate(limit);
        hits
    }

    /// Longest-first list of every known label that occurs in `text`.
    ///
    /// This is how a question like "What does WebClaw use?" finds its entry
    /// points into the graph without an LLM and without embeddings.
    ///
    /// The text is tokenised and looked up, rather than the vocabulary being
    /// scanned — cost grows with the length of the question, not with the
    /// size of the memory. Longer phrases win, so "AI Studio" beats "AI".
    pub fn find_in_text(&self, text: &str) -> Vec<(String, NodeId)> {
        let words = tokenize(text);
        let mut consumed = vec![false; words.len()];
        let mut hits: Vec<(String, NodeId)> = Vec::new();

        for width in (1..=MAX_LABEL_WORDS.min(words.len().max(1))).rev() {
            for start in 0..words.len().saturating_sub(width - 1) {
                if consumed[start..start + width].iter().any(|c| *c) {
                    continue;
                }
                let phrase = words[start..start + width].join(" ");
                if let Some((label, node)) = self.lookup_inflected(&phrase) {
                    if !hits.iter().any(|(_, n)| *n == node) {
                        hits.push((label, node));
                    }
                    for slot in &mut consumed[start..start + width] {
                        *slot = true;
                    }
                }
            }
        }
        // Scripts without word separators (Chinese, Japanese) cannot be
        // tokenised, so those labels are found by scanning instead. That scan
        // is linear in the vocabulary, so it only runs when the text actually
        // contains non-ASCII characters.
        if text.chars().any(|c| !c.is_ascii()) {
            for (label, node) in self.scan_for_substrings(text) {
                if !hits.iter().any(|(_, n)| *n == node) {
                    hits.push((label, node));
                }
            }
        }
        hits
    }

    /// Exact match, else one concession to English: a question saying
    /// "require" should find the `requires` node.
    fn lookup_inflected(&self, phrase: &str) -> Option<(String, NodeId)> {
        let key = normalize(phrase);
        if key.is_empty() {
            return None;
        }
        if let Some(node) = self.fwd.get(&key) {
            return Some((self.display(*node), *node));
        }
        if key.chars().count() >= 3 {
            if let Some(node) = self.fwd.get(&format!("{key}s")) {
                return Some((self.display(*node), *node));
            }
        }
        None
    }

    fn scan_for_substrings(&self, text: &str) -> Vec<(String, NodeId)> {
        let haystack = normalize(text);
        let mut candidates: Vec<(String, NodeId)> = self
            .entries()
            .into_iter()
            .filter(|(label, _)| {
                // ASCII labels are the tokeniser's job; matching them by
                // substring here would find "use" inside "the user".
                let key = normalize(label);
                !key.is_empty() && !key.is_ascii() && haystack.contains(&key)
            })
            .collect();
        candidates.sort_by(|a, b| {
            b.0.chars().count().cmp(&a.0.chars().count()).then(a.0.cmp(&b.0))
        });
        let mut accepted: Vec<(String, NodeId)> = Vec::new();
        for (label, node) in candidates {
            let key = normalize(&label);
            if accepted.iter().any(|(l, _)| normalize(l).contains(&key)) {
                continue;
            }
            accepted.push((label, node));
        }
        accepted
    }
}

/// The longest multi-word label `find_in_text` will try to reconstruct.
const MAX_LABEL_WORDS: usize = 5;

/// Split text into candidate label words. Punctuation separates; hyphens and
/// underscores do not, because "AI-Studio" is one name.
fn tokenize(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    for ch in text.chars() {
        if ch.is_alphanumeric() || ch == '-' || ch == '_' || ch == '.' || !ch.is_ascii() {
            current.push(ch);
        } else if !current.is_empty() {
            words.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
        .into_iter()
        .map(|w| normalize(w.trim_matches(['-', '_', '.'])))
        .filter(|w| !w.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(i: u64) -> NodeId {
        NodeId(i)
    }

    #[test]
    fn resolution_is_case_and_space_insensitive() {
        let mut t = SymbolTable::new();
        t.bind("WebClaw", n(183));
        assert_eq!(t.resolve("webclaw"), Some(n(183)));
        assert_eq!(t.resolve("  WEBCLAW  "), Some(n(183)));
        assert_eq!(t.label_of(n(183)), Some("WebClaw"));
    }

    #[test]
    fn a_node_can_have_aliases() {
        let mut t = SymbolTable::new();
        t.bind("Docker", n(214));
        t.bind("docker engine", n(214));
        assert_eq!(t.resolve("Docker Engine"), Some(n(214)));
        assert_eq!(t.label_of(n(214)), Some("Docker"), "canonical label is the first bound");
        assert_eq!(t.labels_of(n(214)).len(), 2);
    }

    #[test]
    fn rebinding_a_label_moves_it() {
        let mut t = SymbolTable::new();
        t.bind("x", n(1));
        t.bind("x", n(2));
        assert_eq!(t.resolve("x"), Some(n(2)));
        assert_eq!(t.label_of(n(1)), None);
    }

    #[test]
    fn finds_longest_labels_in_a_question() {
        let mut t = SymbolTable::new();
        t.bind("WebClaw", n(1));
        t.bind("AI", n(2));
        t.bind("AI Studio", n(3));
        t.bind("uses", n(4));
        let hits = t.find_in_text("What does AI Studio use?");
        let ids: Vec<NodeId> = hits.iter().map(|(_, n)| *n).collect();
        assert!(ids.contains(&n(3)));
        assert!(!ids.contains(&n(2)), "the longer label wins");
        assert!(ids.contains(&n(4)), "'use' finds the 'uses' node");
    }

    #[test]
    fn matching_does_not_fire_inside_a_word() {
        let mut t = SymbolTable::new();
        t.bind("use", n(1));
        t.bind("act", n(2));
        let ids: Vec<NodeId> = t.find_in_text("the user reacted").iter().map(|(_, n)| *n).collect();
        assert!(ids.is_empty(), "labels are tokens, not substrings: {ids:?}");
    }

    #[test]
    fn short_labels_are_not_stripped() {
        let mut t = SymbolTable::new();
        t.bind("gas", n(1));
        let ids: Vec<NodeId> = t.find_in_text("ga").iter().map(|(_, n)| *n).collect();
        assert!(ids.is_empty(), "a two-letter stem is too weak to match on");
    }

    #[test]
    fn works_for_chinese_labels() {
        let mut t = SymbolTable::new();
        t.bind("使用", n(7));
        t.bind("方糖", n(8));
        let hits = t.find_in_text("方糖使用什么？");
        assert_eq!(hits.len(), 2);
    }
}
