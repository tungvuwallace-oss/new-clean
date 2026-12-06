use crate::chunk::Chunk;
use rusqlite::{ffi::sqlite3_auto_extension, params, Connection, OptionalExtension};
use std::sync::Once;
use zerocopy::AsBytes;

/// Bump when extraction/chunking changes so old indexes get re-indexed.
/// v1 = legacy single-level. v2 = Markdown-normalize + Parent-Child chunking.
pub const PIPELINE_VERSION: i64 = 2;

static VEC_INIT: Once = Once::new();

/// Register the sqlite-vec extension once, process-wide.
fn ensure_vec_registered() {
    VEC_INIT.call_once(|| unsafe {
        sqlite3_auto_extension(Some(std::mem::transmute(
            sqlite_vec::sqlite3_vec_init as *const (),
        )));
    });
}

/// Open (or create) the single index database and ensure the schema exists.
/// One SQLite file holds documents, chunks, vectors and the keyword index.
pub fn open_index(path: &str) -> rusqlite::Result<Connection> {
    ensure_vec_registered();
    let mut conn = Connection::open(path)?;
    conn.execute_batch(
        r#"
        PRAGMA journal_mode = WAL;
        PRAGMA foreign_keys = ON;

        CREATE TABLE IF NOT EXISTS documents (
            id           INTEGER PRIMARY KEY,
            path         TEXT UNIQUE NOT NULL,
            name         TEXT,
            ext          TEXT,
            size         INTEGER,
            mtime        INTEGER,
            content_hash TEXT,
            chunk_count  INTEGER DEFAULT 0,
            indexed_at   INTEGER,
            pipeline_version INTEGER DEFAULT 0
        );

        CREATE TABLE IF NOT EXISTS chunks (
            id       INTEGER PRIMARY KEY,
            doc_id   INTEGER NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
            ord      INTEGER,
            text     TEXT,
            locator  TEXT,
            page     INTEGER,
            embedded INTEGER NOT NULL DEFAULT 0,
            parent_text TEXT
        );
        CREATE INDEX IF NOT EXISTS idx_chunks_doc ON chunks(doc_id);

        CREATE VIRTUAL TABLE IF NOT EXISTS chunks_vec USING vec0(embedding float[384]);
        CREATE VIRTUAL TABLE IF NOT EXISTS chunks_fts USING fts5(text);

        CREATE TABLE IF NOT EXISTS doc_summaries (
            doc_id      INTEGER PRIMARY KEY,
            summary     TEXT NOT NULL,
            source_hash TEXT,
            created_at  INTEGER
        );
        CREATE VIRTUAL TABLE IF NOT EXISTS doc_summaries_vec USING vec0(embedding float[384]);

        CREATE TABLE IF NOT EXISTS facts (
            id         INTEGER PRIMARY KEY,
            doc_id     INTEGER NOT NULL,
            chunk_id   INTEGER,
            fact_type  TEXT NOT NULL,
            value_text TEXT NOT NULL,
            value_num  REAL,
            currency   TEXT,
            page       INTEGER,
            created_at INTEGER
        );
        CREATE INDEX IF NOT EXISTS idx_facts_doc ON facts(doc_id);
        CREATE INDEX IF NOT EXISTS idx_facts_type ON facts(fact_type);
        CREATE INDEX IF NOT EXISTS idx_facts_chunk ON facts(chunk_id);

        -- Global model: a document is unique (one row per physical file); a
        -- session merely REFERENCES documents, never owns a private index.
        CREATE TABLE IF NOT EXISTS session_documents (
            session_id TEXT NOT NULL,
            doc_id     INTEGER NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
            added_at   INTEGER,
            PRIMARY KEY (session_id, doc_id)
        );
        CREATE INDEX IF NOT EXISTS idx_sessdoc_session ON session_documents(session_id);

        -- Folders the app watches + auto-indexes (used from Step 2 on).
        CREATE TABLE IF NOT EXISTS watch_roots (
            path     TEXT PRIMARY KEY,
            enabled  INTEGER DEFAULT 1,
            added_at INTEGER
        );

        -- Small key/value store for schema version + migration flags.
        CREATE TABLE IF NOT EXISTS meta (
            key   TEXT PRIMARY KEY,
            value TEXT
        );

        -- Topic Sort (view layer over the Global Index). Topics are metadata;
        -- documents are NOT duplicated — only referenced. A document may belong
        -- to several topics (many-to-many).
        CREATE TABLE IF NOT EXISTS topics (
            id       INTEGER PRIMARY KEY,
            label    TEXT NOT NULL,
            created_at INTEGER
        );
        CREATE TABLE IF NOT EXISTS topic_documents (
            topic_id INTEGER NOT NULL REFERENCES topics(id) ON DELETE CASCADE,
            doc_id   INTEGER NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
            score    REAL,
            PRIMARY KEY (topic_id, doc_id)
        );
        "#,
    )?;
    // Migrate older index files that lack the `embedded` column, then mark any
    // chunks that already have a vector as embedded (so they aren't re-done).
    let _ = conn.execute("ALTER TABLE chunks ADD COLUMN embedded INTEGER NOT NULL DEFAULT 0", []);
    let _ = conn.execute("ALTER TABLE chunks ADD COLUMN parent_text TEXT", []);
    let _ = conn.execute("ALTER TABLE documents ADD COLUMN pipeline_version INTEGER DEFAULT 0", []);
    // Local AI step 2: the document profile (JSON) lives next to its summary.
    let _ = conn.execute("ALTER TABLE doc_summaries ADD COLUMN profile TEXT", []);
    // Global-model columns (Step 1): status lifecycle + provenance for the
    // background indexer. Additive; existing rows default to 'indexed'.
    let _ = conn.execute("ALTER TABLE documents ADD COLUMN status TEXT DEFAULT 'indexed'", []);
    let _ = conn.execute("ALTER TABLE documents ADD COLUMN index_root TEXT", []);
    let _ = conn.execute("ALTER TABLE documents ADD COLUMN last_scan INTEGER", []);
    let _ = conn.execute("CREATE INDEX IF NOT EXISTS idx_docs_hash ON documents(content_hash)", []);
    let _ = conn.execute("CREATE INDEX IF NOT EXISTS idx_docs_status ON documents(status)", []);
    let _ = conn.execute(
        "UPDATE chunks SET embedded=1 WHERE embedded=0 AND id IN (SELECT rowid FROM chunks_vec)",
        [],
    );
    // Local AI step 6: the keyword index holds accent-free text so "hop dong"
    // finds "hợp đồng" (Vietnamese users often type without accents).
    if meta_get(&conn, "fts_folded").is_none() {
        let _ = refold_fts(&mut conn);
    }
    Ok(conn)
}

/// Text as stored in / searched against the keyword index: lower-case,
/// accents and "đ" folded ("Hợp đồng" → "hop dong").
pub fn fts_text(s: &str) -> String {
    crate::vault::plain(s)
}

/// One-time rebuild of the keyword index with folded text.
fn refold_fts(conn: &mut Connection) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM chunks_fts", [])?;
    {
        let mut read = tx.prepare("SELECT id, text FROM chunks")?;
        let mut ins = tx.prepare("INSERT INTO chunks_fts(rowid, text) VALUES(?1, ?2)")?;
        let rows = read.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?.unwrap_or_default())))?;
        for row in rows.flatten() {
            ins.execute(params![row.0, fts_text(&row.1)])?;
        }
    }
    tx.execute("INSERT OR REPLACE INTO meta(key, value) VALUES('fts_folded', '1')", [])?;
    tx.commit()
}

pub struct DocMeta {
    pub path: String,
    pub name: String,
    pub ext: String,
    pub size: u64,
    pub mtime: u64,
}

impl DocMeta {
    fn hash(&self) -> String {
        format!("{}:{}", self.size, self.mtime)
    }
}

/// Outcome of indexing one document.
pub enum IndexOutcome {
    /// Already indexed and unchanged — nothing was done.
    Skipped,
    /// Newly indexed (or re-indexed after a change); N chunks stored.
    Indexed(usize),
}

/// Remove all chunks (and their vector/fts rows) for a document id.
fn purge_doc_chunks(conn: &Connection, doc_id: i64) -> rusqlite::Result<()> {
    let ids: Vec<i64> = {
        let mut stmt = conn.prepare("SELECT id FROM chunks WHERE doc_id = ?1")?;
        let rows = stmt.query_map([doc_id], |r| r.get::<_, i64>(0))?;
        rows.filter_map(|r| r.ok()).collect()
    };
    for id in &ids {
        conn.execute("DELETE FROM chunks_vec WHERE rowid = ?1", [id])?;
        conn.execute("DELETE FROM chunks_fts WHERE rowid = ?1", [id])?;
    }
    conn.execute("DELETE FROM chunks WHERE doc_id = ?1", [doc_id])?;
    conn.execute("DELETE FROM facts WHERE doc_id = ?1", [doc_id])?;
    Ok(())
}

/// Index one document. Incremental + dedup:
/// - unchanged (same size+mtime) -> Skipped
/// - changed -> old chunks purged, re-indexed
/// - new -> indexed
pub fn index_document(
    conn: &mut Connection,
    meta: &DocMeta,
    chunks: &[Chunk],
    embeddings: &[Vec<f32>],
    now: u64,
) -> rusqlite::Result<IndexOutcome> {
    let hash = meta.hash();

    // Look up existing document.
    let existing: Option<(i64, String)> = conn
        .query_row(
            "SELECT id, content_hash FROM documents WHERE path = ?1",
            [&meta.path],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
        )
        .ok();

    let tx = conn.transaction()?;

    let doc_id: i64 = match existing {
        Some((_id, old_hash)) if old_hash == hash => {
            tx.commit()?;
            return Ok(IndexOutcome::Skipped);
        }
        Some((id, _)) => {
            purge_doc_chunks(&tx, id)?;
            tx.execute(
                "UPDATE documents SET size=?2, mtime=?3, content_hash=?4, chunk_count=?5, indexed_at=?6, pipeline_version=?7, status='indexed' WHERE id=?1",
                params![id, meta.size as i64, meta.mtime as i64, hash, chunks.len() as i64, now as i64, PIPELINE_VERSION],
            )?;
            id
        }
        None => {
            tx.execute(
                "INSERT INTO documents(path, name, ext, size, mtime, content_hash, chunk_count, indexed_at, pipeline_version)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
                params![meta.path, meta.name, meta.ext, meta.size as i64, meta.mtime as i64, hash, chunks.len() as i64, now as i64, PIPELINE_VERSION],
            )?;
            tx.last_insert_rowid()
        }
    };

    for (i, (chunk, emb)) in chunks.iter().zip(embeddings.iter()).enumerate() {
        tx.execute(
            "INSERT INTO chunks(doc_id, ord, text, locator, page, parent_text) VALUES(?1,?2,?3,?4,?5,?6)",
            params![doc_id, i as i64, chunk.text, chunk.locator, chunk.page, if chunk.parent_text.is_empty() { None } else { Some(&chunk.parent_text) }],
        )?;
        let chunk_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO chunks_vec(rowid, embedding) VALUES(?1, ?2)",
            params![chunk_id, emb.as_bytes()],
        )?;
        tx.execute(
            "INSERT INTO chunks_fts(rowid, text) VALUES(?1, ?2)",
            params![chunk_id, fts_text(&chunk.text)],
        )?;
        for f in crate::facts::extract_facts(&chunk.text) {
            tx.execute(
                "INSERT INTO facts(doc_id, chunk_id, fact_type, value_text, value_num, currency, page, created_at)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
                params![
                    doc_id, chunk_id, f.fact_type.as_str(), f.value_text,
                    f.value_num, f.currency, chunk.page, now as i64
                ],
            )?;
        }
    }

    tx.commit()?;
    Ok(IndexOutcome::Indexed(chunks.len()))
}

/// Phase A: index a document's TEXT only (chunks + FTS), no embeddings.
/// Makes keyword search work immediately; vectors are filled in later.
pub fn index_document_text(
    conn: &mut Connection,
    meta: &DocMeta,
    chunks: &[Chunk],
    now: u64,
) -> rusqlite::Result<IndexOutcome> {
    let hash = meta.hash();
    let existing: Option<(i64, String)> = conn
        .query_row(
            "SELECT id, content_hash FROM documents WHERE path = ?1",
            [&meta.path],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
        )
        .ok();

    let tx = conn.transaction()?;
    let doc_id: i64 = match existing {
        Some((_id, old_hash)) if old_hash == hash => {
            tx.commit()?;
            return Ok(IndexOutcome::Skipped);
        }
        Some((id, _)) => {
            purge_doc_chunks(&tx, id)?;
            tx.execute(
                "UPDATE documents SET size=?2, mtime=?3, content_hash=?4, chunk_count=?5, indexed_at=?6, pipeline_version=?7, status='indexed' WHERE id=?1",
                params![id, meta.size as i64, meta.mtime as i64, hash, chunks.len() as i64, now as i64, PIPELINE_VERSION],
            )?;
            id
        }
        None => {
            tx.execute(
                "INSERT INTO documents(path, name, ext, size, mtime, content_hash, chunk_count, indexed_at, pipeline_version)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
                params![meta.path, meta.name, meta.ext, meta.size as i64, meta.mtime as i64, hash, chunks.len() as i64, now as i64, PIPELINE_VERSION],
            )?;
            tx.last_insert_rowid()
        }
    };

    for (i, chunk) in chunks.iter().enumerate() {
        tx.execute(
            "INSERT INTO chunks(doc_id, ord, text, locator, page, embedded, parent_text) VALUES(?1,?2,?3,?4,?5,0,?6)",
            params![doc_id, i as i64, chunk.text, chunk.locator, chunk.page, if chunk.parent_text.is_empty() { None } else { Some(&chunk.parent_text) }],
        )?;
        let chunk_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO chunks_fts(rowid, text) VALUES(?1, ?2)",
            params![chunk_id, fts_text(&chunk.text)],
        )?;
        // Slice 1 — extract facts (money/date/contract/percent) with evidence
        // pointing at this exact chunk + page. LLM-free, so it's cheap inline.
        for f in crate::facts::extract_facts(&chunk.text) {
            tx.execute(
                "INSERT INTO facts(doc_id, chunk_id, fact_type, value_text, value_num, currency, page, created_at)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
                params![
                    doc_id, chunk_id, f.fact_type.as_str(), f.value_text,
                    f.value_num, f.currency, chunk.page, now as i64
                ],
            )?;
        }
    }
    tx.commit()?;
    Ok(IndexOutcome::Indexed(chunks.len()))
}

/// Chunks still awaiting an embedding (id, text), up to `limit`.
pub fn pending_chunks(conn: &Connection, limit: usize) -> rusqlite::Result<Vec<(i64, String)>> {
    let mut stmt = conn.prepare("SELECT id, text FROM chunks WHERE embedded = 0 LIMIT ?1")?;
    let rows = stmt.query_map([limit as i64], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
    Ok(rows.filter_map(|r| r.ok()).collect())
}

/// Phase B: attach embeddings to previously text-indexed chunks.
pub fn add_embeddings(conn: &mut Connection, items: &[(i64, Vec<f32>)]) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    for (id, emb) in items {
        tx.execute(
            "INSERT OR REPLACE INTO chunks_vec(rowid, embedding) VALUES(?1, ?2)",
            params![id, emb.as_bytes()],
        )?;
        tx.execute("UPDATE chunks SET embedded = 1 WHERE id = ?1", [id])?;
    }
    tx.commit()?;
    Ok(())
}

/// (embedded chunks, total chunks) — background embedding progress.
pub fn embed_progress(conn: &Connection) -> rusqlite::Result<(i64, i64)> {
    let total: i64 = conn.query_row("SELECT COUNT(*) FROM chunks", [], |r| r.get(0))?;
    let embedded: i64 =
        conn.query_row("SELECT COUNT(*) FROM chunks WHERE embedded = 1", [], |r| r.get(0))?;
    Ok((embedded, total))
}

/// K nearest chunks to a query embedding: (chunk_id, distance).
pub fn knn(conn: &Connection, query: &[f32], k: usize) -> rusqlite::Result<Vec<(i64, f64)>> {
    let mut stmt = conn.prepare(
        "SELECT rowid, distance FROM chunks_vec
         WHERE embedding MATCH ?1 ORDER BY distance LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![query.as_bytes(), k as i64], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?))
    })?;
    Ok(rows.filter_map(|r| r.ok()).collect())
}

/// Keyword (FTS5) search: chunk ids matching the query.
pub fn fts_search(conn: &Connection, query: &str, k: usize) -> rusqlite::Result<Vec<i64>> {
    let mut stmt = conn.prepare(
        "SELECT rowid FROM chunks_fts WHERE chunks_fts MATCH ?1 ORDER BY rank LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![query, k as i64], |r| r.get::<_, i64>(0))?;
    Ok(rows.filter_map(|r| r.ok()).collect())
}

/// chunk id → document id, for many chunks in one query.
pub fn chunk_docs(conn: &Connection, ids: &[i64]) -> rusqlite::Result<std::collections::HashMap<i64, i64>> {
    let mut out = std::collections::HashMap::new();
    for part in ids.chunks(500) {
        let marks = vec!["?"; part.len()].join(",");
        let mut stmt = conn.prepare(&format!("SELECT id, doc_id FROM chunks WHERE id IN ({marks})"))?;
        let rows = stmt.query_map(rusqlite::params_from_iter(part.iter()), |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?;
        out.extend(rows.filter_map(|r| r.ok()));
    }
    Ok(out)
}

/// (documents, chunks) counts.
pub fn stats(conn: &Connection) -> rusqlite::Result<(i64, i64)> {
    let docs: i64 = conn.query_row("SELECT COUNT(*) FROM documents", [], |r| r.get(0))?;
    let chunks: i64 = conn.query_row("SELECT COUNT(*) FROM chunks", [], |r| r.get(0))?;
    Ok((docs, chunks))
}

/// A chunk plus its source document, for building a search citation.
pub struct ChunkDetail {
    pub doc_id: i64,
    pub doc_path: String,
    pub doc_name: String,
    pub locator: String,
    pub page: Option<u32>,
    pub text: String,
    pub parent_text: String,
}

pub fn chunk_detail(conn: &Connection, id: i64) -> rusqlite::Result<Option<ChunkDetail>> {
    conn.query_row(
        "SELECT d.id, d.path, d.name, c.locator, c.page, c.text, c.parent_text
         FROM chunks c JOIN documents d ON c.doc_id = d.id
         WHERE c.id = ?1",
        [id],
        |row| {
            Ok(ChunkDetail {
                doc_id: row.get(0)?,
                doc_path: row.get(1)?,
                doc_name: row.get(2)?,
                locator: row.get(3)?,
                page: row.get(4)?,
                text: row.get(5)?,
                parent_text: row.get::<_, Option<String>>(6)?.unwrap_or_default(),
            })
        },
    )
    .optional()
}

/// True if this document is already indexed and unchanged (same size+mtime).
/// Lets the indexer skip extraction+embedding entirely for unchanged files.
pub fn is_current(conn: &Connection, meta: &DocMeta) -> bool {
    let hash = meta.hash();
    conn.query_row(
        "SELECT content_hash, pipeline_version FROM documents WHERE path = ?1",
        [&meta.path],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
    )
    .ok()
    .map(|(h, ver)| h == hash && ver >= PIPELINE_VERSION)
    .unwrap_or(false)
}

/// Count documents indexed by an older pipeline (need re-index).
pub fn outdated_count(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row(
        "SELECT COUNT(*) FROM documents WHERE pipeline_version < ?1",
        [PIPELINE_VERSION],
        |r| r.get(0),
    )
}

// ---- Auto-Summary Index (one document-level summary per file) --------------

pub struct SummaryDoc {
    pub doc_id: i64,
    pub path: String,
    pub name: String,
}

/// Documents that still need a (fresh) summary: no summary yet, or the summary
/// was built from an older version of the document's content.
pub fn docs_needing_summary(conn: &Connection) -> rusqlite::Result<Vec<SummaryDoc>> {
    let mut stmt = conn.prepare(
        "SELECT d.id, d.path, d.name FROM documents d
         LEFT JOIN doc_summaries s ON s.doc_id = d.id
         WHERE s.doc_id IS NULL OR s.source_hash IS NULL OR s.source_hash != d.content_hash",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(SummaryDoc { doc_id: r.get(0)?, path: r.get(1)?, name: r.get(2)? })
    })?;
    Ok(rows.filter_map(|r| r.ok()).collect())
}

/// The document's current content hash (to stamp a freshly-made summary).
pub fn doc_hash(conn: &Connection, doc_id: i64) -> Option<String> {
    conn.query_row("SELECT content_hash FROM documents WHERE id = ?1", [doc_id], |r| r.get(0))
        .ok()
}

/// Store a document summary + its embedding into the Summary Index.
pub fn save_summary(
    conn: &Connection,
    doc_id: i64,
    summary: &str,
    source_hash: &str,
    emb: &[f32],
    now: i64,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO doc_summaries(doc_id, summary, source_hash, created_at) VALUES(?1,?2,?3,?4)",
        params![doc_id, summary, source_hash, now],
    )?;
    conn.execute("DELETE FROM doc_summaries_vec WHERE rowid = ?1", [doc_id])?;
    conn.execute(
        "INSERT INTO doc_summaries_vec(rowid, embedding) VALUES(?1, ?2)",
        params![doc_id, emb.as_bytes()],
    )?;
    Ok(())
}

/// Attach a document profile (JSON) to the stored summary row.
pub fn save_profile(conn: &Connection, doc_id: i64, profile_json: &str) -> rusqlite::Result<()> {
    conn.execute("UPDATE doc_summaries SET profile = ?2 WHERE doc_id = ?1", params![doc_id, profile_json])?;
    Ok(())
}

/// Profiles (JSON) of the given files that have one, as (path, json).
pub fn profiles_for_paths(conn: &Connection, paths: &[String]) -> rusqlite::Result<Vec<(String, String)>> {
    let mut stmt = conn.prepare(
        "SELECT d.path, s.profile FROM documents d JOIN doc_summaries s ON s.doc_id = d.id
         WHERE d.path = ?1 AND s.profile IS NOT NULL",
    )?;
    let mut out = Vec::new();
    for p in paths {
        if let Ok(row) = stmt.query_row([p], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
            out.push(row);
        }
    }
    Ok(out)
}

pub struct SummaryHit {
    pub doc_id: i64,
    pub path: String,
    pub name: String,
    pub summary: String,
}

/// Semantic search over the Summary Index → the most relevant document summaries.
pub fn summary_search(conn: &Connection, query: &[f32], k: usize) -> rusqlite::Result<Vec<SummaryHit>> {
    let mut stmt = conn.prepare(
        "SELECT v.rowid, d.path, d.name, s.summary
         FROM doc_summaries_vec v
         JOIN doc_summaries s ON s.doc_id = v.rowid
         JOIN documents d ON d.id = v.rowid
         WHERE v.embedding MATCH ?1 ORDER BY distance LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![query.as_bytes(), k as i64], |r| {
        Ok(SummaryHit { doc_id: r.get(0)?, path: r.get(1)?, name: r.get(2)?, summary: r.get(3)? })
    })?;
    Ok(rows.filter_map(|r| r.ok()).collect())
}

// ---- Global model: session references + meta -------------------------------

/// Link a document into a session (idempotent — the PK prevents duplicates, so
/// referencing the same file from many sessions never duplicates content).
pub fn link_session_doc(conn: &Connection, session_id: &str, doc_id: i64, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO session_documents(session_id, doc_id, added_at) VALUES(?1,?2,?3)",
        params![session_id, doc_id, now],
    )?;
    Ok(())
}

/// Remove a document reference from a session. The document (and its chunks/
/// vectors) stays in the global index even if no session references it.
pub fn unlink_session_doc(conn: &Connection, session_id: &str, doc_id: i64) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM session_documents WHERE session_id = ?1 AND doc_id = ?2",
        params![session_id, doc_id],
    )?;
    Ok(())
}

/// doc_ids referenced by a session (for scope=session retrieval filtering).
pub fn session_doc_ids(conn: &Connection, session_id: &str) -> rusqlite::Result<Vec<i64>> {
    let mut stmt = conn.prepare("SELECT doc_id FROM session_documents WHERE session_id = ?1")?;
    let rows = stmt.query_map([session_id], |r| r.get::<_, i64>(0))?;
    Ok(rows.filter_map(|r| r.ok()).collect())
}

/// Resolve a document's id by path (for linking after index).
pub fn doc_id_by_path(conn: &Connection, path: &str) -> Option<i64> {
    conn.query_row("SELECT id FROM documents WHERE path = ?1", [path], |r| r.get(0)).ok()
}

pub fn meta_get(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0)).ok()
}

pub fn meta_set(conn: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO meta(key, value) VALUES(?1, ?2)",
        params![key, value],
    )?;
    Ok(())
}

// ---- Watched folders (Selective Background Indexer, Step 2) -----------------

pub struct WatchRoot {
    pub path: String,
    pub enabled: bool,
}

pub fn list_watch_roots(conn: &Connection) -> rusqlite::Result<Vec<WatchRoot>> {
    let mut stmt = conn.prepare("SELECT path, enabled FROM watch_roots ORDER BY added_at")?;
    let rows = stmt.query_map([], |r| {
        Ok(WatchRoot { path: r.get(0)?, enabled: r.get::<_, i64>(1)? != 0 })
    })?;
    Ok(rows.filter_map(|r| r.ok()).collect())
}

pub fn add_watch_root(conn: &Connection, path: &str, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO watch_roots(path, enabled, added_at) VALUES(?1, 1, ?2)",
        params![path, now],
    )?;
    Ok(())
}

pub fn remove_watch_root(conn: &Connection, path: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM watch_roots WHERE path = ?1", [path])?;
    // Stop the worker from indexing this folder: drop its not-yet-content-indexed
    // files from the queue. Keep files already indexed (they're global content)
    // and any file referenced by a session (the user explicitly added it).
    conn.execute(
        "DELETE FROM documents
         WHERE index_root = ?1
           AND status IN ('discovered','skipped_large','needs_ocr','indexing')
           AND id NOT IN (SELECT doc_id FROM session_documents)",
        [path],
    )?;
    Ok(())
}

pub fn set_watch_root_enabled(conn: &Connection, path: &str, enabled: bool) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE watch_roots SET enabled = ?2 WHERE path = ?1",
        params![path, enabled as i64],
    )?;
    Ok(())
}

/// Record a file discovered by the scanner as metadata only. Never downgrades a
/// document that is already content-indexed; only inserts new files (or refreshes
/// last_scan/mtime for known ones). status: 'discovered' or 'skipped_large'.
pub fn upsert_discovered(
    conn: &Connection,
    path: &str,
    name: &str,
    ext: &str,
    size: u64,
    mtime: i64,
    index_root: &str,
    oversized: bool,
    now: i64,
) -> rusqlite::Result<()> {
    let status = if oversized { "skipped_large" } else { "discovered" };
    let existing: Option<(String, i64)> = conn
        .query_row(
            "SELECT status, mtime FROM documents WHERE path = ?1",
            [path],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
        )
        .optional()?;
    match existing {
        None => {
            conn.execute(
                "INSERT INTO documents(path, name, ext, size, mtime, content_hash, chunk_count,
                     indexed_at, pipeline_version, status, index_root, last_scan)
                 VALUES(?1,?2,?3,?4,?5,'',0,NULL,0,?6,?7,?8)",
                params![path, name, ext, size as i64, mtime, status, index_root, now],
            )?;
        }
        Some((cur_status, cur_mtime)) => {
            let cur_size: i64 = conn
                .query_row("SELECT size FROM documents WHERE path=?1", [path], |r| r.get(0))
                .unwrap_or(-1);
            if cur_status == "indexed" {
                // Content-indexed & still present → just refresh scan bookkeeping.
                conn.execute(
                    "UPDATE documents SET last_scan=?2, size=?3, mtime=?4 WHERE path=?1",
                    params![path, now, size as i64, mtime],
                )?;
            } else if cur_status == "missing" {
                // File reappeared. If size+mtime unchanged, it's the same file →
                // restore to 'indexed' WITHOUT re-indexing. Otherwise re-index.
                if cur_size == size as i64 && cur_mtime == mtime {
                    conn.execute(
                        "UPDATE documents SET status='indexed', last_scan=?2 WHERE path=?1",
                        params![path, now],
                    )?;
                } else {
                    conn.execute(
                        "UPDATE documents SET status='discovered', last_scan=?2, size=?3, mtime=?4, index_root=?5 WHERE path=?1",
                        params![path, now, size as i64, mtime, index_root],
                    )?;
                }
            } else {
                // Not-yet-indexed metadata row → keep it in its queue status.
                conn.execute(
                    "UPDATE documents SET status=?2, last_scan=?3, size=?4, mtime=?5, index_root=?6 WHERE path=?1",
                    params![path, status, now, size as i64, mtime, index_root],
                )?;
            }
        }
    }
    Ok(())
}

pub struct FileNameHit {
    pub path: String,
    pub name: String,
    pub status: String,
}

/// Filename/path search over the document index (all statuses). Lets discovered
/// files show up by name with a "đang lập chỉ mục" state, without touching the
/// content/vector retrieval path.
pub fn search_filenames(conn: &Connection, query: &str, limit: usize) -> rusqlite::Result<Vec<FileNameHit>> {
    let like = format!("%{}%", query);
    let mut stmt = conn.prepare(
        "SELECT path, name, status FROM documents
         WHERE (name LIKE ?1 OR path LIKE ?1) AND status != 'missing'
         ORDER BY (status='indexed') DESC, name LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![like, limit as i64], |r| {
        Ok(FileNameHit { path: r.get(0)?, name: r.get(1)?, status: r.get(2)? })
    })?;
    Ok(rows.filter_map(|r| r.ok()).collect())
}

/// How many files are discovered but not yet content-indexed.
pub fn discovered_count(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row(
        "SELECT COUNT(*) FROM documents WHERE status='discovered'",
        [],
        |r| r.get(0),
    )
}

/// Indexing progress: (indexed, pending). Pending = still queued for content
/// indexing ('discovered' or 'indexing'). Lets the UI tell the user results
/// will get more complete as indexing finishes.
pub fn index_progress(conn: &Connection) -> rusqlite::Result<(i64, i64)> {
    let indexed: i64 = conn.query_row(
        "SELECT COUNT(*) FROM documents WHERE status='indexed'",
        [],
        |r| r.get(0),
    )?;
    let pending: i64 = conn.query_row(
        "SELECT COUNT(*) FROM documents WHERE status IN ('discovered','indexing')",
        [],
        |r| r.get(0),
    )?;
    Ok((indexed, pending))
}

/// Per-watch-root indexing progress: (root_path, done, total). `done` = files no
/// longer pending (indexed / failed / needs_ocr / skipped); `total` = all files
/// discovered under that root. Lets the UI show a progress bar per folder.
pub fn watch_root_progress(conn: &Connection) -> rusqlite::Result<Vec<(String, i64, i64)>> {
    let mut stmt = conn.prepare(
        "SELECT w.path,
                COALESCE(SUM(CASE WHEN d.status NOT IN ('discovered','indexing') THEN 1 ELSE 0 END), 0) AS done,
                COUNT(d.id) AS total
         FROM watch_roots w
         LEFT JOIN documents d ON d.index_root = w.path
         GROUP BY w.path
         ORDER BY w.path",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// Drop queued (not-yet-indexed) files whose folder is no longer watched — e.g.
/// after the user removes a watched folder. Session-referenced files and files
/// added directly (index_root NULL) are never touched. Self-heals stale queues.
pub fn purge_orphan_discovered(conn: &Connection) -> rusqlite::Result<usize> {
    let n = conn.execute(
        "DELETE FROM documents
         WHERE status IN ('discovered','skipped_large','needs_ocr')
           AND index_root IS NOT NULL
           AND index_root NOT IN (SELECT path FROM watch_roots)
           AND id NOT IN (SELECT doc_id FROM session_documents)",
        [],
    )?;
    Ok(n)
}

/// The next discovered file to index. Text documents first (docx/pdf/txt/csv/
/// xlsx) since they index fast and are the point of the app; images come last
/// (they need slow OCR). Within a class, smaller files first (quick wins).
pub fn next_discovered(conn: &Connection) -> Option<String> {
    // Only pick files that STILL belong to an active watch root (or are explicitly
    // session-referenced). This guards against indexing a folder the user just
    // removed: even if stray 'discovered' rows linger from an in-flight scan, the
    // worker skips them because their index_root is no longer watched.
    conn.query_row(
        "SELECT path FROM documents WHERE status='discovered'
           AND (index_root IN (SELECT path FROM watch_roots)
                OR id IN (SELECT doc_id FROM session_documents))
         ORDER BY
           CASE WHEN lower(ext) IN ('png','jpg','jpeg','gif','webp','bmp','tif','tiff','heic')
                THEN 1 ELSE 0 END ASC,
           size ASC
         LIMIT 1",
        [],
        |r| r.get::<_, String>(0),
    )
    .ok()
}

/// Force a document's status (e.g. mark 'failed' so the worker stops retrying).
pub fn mark_doc_status(conn: &Connection, path: &str, status: &str) -> rusqlite::Result<()> {
    conn.execute("UPDATE documents SET status=?2 WHERE path=?1", params![path, status])?;
    Ok(())
}

/// doc_ids currently marked 'missing' — hidden from search but data kept.
pub fn missing_doc_ids(conn: &Connection) -> rusqlite::Result<Vec<i64>> {
    let mut stmt = conn.prepare("SELECT id FROM documents WHERE status='missing'")?;
    let rows = stmt.query_map([], |r| r.get::<_, i64>(0))?;
    Ok(rows.filter_map(|r| r.ok()).collect())
}

/// A file was moved on disk by the app itself (Topic/Folder Sort or its undo):
/// point the existing row at the new path so its chunks/vectors/summary are
/// kept and nothing is re-indexed. No-op when the old path is not indexed or the
/// new path already has a row (UNIQUE) — the next scan reconciles that case.
pub fn relink_document_path(conn: &Connection, from: &str, to: &str) -> rusqlite::Result<usize> {
    let name = std::path::Path::new(to)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    conn.execute(
        "UPDATE OR IGNORE documents SET path=?2, name=?3 WHERE path=?1",
        params![from, to, name],
    )
}

/// Mark a file missing (deleted on disk). Keeps chunks/vectors/facts/summary so
/// it can be restored or purged later; only content-indexed files transition
/// (queued/failed rows just get dropped by the caller if desired).
pub fn mark_missing(conn: &Connection, path: &str) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE documents SET status='missing' WHERE path=?1 AND status='indexed'",
        [path],
    )?;
    Ok(())
}

/// Deletion detection: mark 'indexed' files under watched roots that no longer
/// exist on disk as 'missing' (data kept). Returns how many were marked. Restore
/// is handled by upsert_discovered when a file reappears during scan.
pub fn mark_missing_absent(conn: &Connection) -> rusqlite::Result<usize> {
    let mut stmt = conn.prepare(
        "SELECT path FROM documents
         WHERE status='indexed' AND index_root IS NOT NULL
           AND index_root IN (SELECT path FROM watch_roots)",
    )?;
    let paths: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(0))?
        .filter_map(|r| r.ok())
        .collect();
    let mut n = 0;
    for p in paths {
        if !std::path::Path::new(&p).exists() {
            conn.execute("UPDATE documents SET status='missing' WHERE path=?1", [&p])?;
            n += 1;
        }
    }
    Ok(n)
}

// ---- Cleanup: purge orphan/failed index data (never touches sessions) --------

/// Orphan = content-indexed data no longer reachable: its folder isn't watched
/// AND it isn't in any session. (Files added directly to a session have
/// index_root NULL but a session ref, so they're safe.) 'missing' is NOT orphan —
/// it has a valid watched source and is kept for restore.
fn orphan_where() -> &'static str {
    "status='indexed'
       AND id NOT IN (SELECT doc_id FROM session_documents)
       AND (index_root IS NULL OR index_root NOT IN (SELECT path FROM watch_roots))"
}

pub struct CleanupCounts {
    pub orphan: i64,
    pub failed: i64,
    pub missing: i64,
}

pub fn cleanup_counts(conn: &Connection) -> rusqlite::Result<CleanupCounts> {
    let orphan: i64 = conn.query_row(
        &format!("SELECT COUNT(*) FROM documents WHERE {}", orphan_where()),
        [],
        |r| r.get(0),
    )?;
    let failed: i64 = conn.query_row(
        "SELECT COUNT(*) FROM documents WHERE status='failed'
           AND id NOT IN (SELECT doc_id FROM session_documents)",
        [],
        |r| r.get(0),
    )?;
    let missing: i64 = conn.query_row(
        "SELECT COUNT(*) FROM documents WHERE status='missing'",
        [],
        |r| r.get(0),
    )?;
    Ok(CleanupCounts { orphan, failed, missing })
}

/// Fully purge a set of documents (chunks/vectors/fts/facts/summaries/row).
fn purge_docs(conn: &Connection, ids: &[i64]) -> rusqlite::Result<usize> {
    for &id in ids {
        purge_doc_chunks(conn, id)?;
        let _ = conn.execute("DELETE FROM doc_summaries WHERE doc_id = ?1", [id]);
        let _ = conn.execute("DELETE FROM doc_summaries_vec WHERE rowid = ?1", [id]);
        let _ = conn.execute("DELETE FROM session_documents WHERE doc_id = ?1", [id]); // safety
        conn.execute("DELETE FROM documents WHERE id = ?1", [id])?;
    }
    Ok(ids.len())
}

fn ids_where(conn: &Connection, where_clause: &str) -> rusqlite::Result<Vec<i64>> {
    let mut stmt = conn.prepare(&format!("SELECT id FROM documents WHERE {}", where_clause))?;
    let rows = stmt.query_map([], |r| r.get::<_, i64>(0))?;
    Ok(rows.filter_map(|r| r.ok()).collect())
}

/// Purge orphaned index data. Returns how many docs were removed.
pub fn cleanup_orphans(conn: &Connection) -> rusqlite::Result<usize> {
    let ids = ids_where(conn, orphan_where())?;
    purge_docs(conn, &ids)
}

/// Purge failed files (not in any session).
pub fn cleanup_failed(conn: &Connection) -> rusqlite::Result<usize> {
    let ids = ids_where(
        conn,
        "status='failed' AND id NOT IN (SELECT doc_id FROM session_documents)",
    )?;
    purge_docs(conn, &ids)
}

/// Purge missing files — only when the user explicitly asks (they're kept for
/// restore by default). Removes their data permanently.
pub fn cleanup_missing(conn: &Connection) -> rusqlite::Result<usize> {
    let ids = ids_where(conn, "status='missing'")?;
    purge_docs(conn, &ids)
}

// ---- Topic Sort: auto-cluster indexed docs (view layer, no duplication) ------

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    let na: f32 = a.iter().map(|x| x * x).sum::<f32>().sqrt();
    let nb: f32 = b.iter().map(|x| x * x).sum::<f32>().sqrt();
    if na == 0.0 || nb == 0.0 { 0.0 } else { dot / (na * nb) }
}

fn normalize(v: &mut [f32]) {
    let n: f32 = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if n > 0.0 {
        for x in v.iter_mut() {
            *x /= n;
        }
    }
}

/// Remove the shared component from a set of embeddings. Multilingual models like
/// E5 give every document a large common direction ("this is Vietnamese text"),
/// which makes all cosines high and collapses everything into one cluster.
/// Subtracting the mean vector leaves only the topic-distinguishing signal.
fn mean_center(embs: &mut [Vec<f32>]) {
    if embs.is_empty() {
        return;
    }
    let d = embs[0].len();
    let n = embs.len() as f32;
    let mut mean = vec![0.0f32; d];
    for e in embs.iter() {
        for i in 0..d {
            mean[i] += e[i];
        }
    }
    for i in 0..d {
        mean[i] /= n;
    }
    for e in embs.iter_mut() {
        for i in 0..d {
            e[i] -= mean[i];
        }
        normalize(e);
    }
}

fn centroid(embs: &[Vec<f32>]) -> Vec<f32> {
    let n = embs.len() as f32;
    let d = embs[0].len();
    let mut c = vec![0.0; d];
    for e in embs {
        for i in 0..d {
            c[i] += e[i];
        }
    }
    for i in 0..d {
        c[i] /= n;
    }
    c
}

/// One document with its summary-level embedding, name, and keyword text.
struct DocEmb {
    id: i64,
    name: String,
    text: String,
    emb: Vec<f32>,
}

fn load_indexed_doc_embs(conn: &Connection) -> rusqlite::Result<Vec<DocEmb>> {
    // Document-level embedding from the Summary Index; only 'indexed' docs, never
    // missing/discovered/failed. Summary text used for keyword labelling.
    let mut stmt = conn.prepare(
        "SELECT d.id, d.name, s.summary, v.embedding
         FROM documents d
         JOIN doc_summaries s ON s.doc_id = d.id
         JOIN doc_summaries_vec v ON v.rowid = d.id
         WHERE d.status='indexed'",
    )?;
    let rows = stmt.query_map([], |r| {
        let blob: Vec<u8> = r.get(3)?;
        let emb: Vec<f32> = blob
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect();
        Ok(DocEmb { id: r.get(0)?, name: r.get(1)?, text: r.get(2)?, emb })
    })?;
    Ok(rows.filter_map(|r| r.ok()).collect())
}

/// Extractive label for a cluster: most frequent meaningful words across the
/// docs' names + summaries. Grounded (from the files), no LLM needed.
fn label_for(docs: &[&DocEmb]) -> String {
    use std::collections::HashMap;
    let mut freq: HashMap<String, i32> = HashMap::new();
    for d in docs {
        let text = format!("{} {}", d.name, d.text).to_lowercase();
        for w in text.split(|c: char| !c.is_alphanumeric()) {
            let w = w.trim();
            if w.chars().count() >= 4 && !is_common_word(w) {
                *freq.entry(w.to_string()).or_insert(0) += 1;
            }
        }
    }
    let mut pairs: Vec<(String, i32)> = freq.into_iter().collect();
    pairs.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let top: Vec<String> = pairs.into_iter().take(3).map(|(w, _)| w).collect();
    if top.is_empty() {
        "Khác".to_string()
    } else {
        top.join(", ")
    }
}

fn is_common_word(w: &str) -> bool {
    matches!(
        w,
        "này" | "được" | "trong" | "những" | "các" | "một" | "cho" | "với" | "hoặc"
            | "the" | "and" | "for" | "with" | "this" | "that" | "final" | "docx"
            | "pdf" | "file" | "document" | "bản" | "của" | "theo"
    )
}

pub struct TopicView {
    pub id: i64,
    pub label: String,
    pub doc_ids: Vec<i64>,
}

/// Re-cluster all indexed documents into topics (agglomerative by cosine,
/// multi-label). Idempotent: clears old topics first, so re-running never
/// duplicates. Documents are only referenced (no chunk/vector duplication).
pub fn rebuild_topics(conn: &Connection, now: i64) -> rusqlite::Result<usize> {
    let mut docs = load_indexed_doc_embs(conn)?;
    // Clear previous topic view (mapping only; documents untouched).
    conn.execute("DELETE FROM topic_documents", [])?;
    conn.execute("DELETE FROM topics", [])?;
    if docs.is_empty() {
        return Ok(0);
    }

    // Remove the shared "Vietnamese text" component so topics actually separate
    // (without this, E5 collapses everything into one cluster).
    let mut embs: Vec<Vec<f32>> = docs.iter().map(|d| d.emb.clone()).collect();
    mean_center(&mut embs);
    for (d, e) in docs.iter_mut().zip(embs.into_iter()) {
        d.emb = e;
    }

    // Thresholds on mean-centered, normalized vectors (real spread now).
    const PRIMARY: f32 = 0.42; // seed a new cluster below this similarity
    const JOIN: f32 = 0.30; // also attach to any cluster above this (multi-label)

    let mut clusters: Vec<Vec<usize>> = Vec::new(); // indices into docs
    let mut centroids: Vec<Vec<f32>> = Vec::new();
    for (i, d) in docs.iter().enumerate() {
        let mut best: i32 = -1;
        let mut bestsim = PRIMARY;
        for (ci, c) in centroids.iter().enumerate() {
            let s = cosine(&d.emb, c);
            if s >= bestsim {
                bestsim = s;
                best = ci as i32;
            }
        }
        if best >= 0 {
            clusters[best as usize].push(i);
            let embs: Vec<Vec<f32>> = clusters[best as usize].iter().map(|&x| docs[x].emb.clone()).collect();
            centroids[best as usize] = centroid(&embs);
        } else {
            clusters.push(vec![i]);
            centroids.push(d.emb.clone());
        }
    }

    // Persist clusters + multi-label membership.
    let mut created = 0;
    for (ci, members) in clusters.iter().enumerate() {
        let member_docs: Vec<&DocEmb> = members.iter().map(|&x| &docs[x]).collect();
        let label = label_for(&member_docs);
        conn.execute(
            "INSERT INTO topics(label, created_at) VALUES(?1, ?2)",
            params![label, now],
        )?;
        let topic_id = conn.last_insert_rowid();
        created += 1;
        // Every doc with cosine>=JOIN to this centroid joins (multi-label).
        for d in &docs {
            let s = cosine(&d.emb, &centroids[ci]);
            let is_member = members.iter().any(|&x| docs[x].id == d.id);
            if is_member || s >= JOIN {
                let _ = conn.execute(
                    "INSERT OR IGNORE INTO topic_documents(topic_id, doc_id, score) VALUES(?1,?2,?3)",
                    params![topic_id, d.id, s],
                );
            }
        }
    }
    Ok(created)
}

/// The topic view: topics with their member documents (indexed only). Missing/
/// discovered never appear (they were excluded at cluster time).
/// Text context for naming a topic: its docs' file names + summaries (clipped).
pub fn topic_label_context(conn: &Connection, topic_id: i64) -> rusqlite::Result<String> {
    let mut stmt = conn.prepare(
        "SELECT d.name, COALESCE(s.summary,'')
         FROM topic_documents td
         JOIN documents d ON d.id = td.doc_id
         LEFT JOIN doc_summaries s ON s.doc_id = d.id
         WHERE td.topic_id = ?1 AND d.status='indexed'
         ORDER BY td.score DESC LIMIT 12",
    )?;
    let rows = stmt.query_map([topic_id], |r| {
        Ok(format!("- {} : {}", r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })?;
    let mut ctx = String::new();
    for r in rows.flatten() {
        ctx.push_str(&r);
        ctx.push('\n');
    }
    Ok(ctx)
}

pub fn all_topic_ids(conn: &Connection) -> rusqlite::Result<Vec<i64>> {
    let mut stmt = conn.prepare("SELECT id FROM topics ORDER BY id")?;
    let ids: Vec<i64> = stmt.query_map([], |r| r.get(0))?.filter_map(|r| r.ok()).collect();
    Ok(ids)
}

pub fn set_topic_label(conn: &Connection, topic_id: i64, label: &str) -> rusqlite::Result<()> {
    conn.execute("UPDATE topics SET label=?2 WHERE id=?1", params![topic_id, label])?;
    Ok(())
}

pub fn topic_view(conn: &Connection) -> rusqlite::Result<Vec<TopicView>> {
    let mut stmt = conn.prepare("SELECT id, label FROM topics ORDER BY id")?;
    let topics: Vec<(i64, String)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .filter_map(|r| r.ok())
        .collect();
    let mut out = Vec::new();
    for (id, label) in topics {
        let mut ds = conn.prepare(
            "SELECT td.doc_id FROM topic_documents td
             JOIN documents d ON d.id = td.doc_id
             WHERE td.topic_id = ?1 AND d.status='indexed'
             ORDER BY td.score DESC",
        )?;
        let doc_ids: Vec<i64> = ds
            .query_map([id], |r| r.get::<_, i64>(0))?
            .filter_map(|r| r.ok())
            .collect();
        if !doc_ids.is_empty() {
            out.push(TopicView { id, label, doc_ids });
        }
    }
    Ok(out)
}

/// One document under a chosen folder, with its single best topic assignment.
pub struct SortItem {
    pub doc_id: i64,
    pub name: String,
    pub path: String,
    pub topic: String,
}

/// Propose a topic sort for INDEXED documents whose file lives under `folder`
/// (recursively). Clusters just those docs (mean-centered), assigns each to its
/// SINGLE strongest topic (multi-label docs land in one place on disk). Returns
/// the proposal; does NOT touch any file. Labels are folder-safe (no accents).
pub fn propose_folder_sort(conn: &Connection, folder: &str) -> rusqlite::Result<Vec<SortItem>> {
    let all = load_indexed_doc_embs(conn)?;
    // Cross-platform "is this path under `folder`?" — normalize separators so it
    // works on both macOS (/) and Windows (\).
    let norm = |s: &str| s.replace('\\', "/");
    let base = norm(folder);
    let base = base.trim_end_matches('/');
    let prefix = format!("{base}/");
    // Only docs physically under the chosen folder.
    let mut docs: Vec<DocEmb> = Vec::new();
    for d in all {
        let path: String = conn
            .query_row("SELECT path FROM documents WHERE id=?1", [d.id], |r| r.get(0))
            .unwrap_or_default();
        if norm(&path).starts_with(&prefix) {
            docs.push(DocEmb { id: d.id, name: d.name, text: d.text, emb: d.emb });
        }
    }
    if docs.is_empty() {
        return Ok(Vec::new());
    }

    let mut embs: Vec<Vec<f32>> = docs.iter().map(|d| d.emb.clone()).collect();
    mean_center(&mut embs);
    for (d, e) in docs.iter_mut().zip(embs.into_iter()) {
        d.emb = e;
    }

    const PRIMARY: f32 = 0.42;
    let mut clusters: Vec<Vec<usize>> = Vec::new();
    let mut centroids: Vec<Vec<f32>> = Vec::new();
    for (i, d) in docs.iter().enumerate() {
        let mut best: i32 = -1;
        let mut bestsim = PRIMARY;
        for (ci, c) in centroids.iter().enumerate() {
            let s = cosine(&d.emb, c);
            if s >= bestsim {
                bestsim = s;
                best = ci as i32;
            }
        }
        if best >= 0 {
            clusters[best as usize].push(i);
            let e: Vec<Vec<f32>> = clusters[best as usize].iter().map(|&x| docs[x].emb.clone()).collect();
            centroids[best as usize] = centroid(&e);
        } else {
            clusters.push(vec![i]);
            centroids.push(d.emb.clone());
        }
    }

    let mut out = Vec::new();
    for members in &clusters {
        let member_docs: Vec<&DocEmb> = members.iter().map(|&x| &docs[x]).collect();
        let label = folder_safe_label(&label_for(&member_docs));
        for &mi in members {
            let path: String = conn
                .query_row("SELECT path FROM documents WHERE id=?1", [docs[mi].id], |r| r.get(0))
                .unwrap_or_default();
            out.push(SortItem {
                doc_id: docs[mi].id,
                name: docs[mi].name.clone(),
                path,
                topic: label.clone(),
            });
        }
    }
    Ok(out)
}

/// Make a label safe as a folder name: strip Vietnamese accents, keep the first
/// keyword, title-case, no punctuation. E.g. "du học, igp" → "Du hoc".
pub fn folder_safe_label(label: &str) -> String {
    let first = label.split(',').next().unwrap_or(label).trim();
    let ascii = strip_accents(first);
    let cleaned: String = ascii
        .chars()
        .map(|c| if c.is_alphanumeric() || c == ' ' { c } else { ' ' })
        .collect();
    let words: Vec<String> = cleaned
        .split_whitespace()
        .take(2)
        .map(|w| {
            let mut ch = w.chars();
            match ch.next() {
                Some(f) => f.to_uppercase().collect::<String>() + &ch.as_str().to_lowercase(),
                None => String::new(),
            }
        })
        .collect();
    let name = words.join(" ");
    if name.is_empty() { "Khac".to_string() } else { name }
}

/// Turn a (possibly accented, multi-word) label into a folder-safe name: strip
/// Vietnamese accents, drop punctuation, keep up to 4 words. E.g.
/// "Hồ sơ visa Nhật" → "Ho so visa Nhat".
pub fn ascii_folder_name(label: &str) -> String {
    let ascii = strip_accents(label);
    let cleaned: String = ascii
        .chars()
        .map(|c| if c.is_alphanumeric() || c == ' ' { c } else { ' ' })
        .collect();
    let words: Vec<&str> = cleaned.split_whitespace().take(4).collect();
    let name = words.join(" ");
    if name.trim().is_empty() { "Khac".to_string() } else { name.trim().to_string() }
}

pub fn strip_accents(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'à'|'á'|'ả'|'ã'|'ạ'|'ă'|'ằ'|'ắ'|'ẳ'|'ẵ'|'ặ'|'â'|'ầ'|'ấ'|'ẩ'|'ẫ'|'ậ' => 'a',
            'è'|'é'|'ẻ'|'ẽ'|'ẹ'|'ê'|'ề'|'ế'|'ể'|'ễ'|'ệ' => 'e',
            'ì'|'í'|'ỉ'|'ĩ'|'ị' => 'i',
            'ò'|'ó'|'ỏ'|'õ'|'ọ'|'ô'|'ồ'|'ố'|'ổ'|'ỗ'|'ộ'|'ơ'|'ờ'|'ớ'|'ở'|'ỡ'|'ợ' => 'o',
            'ù'|'ú'|'ủ'|'ũ'|'ụ'|'ư'|'ừ'|'ứ'|'ử'|'ữ'|'ự' => 'u',
            'ỳ'|'ý'|'ỷ'|'ỹ'|'ỵ' => 'y',
            'đ' => 'd',
            'À'|'Á'|'Ả'|'Ã'|'Ạ'|'Ă'|'Ằ'|'Ắ'|'Ẳ'|'Ẵ'|'Ặ'|'Â'|'Ầ'|'Ấ'|'Ẩ'|'Ẫ'|'Ậ' => 'A',
            'È'|'É'|'Ẻ'|'Ẽ'|'Ẹ'|'Ê'|'Ề'|'Ế'|'Ể'|'Ễ'|'Ệ' => 'E',
            'Ì'|'Í'|'Ỉ'|'Ĩ'|'Ị' => 'I',
            'Ò'|'Ó'|'Ỏ'|'Õ'|'Ọ'|'Ô'|'Ồ'|'Ố'|'Ổ'|'Ỗ'|'Ộ'|'Ơ'|'Ờ'|'Ớ'|'Ở'|'Ỡ'|'Ợ' => 'O',
            'Ù'|'Ú'|'Ủ'|'Ũ'|'Ụ'|'Ư'|'Ừ'|'Ứ'|'Ử'|'Ữ'|'Ự' => 'U',
            'Ỳ'|'Ý'|'Ỷ'|'Ỹ'|'Ỵ' => 'Y',
            'Đ' => 'D',
            other => other,
        })
        .collect()
}

/// Name + path for a set of doc_ids (for the topic view UI).
pub fn doc_names(conn: &Connection, ids: &[i64]) -> rusqlite::Result<Vec<(i64, String, String)>> {
    let mut out = Vec::new();
    for &id in ids {
        if let Ok(row) = conn.query_row(
            "SELECT id, name, path FROM documents WHERE id=?1",
            [id],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)),
        ) {
            out.push(row);
        }
    }
    Ok(out)
}

/// (documents, chunks) referenced by one session — for the session status line.
pub fn session_stats(conn: &Connection, session_id: &str) -> rusqlite::Result<(i64, i64)> {
    let docs: i64 = conn.query_row(
        "SELECT COUNT(*) FROM session_documents WHERE session_id = ?1",
        [session_id],
        |r| r.get(0),
    )?;
    let chunks: i64 = conn.query_row(
        "SELECT COUNT(*) FROM chunks c
         JOIN session_documents sd ON sd.doc_id = c.doc_id
         WHERE sd.session_id = ?1",
        [session_id],
        |r| r.get(0),
    )?;
    Ok((docs, chunks))
}

pub struct FactRow {
    pub value_text: String,
    pub value_num: Option<f64>,
    pub currency: Option<String>,
    pub fact_type: String,
    pub doc_path: String,
    pub doc_name: String,
    pub page: Option<i64>,
    pub chunk_text: String,
}

/// Facts of a given type attached to a set of chunks (the evidence retrieved for
/// a query). Every row carries its document + page for citation. Ordered by
/// value descending so "largest amounts" surface first.
pub fn facts_for_chunks(
    conn: &Connection,
    chunk_ids: &[i64],
    fact_type: &str,
) -> rusqlite::Result<Vec<FactRow>> {
    if chunk_ids.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders = chunk_ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
    let sql = format!(
        "SELECT f.value_text, f.value_num, f.currency, f.fact_type, d.path, d.name, f.page, c.text
         FROM facts f
         JOIN documents d ON d.id = f.doc_id
         JOIN chunks c ON c.id = f.chunk_id
         WHERE f.fact_type = ? AND f.chunk_id IN ({placeholders})
         ORDER BY f.value_num DESC",
    );
    let mut stmt = conn.prepare(&sql)?;
    let mut params: Vec<&dyn rusqlite::ToSql> = Vec::with_capacity(chunk_ids.len() + 1);
    params.push(&fact_type);
    for id in chunk_ids {
        params.push(id);
    }
    let rows = stmt.query_map(rusqlite::params_from_iter(params), |r| {
        Ok(FactRow {
            value_text: r.get(0)?,
            value_num: r.get(1)?,
            currency: r.get(2)?,
            fact_type: r.get(3)?,
            doc_path: r.get(4)?,
            doc_name: r.get(5)?,
            page: r.get(6)?,
            chunk_text: r.get(7)?,
        })
    })?;
    Ok(rows.filter_map(|r| r.ok()).collect())
}

#[cfg(test)]
mod step6_tests {
    use super::*;

    #[test]
    fn keyword_search_ignores_accents_and_old_indexes_are_refolded() {
        let dir = std::env::temp_dir().join(format!("bz_fts_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("i.db");
        let mut c = open_index(db.to_str().unwrap()).unwrap();
        let meta = DocMeta { path: "/x/hd.pdf".into(), name: "hd.pdf".into(), ext: "pdf".into(), size: 1, mtime: 1 };
        let chunk = |t: &str| crate::chunk::Chunk { text: t.into(), locator: "Trang 1".into(), page: Some(1), parent_text: String::new() };
        index_document_text(&mut c, &meta, &[chunk("Hợp đồng thuê nhà, giá thuê 8.000.000 đồng/tháng. Đặt cọc 2 tháng."), chunk("Biên bản bàn giao")], 1).unwrap();
        let hits = fts_search(&c, &crate::rerank::fts_query("hop dong thue nha"), 10).unwrap();
        assert_eq!(hits.len(), 1, "typed without accents");
        let first: i64 = c.query_row("SELECT MIN(id) FROM chunks", [], |r| r.get(0)).unwrap();
        assert_eq!(fts_search(&c, &crate::rerank::fts_query("giá 8.000.000"), 10).unwrap()[0], first, "numbers rank first");
        assert_eq!(fts_search(&c, &crate::rerank::fts_query("Đặt cọc"), 10).unwrap().len(), 1, "đ folded");
        // An index made before step 6 (raw text in FTS) is refolded once on open.
        c.execute("DELETE FROM chunks_fts", []).unwrap();
        c.execute("INSERT INTO chunks_fts(rowid, text) SELECT id, text FROM chunks", []).unwrap();
        c.execute("DELETE FROM meta WHERE key = 'fts_folded'", []).unwrap();
        // SQLite's own folding misses "đ" and stacked accents ("Đặt").
        assert!(fts_search(&c, &crate::rerank::fts_query("dat"), 10).unwrap().is_empty());
        drop(c);
        let c = open_index(db.to_str().unwrap()).unwrap();
        assert_eq!(fts_search(&c, &crate::rerank::fts_query("dat"), 10).unwrap().len(), 1);
        assert_eq!(meta_get(&c, "fts_folded").as_deref(), Some("1"));
        drop(c);
        std::fs::remove_dir_all(&dir).ok();
    }
}
