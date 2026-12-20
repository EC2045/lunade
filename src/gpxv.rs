//! Garafs-Pasmo-Xalkop-Vail (.gpxv, 読みは「ガクジャブ」) — 便利なパソコンのテキストの言語。
//!
//! HTML の代わりに、1 行 1 要素の独自の書き方でページを書く。
//!
//! | ファイル | 読み | 中身 |
//! |---|---|---|
//! | `.gpxv` | ガクジャブ | ページ (この構文) |
//! | `.xal`  | ジャル     | テキスト。`~xal` でページに差し込める。同じ行の書き方が使える |
//! | `.xv`   | xal-vagar  | JS みたいなスクリプト (xv.rs) |
//! | `.vpr`  |            | 画像 (最大 1024 x 1024, vpr.rs) |
//!
//! ```text
//! ~gpxv 1                      先頭の指示 (~ で始まる行)。.gpxv の中だけ
//! ~title ページの なまえ        タブに出る題
//! ~accent 118 85 198           上の帯の色 (R G B)
//! ~dark                        ページを暗くする (~light で明るく)
//! ~xv   ファイル.xv             スクリプトを読む (いくつでも)
//! ~xal  ファイル.xal            そこに .xal の中身を差し込む
//! ~out                         スクリプトの出力 (say) を出す場所。無ければ最後
//!
//! = みだし                      見出し      (# みだし でもよい)
//! ふつうの 文                   本文。{なまえ} は変数、{TIME} {DATE} は東暦の今
//! .. うすい 文                  うすい字の 1 行
//! -> ラベル | 行き先            リンク      (> ラベル | 行き先 でもよい)
//! [] ラベル | かんすう          ボタン。押すと xv の関数を呼ぶ
//! ?? へんすう | ラベル          入力らん。打った文字が xv の変数に入る
//! @ ファイル.vpr 160            画像 (はば は省略できる)
//! ;; ひとりごと                 注釈 (出さない)
//! (空の行)                      すきま
//! \ = そのまま                  行頭が \ なら、あとは本文としてそのまま出す
//! ```
//!
//! ファイル名は、そのページのあるフォルダから数える (`/` で始めると ESP の根っこから)。
//! リンクの行き先は、`https://...` `diijang://...` のほか、`ほか.gpxv` のような相対パスも書ける。

use crate::vpr;
use crate::web::{push_text, Ctx, Row, RowKind};
use crate::xv;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub const MAX_FILE: usize = 64 * 1024;
pub const MAX_NODES: usize = 3000;
pub const MAX_IMAGES: usize = 8;
const MAX_DEPTH: u32 = 4;
/// 画像 1 枚の高さの上限 (ブラウザの窓に収まる大きさ)
const IMG_MAX_H: usize = 300;
const INPUT_MAX: usize = 200;

pub type Loader = fn(&str) -> Option<Vec<u8>>;

// ---------------------------------------------------------------- パス

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Gpxv,
    Xal,
    Xv,
    Vpr,
    Other,
}

pub fn kind_of(path: &str) -> Kind {
    let l = path.to_ascii_lowercase();
    let l = l.split(['?', '#']).next().unwrap_or("");
    if l.ends_with(".gpxv") {
        Kind::Gpxv
    } else if l.ends_with(".xal") {
        Kind::Xal
    } else if l.ends_with(".xv") {
        Kind::Xv
    } else if l.ends_with(".vpr") {
        Kind::Vpr
    } else {
        Kind::Other
    }
}

/// "file:///a/b.gpxv" → "/a/b.gpxv"
pub fn url_path(url: &str) -> Option<String> {
    let p = url.strip_prefix("file://")?;
    let p = p.split(['?', '#']).next().unwrap_or("");
    if p.starts_with('/') {
        Some(p.to_string())
    } else {
        None
    }
}

pub fn file_url(path: &str) -> String {
    format!("file://{}", path)
}

/// "/a/b" → "\\a\\b" (UEFI のパス)
pub fn fs_path(path: &str) -> String {
    path.replace('/', "\\")
}

/// "\\a\\b" → "/a/b"
pub fn from_fs(p: &str) -> String {
    let s = p.replace('\\', "/");
    if s.starts_with('/') {
        s
    } else {
        format!("/{}", s)
    }
}

/// "/a/b.gpxv" → "/a"。根っこのファイルなら ""
pub fn dir_of(path: &str) -> String {
    match path.rfind('/') {
        Some(i) => path[..i].to_string(),
        None => String::new(),
    }
}

pub fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// dir (例 "/a") から見た相対パス rel を、根っこからのパスにする。`.` と `..` をたたむ
pub fn resolve(dir: &str, rel: &str) -> String {
    let mut parts: Vec<&str> = if rel.starts_with('/') { Vec::new() } else { dir.split('/').filter(|s| !s.is_empty()).collect() };
    for seg in rel.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    format!("/{}", parts.join("/"))
}

/// リンクの行き先を URL にする。https:// や diijang:// はそのまま、それ以外は ESP のファイルとみなす
pub fn link_target(dir: &str, t: &str) -> String {
    let t = t.trim();
    if t.contains("://") || t.starts_with("diijang:") || t.starts_with("xv:") {
        t.to_string()
    } else {
        file_url(&resolve(dir, t))
    }
}

// ---------------------------------------------------------------- 構文

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Heading(String),
    Text(String),
    Dim(String),
    /// (ラベル, 行き先 URL)
    Link(String, String),
    /// (ラベル, 関数名)
    Button(String, String),
    /// (変数名, ラベル)
    Input(String, String),
    /// (根っこからのパス, はば。0 なら元の大きさ)
    Image(String, usize),
    Gap,
    Out,
}

#[derive(Clone, Debug, Default)]
pub struct Doc {
    pub title: Option<String>,
    pub accent: Option<(u8, u8, u8)>,
    pub dark: Option<bool>,
    pub nodes: Vec<Node>,
    /// ~xv で読むスクリプトのパス (根っこから)
    pub scripts: Vec<String>,
    /// 読むときに気づいたこと (ファイルが無い、など)
    pub warns: Vec<String>,
}

fn read_text(load: Loader, path: &str) -> Option<String> {
    let mut b = load(&fs_path(path))?;
    b.truncate(MAX_FILE);
    Some(String::from_utf8_lossy(&b).replace('\r', ""))
}

pub fn parse(src: &str, dir: &str, load: Loader, directives: bool) -> Doc {
    let mut doc = Doc::default();
    let mut budget = MAX_NODES;
    parse_into(&mut doc, src, dir, load, directives, 0, &mut budget);
    doc
}

fn split_bar(s: &str) -> (&str, Option<&str>) {
    match s.rsplit_once(" | ") {
        Some((a, b)) => (a.trim(), Some(b.trim())),
        None => (s.trim(), None),
    }
}

fn parse_into(doc: &mut Doc, src: &str, dir: &str, load: Loader, directives: bool, depth: u32, budget: &mut usize) {
    for raw in src.lines() {
        if *budget == 0 {
            doc.warns.push(String::from("ぎょお ga おおすぎる"));
            return;
        }
        let line = raw.trim_end();
        let node = if let Some(rest) = line.strip_prefix('\\') {
            Some(Node::Text(rest.trim_start().to_string()))
        } else if line.starts_with(";;") {
            None
        } else if line.starts_with('~') && directives {
            directive(doc, line, dir, load, depth, budget);
            None
        } else if line.is_empty() || line == "--" {
            Some(Node::Gap)
        } else if line.starts_with('=') && line.trim_start_matches('=').starts_with(' ') {
            Some(Node::Heading(line.trim_start_matches('=').trim().to_string()))
        } else if let Some(h) = line.strip_prefix("# ") {
            Some(Node::Heading(h.trim().to_string()))
        } else if let Some(d) = line.strip_prefix(".. ") {
            Some(Node::Dim(d.trim().to_string()))
        } else if let Some(l) = line.strip_prefix("-> ").or_else(|| line.strip_prefix("> ")) {
            let (label, url) = split_bar(l);
            Some(Node::Link(label.to_string(), link_target(dir, url.unwrap_or("diijang://newtab"))))
        } else if let Some(b) = line.strip_prefix("[] ") {
            let (label, func) = split_bar(b);
            Some(Node::Button(label.to_string(), func.unwrap_or("").to_string()))
        } else if let Some(i) = line.strip_prefix("?? ") {
            let (var, _) = split_bar(i);
            // 「へんすう | ラベル」 (ラベルは省略できる)
            let (var, label) = match i.split_once(" | ") {
                Some((v, l)) => (v.trim(), l.trim()),
                None => (var, ""),
            };
            Some(Node::Input(var.to_string(), label.to_string()))
        } else if let Some(im) = line.strip_prefix("@ ") {
            let mut it = im.split_whitespace();
            let path = it.next().unwrap_or("");
            let w = it.next().and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
            Some(Node::Image(resolve(dir, path), w))
        } else {
            Some(Node::Text(line.to_string()))
        };
        if let Some(n) = node {
            doc.nodes.push(n);
            *budget -= 1;
        }
    }
}

fn directive(doc: &mut Doc, line: &str, dir: &str, load: Loader, depth: u32, budget: &mut usize) {
    let body = &line[1..];
    let (name, arg) = match body.split_once(char::is_whitespace) {
        Some((n, a)) => (n, a.trim()),
        None => (body, ""),
    };
    match name {
        "gpxv" => {}
        "title" => doc.title = Some(arg.to_string()),
        "accent" => {
            let v: Vec<u8> = arg.split_whitespace().filter_map(|n| n.parse::<u8>().ok()).collect();
            if v.len() == 3 {
                doc.accent = Some((v[0], v[1], v[2]));
            } else {
                doc.warns.push(String::from("~accent wa R G B (0 kara 255)"));
            }
        }
        "dark" => doc.dark = Some(true),
        "light" => doc.dark = Some(false),
        "out" => doc.nodes.push(Node::Out),
        "xv" => {
            let p = resolve(dir, arg);
            if !doc.scripts.contains(&p) {
                doc.scripts.push(p);
            }
        }
        "xal" => {
            if depth >= MAX_DEPTH {
                doc.warns.push(String::from("~xal ga ふかすぎる"));
                return;
            }
            let p = resolve(dir, arg);
            match read_text(load, &p) {
                // .xal の中の ~ は指示ではなく、ただの本文 (.xal はテキスト)
                Some(t) => parse_into(doc, &t, &dir_of(&p), load, false, depth + 1, budget),
                None => doc.warns.push(format!("{} ga ありのり", p)),
            }
        }
        _ => doc.warns.push(format!("~{} wa しらない しじ", name)),
    }
}

// ---------------------------------------------------------------- ページ

pub struct Perms {
    pub scripts: bool,
    pub images: bool,
}

pub struct Page {
    pub path: String,
    #[allow(dead_code)]
    pub kind: Kind,
    pub doc: Doc,
    pub vm: Option<xv::Vm>,
    pub images: BTreeMap<String, Rc<vpr::Image>>,
    /// スクリプトのエラー (最後の 1 つ)
    pub err: Option<String>,
    pub scripts_on: bool,
    pub images_on: bool,
}

impl Page {
    pub fn error(path: &str, msg: &str) -> Page {
        let mut doc = Doc::default();
        doc.title = Some(String::from("404"));
        doc.nodes.push(Node::Heading(String::from("404")));
        doc.nodes.push(Node::Text(msg.to_string()));
        Page { path: path.to_string(), kind: Kind::Other, doc, vm: None, images: BTreeMap::new(), err: None, scripts_on: false, images_on: false }
    }

    /// path (根っこからのパス) のファイルをページとして開く。拡張子で開き方が変わる
    #[allow(dead_code)]
    pub fn load(path: &str, perms: &Perms, ctx: &Ctx, load: Loader) -> Page {
        Self::load_with(path, perms, ctx, load, None)
    }

    pub fn load_with(
        path: &str,
        perms: &Perms,
        ctx: &Ctx,
        load: Loader,
        mut bridge: Option<&mut dyn xv::Bridge>,
    ) -> Page {
        let kind = kind_of(path);
        let dir = dir_of(path);
        let name = file_name(path).to_string();
        let mut doc = match kind {
            Kind::Vpr => {
                let mut d = Doc::default();
                d.nodes.push(Node::Heading(name.clone()));
                d.nodes.push(Node::Image(path.to_string(), 0));
                d
            }
            Kind::Xv => {
                let mut d = Doc::default();
                d.nodes.push(Node::Heading(name.clone()));
                d.scripts.push(path.to_string());
                d.nodes.push(Node::Out);
                d
            }
            Kind::Gpxv | Kind::Xal | Kind::Other => {
                let Some(text) = read_text(load, path) else {
                    return Page::error(path, "この Fairu wa ありのり.");
                };
                if kind == Kind::Other {
                    // ふつうのテキストは、書き方を解釈せず、そのまま 1 行ずつ出す
                    let mut d = Doc::default();
                    d.nodes.push(Node::Heading(name.clone()));
                    for l in text.lines().take(MAX_NODES - 1) {
                        d.nodes.push(if l.is_empty() { Node::Gap } else { Node::Text(l.to_string()) });
                    }
                    d
                } else {
                    parse(&text, &dir, load, kind == Kind::Gpxv)
                }
            }
        };
        if doc.title.is_none() {
            doc.title = Some(name);
        }

        let mut page = Page {
            path: path.to_string(),
            kind,
            doc,
            vm: None,
            images: BTreeMap::new(),
            err: None,
            scripts_on: perms.scripts,
            images_on: perms.images,
        };

        // 画像
        if perms.images {
            let mut paths: Vec<String> = Vec::new();
            for n in &page.doc.nodes {
                if let Node::Image(p, _) = n {
                    if !paths.contains(p) {
                        paths.push(p.clone());
                    }
                }
            }
            for p in paths.into_iter().take(MAX_IMAGES) {
                match load(&fs_path(&p)) {
                    Some(b) => match vpr::decode(&b) {
                        Ok(img) => {
                            page.images.insert(p, Rc::new(img));
                        }
                        Err(e) => page.doc.warns.push(format!("{}: {}", file_name(&p), e)),
                    },
                    None => page.doc.warns.push(format!("{} ga ありのり", p)),
                }
            }
        }

        // スクリプト
        if perms.scripts && !page.doc.scripts.is_empty() {
            let mut vm = xv::Vm::new();
            vm.set_env(&ctx.time, &ctx.date, ctx.seed);
            let scripts = page.doc.scripts.clone();
            for sp in scripts {
                match read_text(load, &sp) {
                    Some(src) => {
                        if let Err(e) = vm.load_with(&src, bridge.as_deref_mut()) {
                            page.err = Some(format!("{}: {}", file_name(&sp), e));
                            break;
                        }
                    }
                    None => {
                        page.err = Some(format!("{} ga ありのり", sp));
                        break;
                    }
                }
            }
            page.vm = Some(vm);
        }
        page
    }

    pub fn title(&self) -> String {
        self.doc.title.clone().unwrap_or_default()
    }

    /// ボタン (xv の関数) を押した。スクリプトが goto() で行き先を頼んでいれば、その URL を返す
    #[allow(dead_code)]
    pub fn press(&mut self, func: &str, ctx: &Ctx) -> Option<String> {
        self.press_with(func, ctx, None)
    }

    pub fn press_with(
        &mut self,
        func: &str,
        ctx: &Ctx,
        bridge: Option<&mut dyn xv::Bridge>,
    ) -> Option<String> {
        let vm = self.vm.as_mut()?;
        vm.set_env(&ctx.time, &ctx.date, ctx.seed);
        match vm.call_with(func, bridge) {
            Ok(()) => self.err = None,
            Err(e) => self.err = Some(e),
        }
        let to = vm.goto.take()?;
        Some(link_target(&dir_of(&self.path), &to))
    }

    pub fn input_value(&self, var: &str) -> String {
        match self.vm.as_ref().and_then(|v| v.globals.get(var)) {
            Some(v) => v.to_text(),
            None => String::new(),
        }
    }

    pub fn set_input(&mut self, var: &str, value: String) {
        if let Some(vm) = self.vm.as_mut() {
            let v: String = value.chars().take(INPUT_MAX).collect();
            vm.globals.insert(var.to_string(), xv::Val::Str(v));
        }
    }

    // ---- 表示行にする ----

    fn fill(&self, s: &str, ctx: &Ctx) -> String {
        let mut out = String::new();
        let mut rest = s;
        while let Some(i) = rest.find('{') {
            out.push_str(&rest[..i]);
            let after = &rest[i + 1..];
            match after.find('}') {
                Some(j) if !after[..j].contains('{') => {
                    let name = &after[..j];
                    match name {
                        "TIME" => out.push_str(&ctx.time),
                        "DATE" => out.push_str(&ctx.date),
                        _ => match self.vm.as_ref().and_then(|v| v.globals.get(name)) {
                            Some(v) => out.push_str(&v.to_text()),
                            None => {
                                out.push('{');
                                out.push_str(name);
                                out.push('}');
                            }
                        },
                    }
                    rest = &after[j + 1..];
                }
                _ => {
                    out.push('{');
                    rest = after;
                }
            }
        }
        out.push_str(rest);
        out
    }

    fn out_rows(&self, rows: &mut Vec<Row>, cols: usize) {
        if let Some(vm) = &self.vm {
            for l in &vm.out {
                push_text(rows, RowKind::Text, &format!("| {}", l), "", cols);
            }
        }
    }

    pub fn rows(&self, ctx: &Ctx, cols: usize) -> Vec<Row> {
        let mut rows = Vec::new();
        let mut out_done = false;
        for n in &self.doc.nodes {
            match n {
                Node::Heading(t) => push_text(&mut rows, RowKind::Heading, &self.fill(t, ctx), "", cols * 2 / 3),
                Node::Text(t) => push_text(&mut rows, RowKind::Text, &self.fill(t, ctx), "", cols),
                Node::Dim(t) => push_text(&mut rows, RowKind::Dim, &self.fill(t, ctx), "", cols),
                Node::Link(label, url) => push_text(&mut rows, RowKind::Link, &format!("> {}", self.fill(label, ctx)), url, cols),
                Node::Gap => rows.push(Row::new(RowKind::Gap, "", "")),
                Node::Button(label, func) => {
                    let label = self.fill(label, ctx);
                    if self.vm.is_some() {
                        rows.push(Row::new(RowKind::Button, &label, &format!("xv:{}", func)));
                    } else {
                        push_text(&mut rows, RowKind::Dim, &format!("[ {} ] (xv wa ゆるされていない)", label), "", cols);
                    }
                }
                Node::Input(var, label) => {
                    if self.vm.is_some() {
                        let mut r = Row::new(RowKind::Input, &self.fill(label, ctx), &format!("in:{}", var));
                        r.aux = self.input_value(var);
                        rows.push(r);
                    } else {
                        push_text(&mut rows, RowKind::Dim, &format!("[ {} ] (xv wa ゆるされていない)", label), "", cols);
                    }
                }
                Node::Image(path, want) => match self.images.get(path) {
                    Some(img) => {
                        let (dw, dh) = vpr::fit(img.w, img.h, *want, cols * 16, IMG_MAX_H);
                        let mut r = Row::new(RowKind::Image, file_name(path), "");
                        r.img = Some(img.clone());
                        r.size = (dw as i32, dh as i32);
                        rows.push(r);
                    }
                    None => {
                        let why = if self.images_on { "ga よめのり" } else { "wa ゆるされていない" };
                        push_text(&mut rows, RowKind::Dim, &format!("(がぞお {} {})", file_name(path), why), "", cols);
                    }
                },
                Node::Out => {
                    out_done = true;
                    self.out_rows(&mut rows, cols);
                }
            }
        }
        if !out_done && self.vm.as_ref().map(|v| !v.out.is_empty()).unwrap_or(false) {
            rows.push(Row::new(RowKind::Gap, "", ""));
            self.out_rows(&mut rows, cols);
        }
        if let Some(e) = &self.err {
            push_text(&mut rows, RowKind::Dim, &format!("xv えらあ: {}", e), "", cols);
        }
        for w in &self.doc.warns {
            push_text(&mut rows, RowKind::Dim, &format!("gpxv: {}", w), "", cols);
        }
        rows
    }
}

// ---------------------------------------------------------------- 最初に置く見本

pub const SAMPLE_GPXV: &str = "\
~gpxv 1
~title Gakujab (gpxv) no みほん
~accent 118 85 198
~xv start.xv
= Garafs-Pasmo-Xalkop-Vail
.. .gpxv (がくじゃぶ) wa べんり na パソコン no テキスト no ことば.
@ moon.vpr 96
~xal start.xal

= ためして みる
なまえ wo いれて, ボタン wo おす.
?? namae | なまえ
[] あいさつ | aisatsu
[] +1 | plus
[] リセット | reset
いま no かず: {n}
いま no じこく: {TIME}

-> えいご no しくみ | diijang://newtab
-> おなじ ぺえじ | start.gpxv
~out
";

pub const SAMPLE_XAL: &str = "\
= ファイル no しゅるい
.gpxv wa ぺえじ no かたち (がくじゃぶ).
.xal wa もじ no ファイル (じゃる). この ぶん mo .xal kara きている.
.xv wa うごき (xal-vagar). JS みたいな もの.
.vpr wa がぞお (1024 x 1024 まで).
;; .xal no なか de mo = や -> が つかえる
";

pub const SAMPLE_XV: &str = "\
// xal-vagar (.xv): JS みたいな スクリプト
let n = 0;
let namae = \"\";

fn aisatsu() {
    if (namae == \"\") {
        say(\"なまえ wo いれて ね.\");
    } else {
        say(\"よおこそ,\", namae, \"! いま wa\", time());
    }
}

fn plus() {
    n += 1;
    say(\"n =\", n);
}

fn reset() {
    n = 0;
    clear();
}
";

#[cfg(test)]
mod tests {
    use super::*;

    fn files(p: &str) -> Option<Vec<u8>> {
        match p {
            "\\start.gpxv" => Some(SAMPLE_GPXV.as_bytes().to_vec()),
            "\\start.xal" => Some(SAMPLE_XAL.as_bytes().to_vec()),
            "\\start.xv" => Some(SAMPLE_XV.as_bytes().to_vec()),
            "\\moon.vpr" => Some(vpr::sample_moon()),
            "\\sub\\a.gpxv" => Some(b"= A\n@ ../moon.vpr\n-> back | ../start.gpxv\n~xv s.xv\n[] go | go".to_vec()),
            "\\sub\\s.xv" => Some(b"fn go() { goto(\"../start.gpxv\"); }".to_vec()),
            "\\bad.xv" => Some(b"let = ;".to_vec()),
            "\\loop.xv" => Some(b"while (true) {}".to_vec()),
            "\\t.txt" => Some("# not heading\n\n~title no\n".as_bytes().to_vec()),
            _ => None,
        }
    }

    fn ctx() -> Ctx {
        Ctx { time: "07:052:031".to_string(), date: "とおれき 2045".to_string(), seed: 5 }
    }

    fn perms() -> Perms {
        Perms { scripts: true, images: true }
    }

    #[test]
    fn paths() {
        assert_eq!(resolve("/a", "b.vpr"), "/a/b.vpr");
        assert_eq!(resolve("", "b.vpr"), "/b.vpr");
        assert_eq!(resolve("/a/b", "../c.xv"), "/a/c.xv");
        assert_eq!(resolve("/a", "/x/./y"), "/x/y");
        assert_eq!(resolve("/a", "../../../z"), "/z");
        assert_eq!(dir_of("/a/b.gpxv"), "/a");
        assert_eq!(dir_of("/b.gpxv"), "");
        assert_eq!(fs_path("/a/b"), "\\a\\b");
        assert_eq!(from_fs("\\a\\b"), "/a/b");
        assert_eq!(url_path("file:///a/b.gpxv"), Some("/a/b.gpxv".to_string()));
        assert_eq!(url_path("https://x/"), None);
        assert_eq!(link_target("/a", "https://x.y/"), "https://x.y/");
        assert_eq!(link_target("/a", "b.gpxv"), "file:///a/b.gpxv");
        assert_eq!(kind_of("/a/B.GPXV"), Kind::Gpxv);
        assert_eq!(kind_of("/a.vpr"), Kind::Vpr);
        assert_eq!(kind_of("/a.txt"), Kind::Other);
    }

    #[test]
    fn syntax_each_line_kind() {
        let src = "~title T\n~accent 1 2 3\n~dark\n= H\n== H2\n# H3\nbody {x}\n.. dim\n-> L | a.gpxv\n> L2 | https://x/\n[] B | f\n?? v | Lbl\n?? w\n@ i.vpr 50\n;; hidden\n\n--\n\\= literal\n~out\n";
        let d = parse(src, "/d", |_| None, true);
        assert_eq!(d.title.as_deref(), Some("T"));
        assert_eq!(d.accent, Some((1, 2, 3)));
        assert_eq!(d.dark, Some(true));
        assert_eq!(
            d.nodes,
            alloc::vec![
                Node::Heading("H".into()),
                Node::Heading("H2".into()),
                Node::Heading("H3".into()),
                Node::Text("body {x}".into()),
                Node::Dim("dim".into()),
                Node::Link("L".into(), "file:///d/a.gpxv".into()),
                Node::Link("L2".into(), "https://x/".into()),
                Node::Button("B".into(), "f".into()),
                Node::Input("v".into(), "Lbl".into()),
                Node::Input("w".into(), "".into()),
                Node::Image("/d/i.vpr".into(), 50),
                Node::Gap,
                Node::Gap,
                Node::Text("= literal".into()),
                Node::Out,
            ]
        );
        assert!(d.warns.is_empty(), "{:?}", d.warns);
    }

    #[test]
    fn old_site_format_still_works() {
        // sites_tr.rs / web.rs の書き方 (# 見出し / > ラベル | URL / 空行) は、そのまま読める
        let d = parse("# T\nbody\n\n> go | https://gov.sl/life\n", "", |_| None, false);
        assert_eq!(d.nodes.len(), 4);
        assert_eq!(d.nodes[3], Node::Link("go".into(), "https://gov.sl/life".into()));
    }

    #[test]
    fn sample_page_loads_and_runs() {
        let mut p = Page::load("/start.gpxv", &perms(), &ctx(), files);
        assert!(p.err.is_none(), "{:?}", p.err);
        assert!(p.doc.warns.is_empty(), "{:?}", p.doc.warns);
        assert_eq!(p.title(), "Gakujab (gpxv) no みほん");
        assert!(p.images.contains_key("/moon.vpr"));
        // ~xal の中身が差し込まれている
        let rows = p.rows(&ctx(), 48);
        assert!(rows.iter().any(|r| r.text.contains("ファイル no しゅるい")));
        assert!(rows.iter().any(|r| r.kind == RowKind::Image && r.img.is_some()));
        assert!(rows.iter().any(|r| r.kind == RowKind::Button && r.url == "xv:plus"));
        assert!(rows.iter().any(|r| r.kind == RowKind::Input && r.url == "in:namae"));
        assert!(rows.iter().any(|r| r.text.contains("いま no かず: 0")));
        assert!(rows.iter().any(|r| r.text.contains("07:052:031")));

        // ボタン
        assert_eq!(p.press("plus", &ctx()), None);
        assert_eq!(p.press("plus", &ctx()), None);
        let rows = p.rows(&ctx(), 48);
        assert!(rows.iter().any(|r| r.text.contains("いま no かず: 2")), "{:?}", rows.iter().map(|r| &r.text).collect::<Vec<_>>());
        assert!(rows.iter().any(|r| r.text == "| n = 2"));

        // 入力 → スクリプトの変数
        p.set_input("namae", "とれき".to_string());
        p.press("aisatsu", &ctx());
        let rows = p.rows(&ctx(), 48);
        assert!(rows.iter().any(|r| r.text.contains("よおこそ, とれき ! いま wa 07:052:031")), "{:?}", rows.iter().map(|r| &r.text).collect::<Vec<_>>());
        p.press("reset", &ctx());
        assert!(p.rows(&ctx(), 48).iter().any(|r| r.text.contains("いま no かず: 0")));
    }

    #[test]
    fn relative_paths_and_goto() {
        let mut p = Page::load("/sub/a.gpxv", &perms(), &ctx(), files);
        assert!(p.images.contains_key("/moon.vpr"), "{:?}", p.doc.warns);
        let rows = p.rows(&ctx(), 48);
        assert!(rows.iter().any(|r| r.url == "file:///start.gpxv"));
        assert_eq!(p.press("go", &ctx()), Some("file:///start.gpxv".to_string()));
    }

    #[test]
    fn permissions_off() {
        let off = Perms { scripts: false, images: false };
        let p = Page::load("/start.gpxv", &off, &ctx(), files);
        assert!(p.vm.is_none() && p.images.is_empty());
        let rows = p.rows(&ctx(), 48);
        assert!(!rows.iter().any(|r| matches!(r.kind, RowKind::Button | RowKind::Input | RowKind::Image)));
        assert!(rows.iter().any(|r| r.text.contains("ゆるされていない")));
    }

    #[test]
    fn errors_are_shown_not_fatal() {
        let p = Page::load("/nope.gpxv", &perms(), &ctx(), files);
        assert_eq!(p.rows(&ctx(), 40)[0].text, "404");
        let p = Page::load("/bad.xv", &perms(), &ctx(), files);
        assert!(p.rows(&ctx(), 60).iter().any(|r| r.text.starts_with("xv えらあ: bad.xv")));
        let p = Page::load("/loop.xv", &perms(), &ctx(), files);
        assert!(p.err.as_deref().unwrap_or("").contains("むげん"));
        let p = Page::load("/t.txt", &perms(), &ctx(), files);
        // テキストは書き方を解釈しない
        assert!(p.doc.nodes.contains(&Node::Text("# not heading".into())));
        assert!(p.doc.nodes.contains(&Node::Text("~title no".into())));
    }

    #[test]
    fn vpr_and_xv_files_open_directly() {
        let p = Page::load("/moon.vpr", &perms(), &ctx(), files);
        assert!(p.rows(&ctx(), 48).iter().any(|r| r.kind == RowKind::Image));
        let p = Page::load("/start.xv", &perms(), &ctx(), files);
        assert!(p.vm.is_some() && p.err.is_none());
    }

    #[test]
    fn xal_includes_cannot_recurse_forever() {
        fn rec(p: &str) -> Option<Vec<u8>> {
            match p {
                "\\a.xal" => Some(b"~xal a.xal\nx".to_vec()),
                "\\r.gpxv" => Some(b"~xal a.xal".to_vec()),
                _ => None,
            }
        }
        let p = Page::load("/r.gpxv", &perms(), &ctx(), rec);
        assert!(p.doc.nodes.len() < 50);
        // .xal の中の ~ は指示ではなく本文
        assert!(p.doc.nodes.contains(&Node::Text("~xal a.xal".into())));
    }

    #[test]
    fn unknown_variable_stays_visible() {
        let p = Page::load("/start.gpxv", &perms(), &ctx(), files);
        assert_eq!(p.fill("a {zzz} b {TIME} {", &ctx()), "a {zzz} b 07:052:031 {");
    }
}
