//! Diijang — Lunade OS 内蔵ブラウザの中身 (タブ・履歴・ブックマーク・検索・サイトデータ)。
//!
//! https://toreki.kgar.f5.si/diijang/ の仕組み (diijang:// の特殊ページ、https://ホスト/スラッグ の
//! 架空ネットワーク、Hengonsha 検索) を 8x8 ビットマップ表示向けに作り直したもの。
//! 画面に出す文字はすべて東暦日本語 (ひらがな + ラテン文字、漢字なし) で書く。
//!
//! 描画は持たない。`build_rows` が「何行目に何を出すか」を返し、描画とクリック判定は main.rs が行う。

use crate::cfg;
use crate::gpxv;
use crate::lang::{self, K};
use crate::net;
use crate::portal;
use crate::sites_tr;
use crate::vpr;
use crate::xv;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

const COMB: char = '\u{300}'; // 曖昧母音の結合斜線 (幅を取らない)

pub const HOME: &str = "diijang://newtab";
pub const HISTORY: &str = "diijang://history";
pub const BOOKMARKS: &str = "diijang://bookmarks";
pub const SETTINGS: &str = "diijang://settings";
pub const NET_IMG: &str = "diijang://netimg";
pub const BOARD: &str = "diijang://board";
pub const SEARCH_HOST: &str = "hengonsha.ch";

// ---- 画面の文言 ----
// 文言は lang.rs (東暦英語 / 東暦日本語 / 2026年の日本語)。サイトの中身は sites_tr.rs が翻訳を持つ。

pub fn tr(k: K) -> &'static str {
    lang::tr(k)
}

fn s_name(s: &Site) -> &'static str {
    sites_tr::site(s.host).map(|t| t.name).unwrap_or(s.name)
}
fn s_cat(s: &Site) -> &'static str {
    sites_tr::site(s.host).map(|t| t.cat).unwrap_or(s.cat)
}
fn s_desc(s: &Site) -> &'static str {
    sites_tr::site(s.host).map(|t| t.desc).unwrap_or(s.desc)
}
pub fn p_title(s: &Site, p: &Page) -> &'static str {
    sites_tr::page(s.host, p.slug).map(|t| t.title).unwrap_or(p.title)
}
fn p_body(s: &Site, p: &Page) -> &'static [&'static str] {
    sites_tr::page(s.host, p.slug).map(|t| t.body).unwrap_or(p.body)
}

// ---- サイトデータ ----

pub struct Page {
    pub slug: &'static str,
    pub title: &'static str,
    /// "# 見出し" / "> ラベル | URL" / "" (空行) / それ以外は本文。{TIME} {DATE} は現在の東暦に置き換わる
    pub body: &'static [&'static str],
}

pub struct Site {
    pub host: &'static str,
    pub name: &'static str,
    pub cat: &'static str,
    pub desc: &'static str,
    pub accent: (u8, u8, u8),
    pub pages: &'static [Page],
}

pub static SITES: [Site; 12] = [
    Site {
        host: "hengonsha.ch",
        name: "Hengonsha",
        cat: "けんさく",
        desc: "Uebu no ぜんぶ wo さがせる.",
        accent: (118, 85, 198),
        pages: &[Page {
            slug: "",
            title: "Hengonsha",
            body: &[
                "# Hengonsha",
                "Uebu no ぜんぶ wo さがせる けんさく Saito.",
                "ことば wo アドレスらん ni いれて Enter wo おす.",
                "",
                "> あたらしい Tabu | diijang://newtab",
            ],
        }],
    },
    Site {
        host: "gov.sl",
        name: "わおんじんこく せえふ",
        cat: "せえふ",
        desc: "わおんじんこく no まどぐち to くらし no おしらせ.",
        accent: (39, 116, 102),
        pages: &[
            Page {
                slug: "",
                title: "わおんじんこく せえふ こおほお",
                body: &[
                    "# わおんじんこく せえふ こおほお",
                    "わおんじんこく no ぎょおせえ no まどぐち to くらし no おしらせ wo のせる.",
                    "",
                    "> くらし no あんない | https://gov.sl/life",
                    "> つうがく あんない | https://school.sl/",
                    "> てんき | https://weather.sl/",
                    "> ひょおじゅんじ | https://time.net/",
                ],
            },
            Page {
                slug: "life",
                title: "くらし no あんない",
                body: &[
                    "# くらし no あんない",
                    "こおつう wa れんらくせん no あんない wo みる.",
                    "てんき wa きシょおちょお no Peeji wo みる.",
                    "じかん to こよみ wa ひょおじゅんじ no Peeji de たしかめる.",
                    "",
                    "> れんらくせん | https://ferry.sl/",
                    "> てんき | https://weather.sl/",
                    "> ひょおじゅんじ | https://time.net/",
                    "> せえふ no トップ | https://gov.sl/",
                ],
            },
        ],
    },
    Site {
        host: "press.sl",
        name: "わおん にっぽお",
        cat: "Nyuusu",
        desc: "くらし・こおつう・ぎじゅつ wo つたえる あさ no しんぶん.",
        accent: (189, 81, 47),
        pages: &[Page {
            slug: "",
            title: "わおん にっぽお",
            body: &[
                "# わおん にっぽお",
                "くらし・こおつう・ぎじゅつ wo つたえる あさ no しんぶん.",
                "",
                "> こおつう no おしらせ | https://ferry.sl/",
                "> ぎじゅつ no はなし | https://lunade.sl/",
                "> てんき | https://weather.sl/",
            ],
        }],
    },
    Site {
        host: "weather.sl",
        name: "わおんじんこく きシょおちょお",
        cat: "きシょお",
        desc: "てんき no かんそく to Midius no よほお.",
        accent: (82, 191, 206),
        pages: &[Page {
            slug: "",
            title: "わおんじんこく きシょおちょお",
            body: &[
                "# わおんじんこく きシょおちょお",
                "わおんじんこく no かんそく to Midius no よほお wo しらせる.",
                "いま no とおれき: {DATE}",
                "いま no じこく: {TIME}",
                "",
                "> ひょおじゅんじ | https://time.net/",
                "> くらし no あんない | https://gov.sl/life",
            ],
        }],
    },
    Site {
        host: "time.net",
        name: "WST-TIME",
        cat: "じかん・こよみ",
        desc: "じかん to こよみ no さんシょお (とおれき ひょおじゅんじ).",
        accent: (142, 214, 237),
        pages: &[
            Page {
                slug: "",
                title: "WST-TIME",
                body: &[
                    "# WST-TIME",
                    "とおれき ひょおじゅんじ (WST) no じこく to こよみ.",
                    "",
                    "いま: {TIME}",
                    "ひづけ: {DATE}",
                    "",
                    "1にち = 29じ, 1じ = 145ふん, 1ふん = 145びょお.",
                    "1しゅう = 7にち (てん ち じん わ シゅん りつ すい).",
                    "",
                    "> こよみ no みかた | https://time.net/calendar",
                ],
            },
            Page {
                slug: "calendar",
                title: "こよみ no みかた",
                body: &[
                    "# こよみ no みかた",
                    "1ねん wa 15かげつ. 1がつ wa 31にち, 3がつ wa 33にち, 6がつ wa 34にち,",
                    "10がつ wa 19にち, ほか wa 35にち.",
                    "Lunade OS no とけえ Apuri de いま no じかん wo みれる.",
                    "",
                    "> WST-TIME no トップ | https://time.net/",
                ],
            },
        ],
    },
    Site {
        host: "lunade.sl",
        name: "Lunade Haifu Sentaa",
        cat: "Sofuto",
        desc: "Lunade OS no こおしん じょおほお to こおかい はいふぶつ.",
        accent: (72, 79, 186),
        pages: &[
            Page {
                slug: "",
                title: "Lunade Haifu Sentaa",
                body: &[
                    "# Lunade Haifu Sentaa",
                    "Lunade OS no こおしん じょおほお to こおかい はいふぶつ wo のせる.",
                    "",
                    "> この OS ni ついて | https://lunade.sl/about",
                    "> Monsanpasu | https://monsanpas.sl/",
                ],
            },
            Page {
                slug: "about",
                title: "この OS ni ついて",
                body: &[
                    "# Lunade OS",
                    "Lunade OS wa Monsanpasu ga つくる OS.",
                    "にほんご wa とおれき にほんご de うごく. F1 de にほんご to Eego wo きりかえる.",
                    "Fairu wa Fairu Apuri de よんで, Dokyumento de かいて F2 de ほぞん する.",
                    "",
                    "> Haifu Sentaa no トップ | https://lunade.sl/",
                ],
            },
        ],
    },
    Site {
        host: "monsanpas.sl",
        name: "Monsanpasu",
        cat: "きぎょお",
        desc: "わおんじんこく no IT きぎょおぐん.",
        accent: (49, 71, 138),
        pages: &[Page {
            slug: "",
            title: "Monsanpasu",
            body: &[
                "# Monsanpasu",
                "わおんじんこく no IT きぎょおぐん.",
                "",
                "> Lunade Haifu Sentaa | https://lunade.sl/",
            ],
        }],
    },
    Site {
        host: "kinome.org",
        name: "き no め ひゃっか",
        cat: "ひゃっかじてん",
        desc: "くらし no どおぐ・たんい・いきもの wo しらべる.",
        accent: (86, 119, 67),
        pages: &[Page {
            slug: "",
            title: "き no め ひゃっか",
            body: &[
                "# き no め ひゃっか",
                "くらし no どおぐ・たんい・いきもの wo しらべる ひゃっかじてん.",
                "",
                "> ことば wo さがす | https://hengonsha.ch/",
            ],
        }],
    },
    Site {
        host: "ferry.sl",
        name: "れんらくせん うんこお あんない",
        cat: "こおつう",
        desc: "れんらくせん no じこく to のりば no あんない.",
        accent: (67, 132, 145),
        pages: &[Page {
            slug: "",
            title: "れんらくせん うんこお あんない",
            body: &[
                "# れんらくせん うんこお あんない",
                "れんらくせん no じこく to のりば no あんない.",
                "じこく wa とおれき ひょおじゅんじ de みる.",
                "",
                "> ひょおじゅんじ | https://time.net/",
                "> わおん にっぽお | https://press.sl/",
            ],
        }],
    },
    Site {
        host: "table.sl",
        name: "まちかど しょくどお",
        cat: "くらし",
        desc: "きょお no こんだて to もちかえり no おしらせ.",
        accent: (170, 87, 68),
        pages: &[Page {
            slug: "",
            title: "まちかど しょくどお",
            body: &[
                "# まちかど しょくどお",
                "きょお no こんだて to もちかえり no おしらせ.",
                "",
                "> くらし no あんない | https://gov.sl/life",
            ],
        }],
    },
    Site {
        host: "signal.net",
        name: "ええせえ かいせん あんない",
        cat: "Nettowaaku",
        desc: "ええせえ つうしん no じょおきょお to せつぞく Gaido.",
        accent: (133, 217, 189),
        pages: &[Page {
            slug: "",
            title: "ええせえ かいせん あんない",
            body: &[
                "# ええせえ かいせん あんない",
                "ええせえ つうしん no じょおきょお to せつぞく Gaido.",
                "Lunade OS no Satelaito Apuri ni も じょおきょお ga でる.",
                "",
                "> Lunade Haifu Sentaa | https://lunade.sl/",
            ],
        }],
    },
    Site {
        host: "school.sl",
        name: "わおんじんこく つうがく あんない",
        cat: "がっこお",
        desc: "せえと むき no じゅぎょお よてえ to としょしつ kara no おしらせ.",
        accent: (75, 129, 134),
        pages: &[Page {
            slug: "",
            title: "わおんじんこく つうがく あんない",
            body: &[
                "# わおんじんこく つうがく あんない",
                "せえと むき no じゅぎょお よてえ to としょしつ kara no おしらせ.",
                "",
                "> せえふ no トップ | https://gov.sl/",
                "> ひょおじゅんじ | https://time.net/",
            ],
        }],
    },
];

pub fn site_by_host(host: &str) -> Option<&'static Site> {
    SITES.iter().find(|s| s.host == host)
}

fn lower(s: &str) -> String {
    s.chars().map(|c| c.to_ascii_lowercase()).collect()
}

// ---- アドレス ----

pub fn search_url(q: &str) -> String {
    format!("https://{}/?q={}", SEARCH_HOST, q)
}

/// アドレスらんの文字列 → URL。ホスト名ならそのサイトへ、そうでなければ検索
pub fn input_address(input: &str) -> String {
    let v = input.trim();
    if v.is_empty() {
        return HOME.to_string();
    }
    if matches!(v, HOME | HISTORY | BOOKMARKS | SETTINGS | NET_IMG | BOARD) {
        return v.to_string();
    }
    if v.starts_with("file://") {
        return v.to_string();
    }
    if !v.contains(' ') {
        let low = v.to_ascii_lowercase();
        if v.starts_with('/')
            || low.ends_with(".gpxv")
            || low.ends_with(".xal")
            || low.ends_with(".xv")
            || low.ends_with(".vpr")
        {
            let p = if v.starts_with('/') { v.to_string() } else { format!("/{}", v) };
            return format!("file://{}", p);
        }
    }
    let bare = v.trim_start_matches("https://").trim_start_matches("http://");
    let host = bare.split(['/', '?']).next().unwrap_or("");
    let clean_host = host.trim_start_matches("www.");
    if !v.contains(' ') && (site_by_host(clean_host).is_some() || portal::is_portal_host(clean_host)) {
        let rest = &bare[host.len()..];
        return format!("https://{}{}", clean_host, if rest.is_empty() { "/" } else { rest });
    }
    search_url(v)
}

struct Parsed<'a> {
    host: &'a str,
    path: &'a str,
    query: Option<&'a str>,
}

fn parse(url: &str) -> Option<Parsed<'_>> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let (hostpath, query) = match rest.split_once('?') {
        Some((a, b)) => (a, b.strip_prefix("q=")),
        None => (rest, None),
    };
    let (host, path) = match hostpath.split_once('/') {
        Some((h, p)) => (h, p.trim_end_matches('/')),
        None => (hostpath, ""),
    };
    Some(Parsed { host: host.trim_start_matches("www."), path, query })
}

pub fn title_for(url: &str) -> String {
    match url {
        HOME => return tr(K::WNewTab).to_string(),
        HISTORY => return tr(K::WHistory).to_string(),
        BOOKMARKS => return tr(K::WBookmarks).to_string(),
        SETTINGS => return tr(K::WSettings).to_string(),
        NET_IMG => return "Net Image".to_string(),
        BOARD => return "Toreki Board".to_string(),
        _ => {}
    }
    if let Some(fp) = gpxv::url_path(url) {
        return gpxv::file_name(&fp).to_string();
    }
    if let Some(p) = parse(url) {
        if portal::is_portal_host(p.host) {
            return portal::title_for(p.path);
        }
        if let Some(site) = site_by_host(p.host) {
            if p.host == SEARCH_HOST {
                if let Some(q) = p.query {
                    return format!("{} - Hengonsha", q);
                }
            }
            if let Some(page) = site.pages.iter().find(|pg| pg.slug == p.path) {
                return p_title(site, page).to_string();
            }
            return "404".to_string();
        }
    }
    tr(K::WError).to_string()
}

// ---- ブラウザの状態 ----

#[derive(Clone)]
pub struct Tab {
    pub entries: Vec<String>,
    pub cursor: usize,
}

impl Tab {
    fn new(url: &str) -> Self {
        Self { entries: vec![url.to_string()], cursor: 0 }
    }
}

pub struct Browser {
    pub tabs: Vec<Tab>,
    pub cur: usize,
    pub history: Vec<String>, // 新しい順
    pub bookmarks: Vec<String>,
    pub dark: bool,
    pub page: Option<gpxv::Page>,
    pub net_server: String,
    pub net_query: String,
    pub net_status: String,
    pub net_results: Vec<(String, String)>,
    pub net_img: Option<Rc<vpr::Image>>,
    pub net_img_path: String,
    pub world: Option<net::WorldFeed>,
    pub world_status: String,
    pub board_author: String,
    pub board_msg: String,
}

pub const MAX_TABS: usize = 6;

impl Browser {
    pub fn new() -> Self {
        Self {
            tabs: vec![Tab::new(HOME)],
            cur: 0,
            history: Vec::new(),
            bookmarks: Vec::new(),
            dark: false,
            page: None,
            net_server: String::from(cfg::DEFAULT_NET_SERVER),
            net_query: String::from("moon"),
            net_status: String::from("Ready (run server/lunade-net-bridge.mjs)"),
            net_results: Vec::new(),
            net_img: None,
            net_img_path: String::new(),
            world: None,
            world_status: String::from("Offline (press Sync)"),
            board_author: String::from("りつと"),
            board_msg: String::new(),
        }
    }

    pub fn tab_title(&self, i: usize) -> String {
        let u = &self.tabs[i].entries[self.tabs[i].cursor];
        if i == self.cur {
            if let Some(pg) = &self.page {
                if gpxv::url_path(u).as_deref() == Some(pg.path.as_str()) {
                    let t = pg.title();
                    if !t.is_empty() {
                        return t;
                    }
                }
            }
        }
        title_for(u)
    }

    #[allow(dead_code)]
    pub fn sync_page(&mut self, perms: &gpxv::Perms, ctx: &Ctx, load: gpxv::Loader, force: bool) {
        self.sync_page_with(perms, ctx, load, force, None);
    }

    pub fn sync_page_with(
        &mut self,
        perms: &gpxv::Perms,
        ctx: &Ctx,
        load: gpxv::Loader,
        force: bool,
        bridge: Option<&mut dyn xv::Bridge>,
    ) {
        let Some(path) = gpxv::url_path(self.url()) else {
            self.page = None;
            return;
        };
        if !force {
            if let Some(pg) = &self.page {
                if pg.path == path && pg.scripts_on == perms.scripts && pg.images_on == perms.images {
                    return;
                }
            }
        }
        self.page = Some(gpxv::Page::load_with(&path, perms, ctx, load, bridge));
    }

    pub fn url(&self) -> &str {
        let t = &self.tabs[self.cur];
        &t.entries[t.cursor]
    }

    fn record(&mut self, url: &str) {
        if url.starts_with("diijang://") || self.history.first().map(|s| s.as_str()) == Some(url) {
            return;
        }
        self.history.insert(0, url.to_string());
        self.history.truncate(100);
    }

    /// URL を開く。diijang://set/... と diijang://clear-history は操作として扱い、履歴には積まない
    pub fn navigate(&mut self, url: &str) {
        match url {
            "diijang://set/light" => {
                self.dark = false;
                return;
            }
            "diijang://set/dark" => {
                self.dark = true;
                return;
            }
            "diijang://clear-history" => {
                self.history.clear();
                return;
            }
            _ => {}
        }
        let tab = &mut self.tabs[self.cur];
        if tab.entries[tab.cursor] != url {
            tab.entries.truncate(tab.cursor + 1);
            tab.entries.push(url.to_string());
            tab.cursor += 1;
        }
        self.record(url);
    }

    pub fn new_tab(&mut self) {
        if self.tabs.len() < MAX_TABS {
            self.tabs.push(Tab::new(HOME));
            self.cur = self.tabs.len() - 1;
        }
    }

    pub fn close_tab(&mut self, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        if self.tabs.len() == 1 {
            self.tabs[0] = Tab::new(HOME);
            self.cur = 0;
            return;
        }
        self.tabs.remove(i);
        if self.cur >= self.tabs.len() || i < self.cur {
            self.cur = self.cur.saturating_sub(1).min(self.tabs.len() - 1);
        }
    }

    pub fn step(&mut self, d: i32) {
        let tab = &mut self.tabs[self.cur];
        let c = tab.cursor as i32 + d;
        if c >= 0 && (c as usize) < tab.entries.len() {
            tab.cursor = c as usize;
        }
    }

    pub fn is_marked(&self) -> bool {
        let u = self.url();
        self.bookmarks.iter().any(|b| b == u)
    }

    pub fn toggle_mark(&mut self) {
        let u = self.url().to_string();
        if u.starts_with("diijang://") {
            return;
        }
        if let Some(i) = self.bookmarks.iter().position(|b| *b == u) {
            self.bookmarks.remove(i);
        } else {
            self.bookmarks.insert(0, u);
        }
    }
}

// ---- ページの行 ----

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum RowKind {
    Heading,
    Text,
    Dim,
    Link,
    Button,
    Input,
    Image,
    Gap,
}

#[derive(Clone, Debug)]
pub struct Row {
    pub kind: RowKind,
    pub text: String,
    pub url: String,
    pub aux: String,
    pub img: Option<Rc<vpr::Image>>,
    pub size: (i32, i32),
}

impl Row {
    pub fn new(kind: RowKind, text: &str, url: &str) -> Self {
        Self {
            kind,
            text: text.to_string(),
            url: url.to_string(),
            aux: String::new(),
            img: None,
            size: (0, 0),
        }
    }
}

pub struct Ctx {
    pub time: String, // 例 "07:052:031"
    pub date: String, // 例 "とおれき 2045 ねん 1 がつ 1 にち (てん)"
    pub seed: u32,
}

fn width(s: &str) -> usize {
    s.chars().filter(|c| *c != COMB).count()
}

/// 全角相当の文字を cols セルで折り返す (単語境界を優先、長すぎる語は途中で切る)
pub fn wrap(text: &str, cols: usize) -> Vec<String> {
    let cols = cols.max(4);
    let mut out = Vec::new();
    let mut line = String::new();
    for word in text.split(' ') {
        let mut w = word.to_string();
        while width(&w) > cols {
            if !line.is_empty() {
                out.push(core::mem::take(&mut line));
            }
            let mut head = String::new();
            let mut n = 0;
            let mut rest = String::new();
            for c in w.chars() {
                if n < cols || c == COMB {
                    head.push(c);
                    if c != COMB {
                        n += 1;
                    }
                } else {
                    rest.push(c);
                }
            }
            out.push(head);
            w = rest;
        }
        if line.is_empty() {
            line = w;
        } else if width(&line) + 1 + width(&w) <= cols {
            line.push(' ');
            line.push_str(&w);
        } else {
            out.push(core::mem::take(&mut line));
            line = w;
        }
    }
    out.push(line);
    out
}

pub fn push_text(rows: &mut Vec<Row>, kind: RowKind, text: &str, url: &str, cols: usize) {
    for l in wrap(text, cols) {
        rows.push(Row::new(kind, &l, url));
    }
}

fn fill(s: &str, ctx: &Ctx) -> String {
    s.replace("{TIME}", &ctx.time).replace("{DATE}", &ctx.date)
}

fn page_rows(rows: &mut Vec<Row>, site: &Site, page: &Page, ctx: &Ctx, cols: usize) {
    for line in p_body(site, page) {
        if let Some(h) = line.strip_prefix("# ") {
            push_text(rows, RowKind::Heading, &fill(h, ctx), "", cols * 2 / 3);
        } else if let Some(l) = line.strip_prefix("> ") {
            let (label, url) = l.rsplit_once(" | ").unwrap_or((l, HOME));
            push_text(rows, RowKind::Link, &format!("> {}", label), url, cols);
        } else if line.is_empty() {
            rows.push(Row::new(RowKind::Gap, "", ""));
        } else {
            push_text(rows, RowKind::Text, &fill(line, ctx), "", cols);
        }
    }
}

fn live_site_rows(rows: &mut Vec<Row>, host: &str, b: &Browser, cols: usize) {
    if !matches!(host, "weather.sl" | "press.sl" | "ferry.sl" | "signal.net" | "gov.sl") {
        return;
    }
    rows.push(Row::new(RowKind::Gap, "", ""));
    let Some(w) = &b.world else {
        push_text(rows, RowKind::Dim, &format!("[Live Hub] {}", b.world_status), "", cols);
        rows.push(Row::new(RowKind::Button, "Sync World Hub", "world:sync"));
        return;
    };

    match host {
        "weather.sl" => {
            push_text(rows, RowKind::Text, &format!("[Live #{}] {} ({}C)", w.tick_count, w.weather_cond, w.weather_temp), "", cols);
            push_text(rows, RowKind::Text, &format!("かぜ: {} / よほお: {}", w.weather_wind, w.weather_forecast), "", cols);
            push_text(rows, RowKind::Dim, &format!("こうしん: {}", w.last_updated), "", cols);
        }
        "press.sl" => {
            push_text(rows, RowKind::Text, &format!("[Live Nyuusu ({})]", w.news.len()), "", cols);
            for item in w.news.iter().take(6) {
                push_text(rows, RowKind::Text, &format!("* [{} {}] {}", item.time, item.source, item.title), "", cols);
                push_text(rows, RowKind::Dim, &format!("  {}", item.body), "", cols);
            }
        }
        "ferry.sl" => {
            push_text(rows, RowKind::Text, &format!("[Live] {}", w.ferry_status), "", cols);
            push_text(rows, RowKind::Text, &format!("ろせん: {} / つぎ: {}", w.ferry_route, w.ferry_next), "", cols);
            push_text(rows, RowKind::Dim, &format!("てんき: {} ({}C)", w.weather_cond, w.weather_temp), "", cols);
        }
        "signal.net" => {
            push_text(rows, RowKind::Text, &format!("[Live] かいせん: {}", w.signal_status), "", cols);
            push_text(rows, RowKind::Text, &format!("ちえん: {}ms / ノード: {}", w.signal_latency, w.signal_nodes), "", cols);
            push_text(rows, RowKind::Dim, &format!("Server: {}", b.net_server), "", cols);
        }
        "gov.sl" => {
            if let Some(motd) = w.kv_get("motd") {
                push_text(rows, RowKind::Text, &format!("[きょおの おしらせ] {}", motd), "", cols);
            }
            push_text(rows, RowKind::Dim, &format!("[ちゅうもくワールド] {}", w.spot), "", cols);
            push_text(rows, RowKind::Link, "> Toreki Live Board (diijang://board)", BOARD, cols);
        }
        _ => {}
    }
    rows.push(Row::new(RowKind::Button, "Sync World Hub", "world:sync"));
}

/// 検索: 空白区切りの全語が (ホスト名・サイト名・説明・題名・本文) に含まれるページ
pub fn search(q: &str) -> Vec<(&'static Site, &'static Page)> {
    let terms: Vec<String> = q.split_whitespace().map(lower).collect();
    if terms.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(i32, &'static Site, &'static Page)> = Vec::new();
    for site in SITES.iter() {
        for page in site.pages {
            // いまの言語の文面と、東暦日本語の原本の両方を探す
            let mut hay = lower(&format!(
                "{} {} {} {} {} {} {} {}",
                site.host,
                site.name,
                site.desc,
                site.cat,
                page.title,
                s_name(site),
                s_desc(site),
                p_title(site, page)
            ));
            for b in page.body.iter().chain(p_body(site, page).iter()) {
                hay.push(' ');
                hay.push_str(&lower(b));
            }
            if terms.iter().all(|t| hay.contains(t.as_str())) {
                let title = lower(&format!("{} {}", page.title, p_title(site, page)));
                let score = terms.iter().filter(|t| title.contains(t.as_str())).count() as i32;
                hits.push((score, site, page));
            }
        }
    }
    hits.sort_by(|a, b| b.0.cmp(&a.0));
    hits.into_iter().map(|(_, s, p)| (s, p)).collect()
}

pub fn page_url(site: &Site, page: &Page) -> String {
    format!("https://{}/{}", site.host, page.slug)
}

/// 現在の URL を表示用の行に展開する。戻り値は (行, アクセント色)
pub fn build_rows(url: &str, b: &Browser, ctx: &Ctx, cols: usize) -> (Vec<Row>, (u8, u8, u8)) {
    let mut rows = Vec::new();
    let neutral = (60, 100, 190);
    let gap = |rows: &mut Vec<Row>| rows.push(Row::new(RowKind::Gap, "", ""));
    let list_urls = |rows: &mut Vec<Row>, items: &[String]| {
        for u in items.iter().take(40) {
            push_text(rows, RowKind::Link, &format!("> {}", title_for(u)), u, cols);
            push_text(rows, RowKind::Dim, &format!("  {}", u), "", cols);
        }
    };
    match url {
        HOME => {
            push_text(&mut rows, RowKind::Heading, "Diijang", "", cols * 2 / 3);
            push_text(&mut rows, RowKind::Dim, tr(K::WSearchHelp), "", cols);
            gap(&mut rows);
            if let Some(w) = &b.world {
                push_text(
                    &mut rows,
                    RowKind::Text,
                    &format!(
                        "[Live #{}] {} {}C | {}",
                        w.tick_count, w.weather_cond, w.weather_temp, w.field("news")
                    ),
                    "",
                    cols,
                );
                push_text(
                    &mut rows,
                    RowKind::Dim,
                    &format!("  ferry: {} ({}) | signal: {}", w.ferry_status, w.ferry_next, w.signal_status),
                    "",
                    cols,
                );
            } else {
                push_text(&mut rows, RowKind::Dim, &format!("[World Hub] {}", b.world_status), "", cols);
            }
            rows.push(Row::new(RowKind::Button, "Sync World Hub", "world:sync"));
            gap(&mut rows);
            push_text(&mut rows, RowKind::Link, "> Toreki Live Board (diijang://board)", BOARD, cols);
            push_text(&mut rows, RowKind::Link, "> World Portal (toreki.kgar.f5.si)", "https://toreki.kgar.f5.si/", cols);
            push_text(&mut rows, RowKind::Link, "> Net Image Fetcher (diijang://netimg)", NET_IMG, cols);
            push_text(&mut rows, RowKind::Link, "> start.gpxv (Gakujab)", "file:///start.gpxv", cols);
            gap(&mut rows);
            push_text(&mut rows, RowKind::Text, tr(K::WQuick), "", cols);
            for s in SITES.iter() {
                push_text(&mut rows, RowKind::Link, &format!("> {}", s_name(s)), &format!("https://{}/", s.host), cols);
                push_text(&mut rows, RowKind::Dim, &format!("  {}", s_desc(s)), "", cols);
            }
            return (rows, neutral);
        }
        BOARD => {
            push_text(&mut rows, RowKind::Heading, "Toreki Live Board", "", cols * 2 / 3);
            push_text(
                &mut rows,
                RowKind::Dim,
                &format!("Hub: {} | {}", b.net_server, b.world_status),
                "",
                cols,
            );
            gap(&mut rows);
            if let Some(w) = &b.world {
                push_text(
                    &mut rows,
                    RowKind::Text,
                    &format!(
                        "いま: {} {}C ({}) | れんらくせん: {} (つぎ {})",
                        w.weather_cond, w.weather_temp, w.weather_wind, w.ferry_status, w.ferry_next
                    ),
                    "",
                    cols,
                );
                push_text(&mut rows, RowKind::Dim, &format!("ちゅうもく: {} | こうしん: {}", w.spot, w.last_updated), "", cols);
                gap(&mut rows);
            }
            rows.push(Row {
                kind: RowKind::Input,
                text: String::from("Author:"),
                url: String::from("in:board_author"),
                aux: b.board_author.clone(),
                img: None,
                size: (0, 0),
            });
            rows.push(Row {
                kind: RowKind::Input,
                text: String::from("Message:"),
                url: String::from("in:board_msg"),
                aux: b.board_msg.clone(),
                img: None,
                size: (0, 0),
            });
            rows.push(Row::new(RowKind::Button, "Post (とうこう)", "world:post"));
            rows.push(Row::new(RowKind::Button, "Sync (こうしん)", "world:sync"));
            rows.push(Row::new(RowKind::Button, "Server Tick (ていきこうしん)", "world:tick"));
            gap(&mut rows);
            if let Some(w) = &b.world {
                push_text(&mut rows, RowKind::Text, &format!("Messages ({}):", w.board.len()), "", cols);
                for post in &w.board {
                    push_text(
                        &mut rows,
                        RowKind::Text,
                        &format!("[{} / {}] {}: {}", post.time, post.via, post.author, post.message),
                        "",
                        cols,
                    );
                }
            } else {
                push_text(&mut rows, RowKind::Dim, "No cached board yet. Press Sync.", "", cols);
            }
            return (rows, (54, 122, 186));
        }
        NET_IMG => {
            push_text(&mut rows, RowKind::Heading, "Net Image Fetcher", "", cols * 2 / 3);
            push_text(&mut rows, RowKind::Dim, "Fetch images from internet via Node.js bridge (.vpr)", "", cols);
            gap(&mut rows);
            rows.push(Row {
                kind: RowKind::Input,
                text: String::from("Server:"),
                url: String::from("in:net_server"),
                aux: b.net_server.clone(),
                img: None,
                size: (0, 0),
            });
            rows.push(Row {
                kind: RowKind::Input,
                text: String::from("Query/URL:"),
                url: String::from("in:net_query"),
                aux: b.net_query.clone(),
                img: None,
                size: (0, 0),
            });
            rows.push(Row::new(RowKind::Button, "Search Images", "net:search"));
            rows.push(Row::new(RowKind::Button, "Fetch Direct URL", "net:fetch"));
            push_text(&mut rows, RowKind::Dim, &format!("Status: {}", b.net_status), "", cols);
            if let Some(img) = &b.net_img {
                gap(&mut rows);
                if !b.net_img_path.is_empty() {
                    push_text(&mut rows, RowKind::Link, &format!("> Saved: {} (open)", b.net_img_path), &format!("file://{}", gpxv::from_fs(&b.net_img_path)), cols);
                }
                let max_w = (cols * 8 * 2).min(480) as i32;
                let (dw, dh) = if img.w as i32 > max_w {
                    (max_w, (img.h as i32 * max_w / img.w as i32).max(1))
                } else {
                    (img.w as i32, img.h as i32)
                };
                rows.push(Row { kind: RowKind::Image, text: String::new(), url: String::new(), aux: String::new(), img: Some(img.clone()), size: (dw, dh) });
            }
            if !b.net_results.is_empty() {
                gap(&mut rows);
                push_text(&mut rows, RowKind::Text, "Search results (click to fetch & save):", "", cols);
                for (i, (title, _)) in b.net_results.iter().enumerate() {
                    push_text(&mut rows, RowKind::Link, &format!("> [{}] {}", i + 1, title), &format!("diijang://netpick/{}", i), cols);
                }
            }
            return (rows, (46, 130, 178));
        }
        HISTORY => {
            push_text(&mut rows, RowKind::Heading, tr(K::WHistory), "", cols * 2 / 3);
            if b.history.is_empty() {
                push_text(&mut rows, RowKind::Dim, tr(K::WEmpty), "", cols);
            } else {
                push_text(&mut rows, RowKind::Link, &format!("> {}", tr(K::WClear)), "diijang://clear-history", cols);
                gap(&mut rows);
                list_urls(&mut rows, &b.history);
            }
            return (rows, neutral);
        }
        BOOKMARKS => {
            push_text(&mut rows, RowKind::Heading, tr(K::WBookmarks), "", cols * 2 / 3);
            if b.bookmarks.is_empty() {
                push_text(&mut rows, RowKind::Dim, tr(K::WEmpty), "", cols);
            } else {
                list_urls(&mut rows, &b.bookmarks);
            }
            return (rows, neutral);
        }
        SETTINGS => {
            push_text(&mut rows, RowKind::Heading, tr(K::WSettings), "", cols * 2 / 3);
            push_text(&mut rows, RowKind::Text, tr(K::WAppearance), "", cols);
            let (l, d) = if b.dark { ("  ", "* ") } else { ("* ", "  ") };
            push_text(&mut rows, RowKind::Link, &format!("{}{}", l, tr(K::WLight)), "diijang://set/light", cols);
            push_text(&mut rows, RowKind::Link, &format!("{}{}", d, tr(K::WDark)), "diijang://set/dark", cols);
            return (rows, neutral);
        }
        _ => {}
    }

    if let Some(fp) = gpxv::url_path(url) {
        if let Some(pg) = &b.page {
            if pg.path == fp {
                return (pg.rows(ctx, cols), pg.doc.accent.unwrap_or(neutral));
            }
        }
        push_text(&mut rows, RowKind::Heading, gpxv::file_name(&fp), "", cols * 2 / 3);
        push_text(&mut rows, RowKind::Dim, url, "", cols);
        return (rows, neutral);
    }

    let Some(p) = parse(url) else {
        push_text(&mut rows, RowKind::Heading, tr(K::WError), "", cols * 2 / 3);
        push_text(&mut rows, RowKind::Text, tr(K::WPageError), "", cols);
        push_text(&mut rows, RowKind::Link, &format!("> {}", tr(K::WNewTab)), HOME, cols);
        return (rows, (190, 70, 70));
    };
    if portal::is_portal_host(p.host) {
        let (mut prows, paccent) = portal::build_rows(p.path, cols);
        if let Some(w) = &b.world {
            let mut banner = Vec::new();
            push_text(
                &mut banner,
                RowKind::Dim,
                &format!("[Live Hub #{}] {} {}C | {}", w.tick_count, w.weather_cond, w.weather_temp, w.spot),
                "",
                cols,
            );
            push_text(&mut banner, RowKind::Link, "> Live Board (diijang://board)", BOARD, cols);
            banner.push(Row::new(RowKind::Gap, "", ""));
            banner.extend(prows);
            prows = banner;
        }
        return (prows, paccent);
    }
    let Some(site) = site_by_host(p.host) else {
        push_text(&mut rows, RowKind::Heading, tr(K::WError), "", cols * 2 / 3);
        push_text(&mut rows, RowKind::Text, tr(K::WDnsError), "", cols);
        push_text(&mut rows, RowKind::Dim, p.host, "", cols);
        push_text(&mut rows, RowKind::Link, &format!("> {}", tr(K::WNewTab)), HOME, cols);
        return (rows, (190, 70, 70));
    };

    // Hengonsha の検索結果 (通常サイト + World Portal 49サイト)
    if p.host == SEARCH_HOST && p.path.is_empty() {
        if let Some(q) = p.query.filter(|q| !q.trim().is_empty()) {
            let hits = search(q);
            let terms: Vec<String> = q.split_whitespace().map(lower).collect();
            let phits = portal::search_hits(&terms);
            let total = hits.len() + phits.len();
            push_text(&mut rows, RowKind::Heading, &format!("{} - Hengonsha", q), "", cols * 2 / 3);
            push_text(&mut rows, RowKind::Dim, &lang::results_text(total), "", cols);
            gap(&mut rows);
            if total == 0 {
                push_text(&mut rows, RowKind::Text, tr(K::WNoResult), "", cols);
            }
            for (s, pg) in hits.iter().take(20) {
                let u = page_url(s, pg);
                push_text(&mut rows, RowKind::Link, &format!("> {}", p_title(s, pg)), &u, cols);
                push_text(&mut rows, RowKind::Dim, &format!("  {} - {}", s.host, s_desc(s)), "", cols);
            }
            for (_, title, u, desc) in phits.iter().take(20) {
                push_text(&mut rows, RowKind::Link, &format!("> {}", title), u, cols);
                push_text(&mut rows, RowKind::Dim, &format!("  toreki.kgar.f5.si - {}", desc), "", cols);
            }
            return (rows, site.accent);
        }
    }

    match site.pages.iter().find(|pg| pg.slug == p.path) {
        Some(page) => {
            page_rows(&mut rows, site, page, ctx, cols);
            if page.slug.is_empty() {
                live_site_rows(&mut rows, site.host, b, cols);
            }
            gap(&mut rows);
            if !page.slug.is_empty() || site.pages.len() > 1 {
                push_text(&mut rows, RowKind::Link, &format!("> {}", tr(K::WVisit)), &format!("https://{}/", site.host), cols);
            }
            push_text(&mut rows, RowKind::Dim, &format!("{} - {}", site.host, s_cat(site)), "", cols);
        }
        None => {
            push_text(&mut rows, RowKind::Heading, "404", "", cols * 2 / 3);
            push_text(&mut rows, RowKind::Text, tr(K::WPageError), "", cols);
            push_text(&mut rows, RowKind::Link, &format!("> {}", tr(K::WVisit)), &format!("https://{}/", site.host), cols);
        }
    }
    (rows, site.accent)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> Ctx {
        Ctx { time: "00:000:000".to_string(), date: "とおれき 2045 ねん 1 がつ 1 にち".to_string(), seed: 1 }
    }

    #[test]
    fn navigation_and_history() {
        let mut b = Browser::new();
        b.navigate("https://gov.sl/");
        b.navigate("https://gov.sl/life");
        assert_eq!(b.url(), "https://gov.sl/life");
        b.step(-1);
        assert_eq!(b.url(), "https://gov.sl/");
        b.navigate("https://time.net/"); // 進む履歴を捨てる
        assert_eq!(b.tabs[0].entries.len(), 3);
        assert_eq!(b.history[0], "https://time.net/");
        b.toggle_mark();
        assert!(b.is_marked());
        b.navigate("diijang://set/dark");
        assert!(b.dark && b.url() == "https://time.net/");
    }

    #[test]
    fn tabs() {
        let mut b = Browser::new();
        b.new_tab();
        b.new_tab();
        assert_eq!((b.tabs.len(), b.cur), (3, 2));
        b.close_tab(0);
        assert_eq!((b.tabs.len(), b.cur), (2, 1));
        b.close_tab(1);
        b.close_tab(0);
        assert_eq!(b.tabs.len(), 1);
    }

    #[test]
    fn address() {
        assert_eq!(input_address(""), HOME);
        assert_eq!(input_address("gov.sl"), "https://gov.sl/");
        assert_eq!(input_address("https://gov.sl/life"), "https://gov.sl/life");
        assert_eq!(input_address("てんき"), "https://hengonsha.ch/?q=てんき");
        assert_eq!(input_address("diijang://history"), HISTORY);
    }

    // 言語は全体で 1 つ (lang::set) なので、言語ごとに切り替えて確かめる。`cargo test -- --test-threads=1` で走らせる。
    #[test]
    fn rows_and_search() {
        for l in lang::ALL {
            lang::set(l);
            let b = Browser::new();
            let (rows, _) = build_rows(HOME, &b, &ctx(), 80);
            assert!(rows.iter().filter(|r| r.kind == RowKind::Link).count() >= 12);
            let (rows, _) = build_rows("https://hengonsha.ch/?q=てんき", &b, &ctx(), 80);
            assert!(rows.iter().any(|r| r.url == "https://weather.sl/"), "{:?} {:?}", l, rows);
            let (rows, _) = build_rows("https://hengonsha.ch/?q=zzzz", &b, &ctx(), 80);
            assert!(rows.iter().any(|r| r.text == tr(K::WNoResult)));
            let (rows, _) = build_rows("https://time.net/", &b, &ctx(), 80);
            assert!(rows.iter().any(|r| r.text.contains("00:000:000")), "{:?}", l);
            let (rows, _) = build_rows("https://nowhere.xx/", &b, &ctx(), 80);
            assert_eq!(rows[0].text, tr(K::WError));
            let (rows, _) = build_rows("https://gov.sl/nope", &b, &ctx(), 80);
            assert_eq!(rows[0].text, "404");
        }
    }

    #[test]
    fn search_in_each_language() {
        lang::set(lang::Lang::EcEn);
        assert!(search("wedar").iter().any(|(s, _)| s.host == "weather.sl"));
        lang::set(lang::Lang::Ja2026);
        assert!(search("天気").iter().any(|(s, _)| s.host == "weather.sl"));
        lang::set(lang::Lang::EcJa);
        assert!(search("てんき").iter().any(|(s, _)| s.host == "weather.sl"));
    }

    #[test]
    fn every_link_resolves() {
        // データ内のリンク先がすべて実在するか (3 言語とも)
        for l in lang::ALL {
            lang::set(l);
            let b = Browser::new();
            for s in SITES.iter() {
                for pg in s.pages {
                    let (rows, _) = build_rows(&page_url(s, pg), &b, &ctx(), 80);
                    for r in rows.iter().filter(|r| r.kind == RowKind::Link) {
                        let (rr, _) = build_rows(&r.url, &b, &ctx(), 80);
                        assert!(rr[0].text != tr(K::WError) && rr[0].text != "404", "broken link {} on {}", r.url, s.host);
                    }
                }
            }
        }
    }

    #[test]
    fn wrap_basic() {
        let w = wrap("aaa bbb ccc", 7);
        assert_eq!(w, vec!["aaa bbb", "ccc"]);
        let w = wrap("abcdefghij", 4);
        assert_eq!(w, vec!["abcd", "efgh", "ij"]);
        assert!(wrap("x", 10).len() == 1);
    }
}
