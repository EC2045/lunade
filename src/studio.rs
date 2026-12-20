//! Lunade Studio — VSCode 風の統合コードエディタ & ミニターミナル。
//!
//! - 左サイドバー: ファイルツリー (ディレクトリ移動 / 新規作成 / クリックで開く)
//! - 複数タブ: 同時に最大 8 ファイルを開いて切替・閉じる
//! - エディタ: 行番号、現在行ハイライト、.gpxv/.xal/.xv/.cfg 等のシンタックスハイライト
//! - ツールバー: 保存 / Diijang プレビュー (Run) / 検索 (Find) / コピー・貼付 / ターミナル切替 / IME
//! - 下部ターミナル: ls, cd, cat, open, run, xv, time, date, calc, clear 等の対話実行

use crate::east;
use crate::gpxv;
use crate::ime::{self, Ime};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

pub const MAX_TABS: usize = 8;
pub const SIDEBAR_W: i32 = 176;
pub const TAB_H: i32 = 24;
pub const TOOL_H: i32 = 26;
pub const STATUS_H: i32 = 20;
pub const TERM_H: i32 = 128;
pub const GUTTER_W: i32 = 40;
pub const LINE_H: i32 = 12;
pub const CHAR_W: i32 = 8;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Editor,
    Find,
    Term,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Normal,
    Comment,
    Keyword,
    StringLit,
    Link,
    Var,
    Number,
}

pub struct Tab {
    pub path: String,
    pub name: String,
    pub lines: Vec<String>,
    pub cur_line: usize,
    pub cur_col: usize, // char index within line
    pub scroll_y: usize,
    pub scroll_x: usize,
    pub dirty: bool,
}

impl Tab {
    pub fn from_text(path: String, text: &str) -> Self {
        let name = path
            .rsplit('\\')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or(&path)
            .to_string();
        let mut lines: Vec<String> = text
            .split('\n')
            .map(|l| l.trim_end_matches('\r').to_string())
            .collect();
        if lines.is_empty() {
            lines.push(String::new());
        }
        Self {
            path,
            name,
            lines,
            cur_line: 0,
            cur_col: 0,
            scroll_y: 0,
            scroll_x: 0,
            dirty: false,
        }
    }

    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    fn clamp_cursor(&mut self) {
        if self.lines.is_empty() {
            self.lines.push(String::new());
        }
        if self.cur_line >= self.lines.len() {
            self.cur_line = self.lines.len() - 1;
        }
        let len = self.lines[self.cur_line].chars().count();
        if self.cur_col > len {
            self.cur_col = len;
        }
    }

    pub fn ensure_visible(&mut self, vis_rows: usize, vis_cols: usize) {
        self.clamp_cursor();
        if vis_rows > 0 {
            if self.cur_line < self.scroll_y {
                self.scroll_y = self.cur_line;
            } else if self.cur_line >= self.scroll_y + vis_rows {
                self.scroll_y = self.cur_line + 1 - vis_rows;
            }
        }
        if vis_cols > 0 {
            if self.cur_col < self.scroll_x {
                self.scroll_x = self.cur_col;
            } else if self.cur_col >= self.scroll_x + vis_cols {
                self.scroll_x = self.cur_col + 1 - vis_cols;
            }
        }
    }

    pub fn insert_str(&mut self, s: &str) {
        self.clamp_cursor();
        for ch in s.chars() {
            if ch == '\r' {
                continue;
            }
            if ch == '\n' {
                let line = &mut self.lines[self.cur_line];
                let byte_idx = char_to_byte(line, self.cur_col);
                let tail = line.split_off(byte_idx);
                self.cur_line += 1;
                self.lines.insert(self.cur_line, tail);
                self.cur_col = 0;
            } else {
                let line = &mut self.lines[self.cur_line];
                let byte_idx = char_to_byte(line, self.cur_col);
                line.insert(byte_idx, ch);
                self.cur_col += 1;
            }
        }
        self.dirty = true;
    }

    pub fn backspace(&mut self) {
        self.clamp_cursor();
        if self.cur_col > 0 {
            let line = &mut self.lines[self.cur_line];
            let b0 = char_to_byte(line, self.cur_col - 1);
            let b1 = char_to_byte(line, self.cur_col);
            line.replace_range(b0..b1, "");
            self.cur_col -= 1;
            self.dirty = true;
        } else if self.cur_line > 0 {
            let tail = self.lines.remove(self.cur_line);
            self.cur_line -= 1;
            let prev_len = self.lines[self.cur_line].chars().count();
            self.lines[self.cur_line].push_str(&tail);
            self.cur_col = prev_len;
            self.dirty = true;
        }
    }

    pub fn delete(&mut self) {
        self.clamp_cursor();
        let len = self.lines[self.cur_line].chars().count();
        if self.cur_col < len {
            let line = &mut self.lines[self.cur_line];
            let b0 = char_to_byte(line, self.cur_col);
            let b1 = char_to_byte(line, self.cur_col + 1);
            line.replace_range(b0..b1, "");
            self.dirty = true;
        } else if self.cur_line + 1 < self.lines.len() {
            let next = self.lines.remove(self.cur_line + 1);
            self.lines[self.cur_line].push_str(&next);
            self.dirty = true;
        }
    }

    pub fn apply_ime(&mut self, e: ime::Edit) {
        for _ in 0..e.del {
            self.backspace();
        }
        if !e.ins.is_empty() {
            self.insert_str(&e.ins);
        }
    }

    pub fn move_left(&mut self) {
        self.clamp_cursor();
        if self.cur_col > 0 {
            self.cur_col -= 1;
        } else if self.cur_line > 0 {
            self.cur_line -= 1;
            self.cur_col = self.lines[self.cur_line].chars().count();
        }
    }

    pub fn move_right(&mut self) {
        self.clamp_cursor();
        let len = self.lines[self.cur_line].chars().count();
        if self.cur_col < len {
            self.cur_col += 1;
        } else if self.cur_line + 1 < self.lines.len() {
            self.cur_line += 1;
            self.cur_col = 0;
        }
    }

    pub fn move_up(&mut self) {
        if self.cur_line > 0 {
            self.cur_line -= 1;
            self.clamp_cursor();
        }
    }

    pub fn move_down(&mut self) {
        if self.cur_line + 1 < self.lines.len() {
            self.cur_line += 1;
            self.clamp_cursor();
        }
    }
}

pub fn char_to_byte(s: &str, ci: usize) -> usize {
    s.char_indices().nth(ci).map(|(b, _)| b).unwrap_or(s.len())
}

pub enum Action {
    None,
    OpenDir(String),
    OpenFile(String),
    NewFile,
    SaveActive,
    PreviewActive,
    OpenInBrowser(String),
    FetchImage(String),
    SyncWorld,
    WorldTick,
    BoardCmd(String),
    KvCmd(String),
}

pub struct Studio {
    pub dir: String,
    pub entries: Vec<(String, bool, u64)>,
    pub tree_scroll: usize,
    pub tabs: Vec<Tab>,
    pub cur_tab: usize,
    pub focus: Focus,
    pub ime: Ime,
    pub clipboard: String,
    pub find_open: bool,
    pub find_query: String,
    pub find_ime: Ime,
    pub term_open: bool,
    pub term_input: String,
    pub term_ime: Ime,
    pub term_logs: Vec<String>,
    pub status_msg: String,
}

impl Studio {
    pub fn new() -> Self {
        Self {
            dir: String::from("\\"),
            entries: Vec::new(),
            tree_scroll: 0,
            tabs: Vec::new(),
            cur_tab: 0,
            focus: Focus::Editor,
            ime: Ime::new(),
            clipboard: String::new(),
            find_open: false,
            find_query: String::new(),
            find_ime: Ime::new(),
            term_open: true,
            term_input: String::new(),
            term_ime: Ime::new(),
            term_logs: vec![
                String::from("Lunade Studio Terminal (type 'help')"),
            ],
            status_msg: String::from("Ready"),
        }
    }

    pub fn active(&self) -> Option<&Tab> {
        self.tabs.get(self.cur_tab)
    }

    pub fn active_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.get_mut(self.cur_tab)
    }

    pub fn open_tab(&mut self, path: String, text: &str) {
        if let Some(i) = self.tabs.iter().position(|t| t.path == path) {
            self.cur_tab = i;
            self.focus = Focus::Editor;
            self.ime.reset();
            return;
        }
        if self.tabs.len() >= MAX_TABS {
            self.tabs.remove(0);
            if self.cur_tab > 0 {
                self.cur_tab -= 1;
            }
        }
        self.tabs.push(Tab::from_text(path, text));
        self.cur_tab = self.tabs.len() - 1;
        self.focus = Focus::Editor;
        self.ime.reset();
        self.status_msg = String::from("Opened");
    }

    pub fn close_tab(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        self.tabs.remove(idx);
        if self.tabs.is_empty() {
            self.cur_tab = 0;
        } else if self.cur_tab >= self.tabs.len() {
            self.cur_tab = self.tabs.len() - 1;
        }
        self.ime.reset();
    }

    pub fn copy_line(&mut self) {
        if let Some(tab) = self.active() {
            let ln = tab.cur_line + 1;
            if let Some(line) = tab.lines.get(tab.cur_line).cloned() {
                self.clipboard = line;
                self.status_msg = format!("Copied line {}", ln);
            }
        }
    }

    pub fn copy_all(&mut self) {
        if let Some(tab) = self.active() {
            self.clipboard = tab.text();
            self.status_msg = String::from("Copied all");
        }
    }

    pub fn paste(&mut self) {
        if self.clipboard.is_empty() {
            return;
        }
        let clip = self.clipboard.clone();
        if let Some(tab) = self.active_mut() {
            tab.insert_str(&clip);
            self.status_msg = String::from("Pasted");
        }
    }

    pub fn find_next(&mut self) {
        let q = self.find_query.clone();
        if q.is_empty() {
            return;
        }
        let Some(tab) = self.active_mut() else { return };
        let n = tab.lines.len();
        let start_l = tab.cur_line;
        let start_c = tab.cur_col + 1;
        for step in 0..=n {
            let li = (start_l + step) % n;
            let line = &tab.lines[li];
            let from_byte = if step == 0 {
                char_to_byte(line, start_c.min(line.chars().count()))
            } else {
                0
            };
            if from_byte <= line.len() {
                if let Some(pos) = line[from_byte..].find(&q) {
                    let match_byte = from_byte + pos;
                    let col = line[..match_byte].chars().count();
                    tab.cur_line = li;
                    tab.cur_col = col;
                    self.status_msg = format!("Found L{}:C{}", li + 1, col + 1);
                    return;
                }
            }
        }
        self.status_msg = format!("Not found: {}", q);
    }

    pub fn log_push(&mut self, line: String) {
        self.term_logs.push(line);
        if self.term_logs.len() > 60 {
            let drain = self.term_logs.len() - 60;
            self.term_logs.drain(0..drain);
        }
    }

    /// 簡易コマンド実行
    pub fn run_command(
        &mut self,
        cmd_line: &str,
        east_now: &east::East,
        fs_read_fn: impl Fn(&str) -> Option<Vec<u8>>,
        fs_write_fn: impl Fn(&str, &[u8]) -> bool,
        fs_list_fn: impl Fn(&str) -> Vec<(String, bool, u64)>,
        fs_join_fn: impl Fn(&str, &str) -> String,
        fs_parent_fn: impl Fn(&str) -> String,
    ) -> Action {
        let trimmed = cmd_line.trim();
        self.log_push(format!("> {}", trimmed));
        if trimmed.is_empty() {
            return Action::None;
        }
        let mut parts = trimmed.splitn(2, char::is_whitespace);
        let op = parts.next().unwrap_or("");
        let arg = parts.next().unwrap_or("").trim();

        match op {
            "help" => {
                self.log_push(String::from("cmds: help ls cd cat open new run img world board kv tick time date calc clear"));
            }
            "clear" => {
                self.term_logs.clear();
            }
            "ls" => {
                let list = fs_list_fn(&self.dir);
                if list.is_empty() {
                    self.log_push(String::from("(empty)"));
                } else {
                    let names: Vec<String> = list
                        .iter()
                        .map(|(n, d, _)| if *d { format!("[{}]", n) } else { n.clone() })
                        .collect();
                    self.log_push(names.join("  "));
                }
            }
            "cd" => {
                if arg.is_empty() || arg == "\\" {
                    return Action::OpenDir(String::from("\\"));
                } else if arg == ".." {
                    return Action::OpenDir(fs_parent_fn(&self.dir));
                } else {
                    return Action::OpenDir(fs_join_fn(&self.dir, arg));
                }
            }
            "cat" => {
                if arg.is_empty() {
                    self.log_push(String::from("usage: cat <file>"));
                } else {
                    let p = if arg.starts_with('\\') { arg.to_string() } else { fs_join_fn(&self.dir, arg) };
                    match fs_read_fn(&p) {
                        Some(bytes) => {
                            let s = String::from_utf8_lossy(&bytes);
                            for l in s.lines().take(12) {
                                self.log_push(l.to_string());
                            }
                        }
                        None => self.log_push(format!("not found: {}", p)),
                    }
                }
            }
            "open" => {
                if !arg.is_empty() {
                    let p = if arg.starts_with('\\') { arg.to_string() } else { fs_join_fn(&self.dir, arg) };
                    return Action::OpenFile(p);
                }
            }
            "new" => {
                if arg.is_empty() {
                    return Action::NewFile;
                }
                let p = if arg.starts_with('\\') { arg.to_string() } else { fs_join_fn(&self.dir, arg) };
                if fs_write_fn(&p, b"") {
                    self.log_push(format!("created: {}", p));
                    return Action::OpenFile(p);
                } else {
                    self.log_push(format!("create failed: {}", p));
                }
            }
            "run" => {
                if arg.is_empty() {
                    return Action::PreviewActive;
                }
                let p = if arg.starts_with('\\') { arg.to_string() } else { fs_join_fn(&self.dir, arg) };
                let u = gpxv::file_url(&gpxv::from_fs(&p));
                return Action::OpenInBrowser(u);
            }
            "img" => {
                if arg.is_empty() {
                    self.log_push(String::from("usage: img <keyword_or_url>"));
                } else {
                    return Action::FetchImage(arg.to_string());
                }
            }
            "world" => {
                return Action::SyncWorld;
            }
            "tick" => {
                return Action::WorldTick;
            }
            "board" => {
                return Action::BoardCmd(arg.to_string());
            }
            "kv" => {
                if arg.is_empty() {
                    self.log_push(String::from("usage: kv get <key> | kv set <key> <val>"));
                } else {
                    return Action::KvCmd(arg.to_string());
                }
            }
            "time" => {
                self.log_push(format!("{:02}:{:03}:{:03}", east_now.hour, east_now.minute, east_now.second));
            }
            "date" => {
                self.log_push(format!("{}/{:02}/{:02}", east_now.year, east_now.month, east_now.day));
            }
            "calc" => {
                self.log_push(eval_simple_calc(arg));
            }
            _ => {
                self.log_push(format!("unknown cmd: {} (type 'help')", op));
            }
        }
        Action::None
    }

    /// レイアウト境界を計算する (ウィンドウローカル座標 ox=0, oy=0 基準)
    pub fn layout(&self, w: i32, ch: i32) -> StudioLayout {
        let side_w = if w >= 520 { SIDEBAR_W } else { 120 };
        let ed_x = side_w;
        let ed_w = (w - side_w).max(120);
        let find_h = if self.find_open { 24 } else { 0 };
        let term_h = if self.term_open && ch >= 260 { TERM_H.min(ch / 3) } else { 0 };
        let ed_y = TAB_H + TOOL_H + find_h;
        let ed_h = (ch - ed_y - term_h - STATUS_H).max(40);
        let vis_rows = (ed_h / LINE_H).max(1) as usize;
        let vis_cols = ((ed_w - GUTTER_W - 12) / CHAR_W).max(4) as usize;
        StudioLayout {
            side_w,
            ed_x,
            ed_w,
            ed_y,
            ed_h,
            term_y: ed_y + ed_h,
            term_h,
            status_y: ch - STATUS_H,
            vis_rows,
            vis_cols,
        }
    }
}

pub struct StudioLayout {
    pub side_w: i32,
    pub ed_x: i32,
    pub ed_w: i32,
    pub ed_y: i32,
    pub ed_h: i32,
    pub term_y: i32,
    pub term_h: i32,
    pub status_y: i32,
    pub vis_rows: usize,
    pub vis_cols: usize,
}

/// 1 行をシンタックスハイライト用のトークン列 (文字, TokenKind) へ分解する
pub fn highlight_line(path: &str, line: &str) -> Vec<(usize, usize, TokenKind)> {
    let trimmed = line.trim_start();
    let lower = path.to_ascii_lowercase();
    let is_web = lower.ends_with(".gpxv") || lower.ends_with(".xal") || lower.ends_with(".xv");

    if trimmed.starts_with("//") || (trimmed.starts_with('#') && !is_web) || (lower.ends_with(".xv") && trimmed.starts_with('#')) {
        return vec![(0, line.len(), TokenKind::Comment)];
    }
    if is_web && (trimmed.starts_with('#') || trimmed.starts_with("!")) {
        return vec![(0, line.len(), TokenKind::Keyword)];
    }
    if is_web && trimmed.starts_with('>') {
        return vec![(0, line.len(), TokenKind::Link)];
    }
    if is_web && trimmed.starts_with("??") {
        return vec![(0, line.len(), TokenKind::Var)];
    }

    let mut spans = Vec::new();
    let mut i = 0usize;
    let bytes = line.as_bytes();
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' || b == b'\'' {
            let quote = b;
            let start = i;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            spans.push((start, i, TokenKind::StringLit));
            continue;
        }
        if b == b'$' {
            let start = i;
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            spans.push((start, i, TokenKind::Var));
            continue;
        }
        if b.is_ascii_digit() {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                i += 1;
            }
            spans.push((start, i, TokenKind::Number));
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'-') {
                i += 1;
            }
            let word = &line[start..i];
            let kw = matches!(
                word,
                "say" | "clear" | "goto" | "set" | "if" | "else" | "btn" | "input"
                    | "img" | "title" | "dark" | "time" | "date" | "rand" | "len"
                    | "fn" | "let" | "pub" | "struct" | "enum" | "match" | "return"
            );
            spans.push((start, i, if kw { TokenKind::Keyword } else { TokenKind::Normal }));
            continue;
        }
        // UTF-8 マルチバイト文字の 1 文字分を進める
        let ch_len = line[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        spans.push((i, i + ch_len, TokenKind::Normal));
        i += ch_len;
    }
    spans
}

fn eval_simple_calc(expr: &str) -> String {
    let s: String = expr.chars().filter(|c| !c.is_whitespace()).collect();
    for (idx, ch) in s.char_indices() {
        if idx > 0 && matches!(ch, '+' | '-' | '*' | '/') {
            if let (Ok(a), Ok(b)) = (s[..idx].parse::<i64>(), s[idx + 1..].parse::<i64>()) {
                let res = match ch {
                    '+' => a.saturating_add(b),
                    '-' => a.saturating_sub(b),
                    '*' => a.saturating_mul(b),
                    '/' => if b == 0 { 0 } else { a / b },
                    _ => 0,
                };
                return format!("= {}", res);
            }
        }
    }
    String::from("usage: calc 12+34")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_edit_and_find() {
        let mut st = Studio::new();
        st.open_tab(String::from("\\test.gpxv"), "# Hello\nsay \"hi\"\n> Link | https://gov.sl/\n");
        let t = st.active_mut().unwrap();
        assert_eq!(t.lines.len(), 4);
        t.move_down();
        t.insert_str("// ");
        assert!(t.lines[1].starts_with("// say"));
        st.find_query = String::from("Link");
        st.find_next();
        assert_eq!(st.active().unwrap().cur_line, 2);
    }

    #[test]
    fn syntax_highlight_tokens() {
        let spans = highlight_line("\\a.xv", "say \"hello\" 42");
        assert!(spans.iter().any(|(_, _, k)| *k == TokenKind::Keyword));
        assert!(spans.iter().any(|(_, _, k)| *k == TokenKind::StringLit));
        assert!(spans.iter().any(|(_, _, k)| *k == TokenKind::Number));
    }
}
