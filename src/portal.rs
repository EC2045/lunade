//! Fallback stub for World Portal (`toreki.kgar.f5.si`).
//! Original `src/portal.rs` was not included in the uploaded archive.
//! Replace this file with the original if you recover it later.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::web::{push_text, Row, RowKind};

pub const PORTAL_HOST: &str = "toreki.kgar.f5.si";

pub fn is_portal_host(host: &str) -> bool {
    host == PORTAL_HOST
}

pub fn title_for(path: &str) -> String {
    let p = path.trim_matches('/');
    if p.is_empty() {
        "World Portal - Toreki".to_string()
    } else {
        format!("{} - Toreki Portal", p)
    }
}

pub fn build_rows(path: &str, cols: usize) -> (Vec<Row>, (u8, u8, u8)) {
    let mut rows = Vec::new();
    push_text(&mut rows, RowKind::Heading, &title_for(path), "", cols * 2 / 3);
    push_text(
        &mut rows,
        RowKind::Dim,
        "Portal data (src/portal.rs) is using a minimal fallback stub.",
        "",
        cols,
    );
    rows.push(Row::new(RowKind::Gap, "", ""));
    push_text(
        &mut rows,
        RowKind::Text,
        "Replace src/portal.rs with the original file to restore the full 49-site portal.",
        "",
        cols,
    );
    (rows, (60, 110, 190))
}

pub fn search_hits(_terms: &[String]) -> Vec<(usize, String, String, String)> {
    Vec::new()
}