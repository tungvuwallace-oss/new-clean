use serde::Serialize;

/// A text block coming from extraction (mirror of extract::TextBlock, kept
/// standalone so chunking can be tested without the extractor).
pub struct InBlock {
    pub text: String,
    pub locator: String,
    pub page: Option<u32>,
}

/// A retrieval unit. `text` is the CHILD (what we embed + keyword-search — kept
/// small for precise matching); `parent_text` is the larger window the child
/// belongs to (what we hand the LLM for context). Empty parent_text = no parent
/// (older/simple chunks): callers fall back to `text`.
#[derive(Serialize, Clone)]
pub struct Chunk {
    pub text: String,
    pub locator: String,
    pub page: Option<u32>,
    #[serde(default)]
    pub parent_text: String,
}

const TARGET: usize = 1200; // legacy single-level target (used by whole-machine)
const HARD_CAP: usize = 1600;

// Parent-Child (small-to-big): search on small children, read big parents.
const CHILD_TARGET: usize = 600;
const PARENT_TARGET: usize = 2000;
const PARENT_HARD: usize = 2600;

fn char_len(s: &str) -> usize {
    s.chars().count()
}

/// Split text into ~target-char pieces on whitespace boundaries.
fn split_by(text: &str, target: usize) -> Vec<String> {
    let mut pieces = Vec::new();
    let mut cur = String::new();
    for w in text.split_whitespace() {
        if !cur.is_empty() && char_len(&cur) + char_len(w) + 1 > target {
            pieces.push(cur.trim().to_string());
            cur.clear();
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(w);
    }
    if !cur.trim().is_empty() {
        pieces.push(cur.trim().to_string());
    }
    if pieces.is_empty() {
        pieces.push(text.trim().to_string());
    }
    pieces
}

/// A merged window of consecutive blocks (used to build both legacy chunks and
/// parent windows). Keeps the locator/page of its first contributing block.
struct Window {
    text: String,
    locator: String,
    page: Option<u32>,
}

fn build_windows(blocks: &[InBlock], target: usize, hard: usize) -> Vec<Window> {
    let mut wins: Vec<Window> = Vec::new();
    let mut cur = String::new();
    let mut cur_loc: Option<(String, Option<u32>)> = None;

    let flush = |wins: &mut Vec<Window>, cur: &mut String, cur_loc: &mut Option<(String, Option<u32>)>| {
        let t = cur.trim();
        if !t.is_empty() {
            let (loc, page) = cur_loc.clone().unwrap_or((String::new(), None));
            wins.push(Window { text: t.to_string(), locator: loc, page });
        }
        cur.clear();
        *cur_loc = None;
    };

    for b in blocks {
        if char_len(&b.text) > hard {
            flush(&mut wins, &mut cur, &mut cur_loc);
            for piece in split_by(&b.text, target) {
                wins.push(Window { text: piece, locator: b.locator.clone(), page: b.page });
            }
            continue;
        }
        if !cur.is_empty() && char_len(&cur) + char_len(&b.text) + 1 > target {
            flush(&mut wins, &mut cur, &mut cur_loc);
        }
        if cur.is_empty() {
            cur_loc = Some((b.locator.clone(), b.page));
        } else {
            cur.push('\n');
        }
        cur.push_str(&b.text);
    }
    flush(&mut wins, &mut cur, &mut cur_loc);
    wins
}

/// Legacy single-level chunking (~TARGET chars). Used by the whole-machine path
/// where there's no persistent index. parent_text is left empty.
pub fn chunk_blocks(blocks: &[InBlock]) -> Vec<Chunk> {
    build_windows(blocks, TARGET, HARD_CAP)
        .into_iter()
        .map(|w| Chunk { text: w.text, locator: w.locator, page: w.page, parent_text: String::new() })
        .collect()
}

/// Parent-Child chunking: build big parent windows, then tile each into small
/// children. Each child is embedded/searched on its own text but carries the
/// full parent text for context. This is the indexed-path chunker.
pub fn chunk_parent_child(blocks: &[InBlock]) -> Vec<Chunk> {
    let parents = build_windows(blocks, PARENT_TARGET, PARENT_HARD);
    let mut out = Vec::new();
    for p in &parents {
        let children = split_by(&p.text, CHILD_TARGET);
        // If a parent is already small (one child == parent), don't duplicate.
        if children.len() <= 1 {
            out.push(Chunk {
                text: p.text.clone(),
                locator: p.locator.clone(),
                page: p.page,
                parent_text: String::new(),
            });
            continue;
        }
        for ch in children {
            out.push(Chunk {
                text: ch,
                locator: p.locator.clone(),
                page: p.page,
                parent_text: p.text.clone(),
            });
        }
    }
    out
}
