//! Lunade OS の設定 (ESP の `\lunade.cfg`)。
//!
//! 1 行に 1 つ `key=value`。`#` で始まる行は注釈。知らないキーは読み飛ばす (新しい版で足した項目が
//! 古い版を壊さない)。
//!
//! 「起動のたびにセットアップから始まる」ことがないように、次の 3 つで守る。
//! - 一番大事な `lang=` を先頭に書く。
//! - 末尾に注釈の詰め物 (PAD) を足す。ファイルの終わりが欠けても、欠けるのは詰め物だけ。
//! - 読む側は、値が欠けていても (`lang=ja-202`) 1 つに決まれば読む (`lang::Lang::from_code`)。

use crate::lang::Lang;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub const PATH: &str = "\\lunade.cfg";

/// ブックマークの最大数 (設定ファイルを大きくしすぎない)
pub const MAX_BOOKMARKS: usize = 20;

/// 「はじめの ページ」の候補 (空 = あたらしい Tabu)。設定ファイルには好きな URL を書いてもよい
pub const HOME_PRESETS: [&str; 6] = [
    "",
    "https://hengonsha.ch/",
    "https://time.net/",
    "https://gov.sl/",
    "https://toreki.kgar.f5.si/",
    "file:///start.gpxv",
];

pub const DEFAULT_NET_SERVER: &str = "http://10.0.2.2:3456";

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// None = まだ選んでいない (初回起動 → セットアップから)
    pub lang: Option<Lang>,
    /// ナイトテーマ
    pub night: bool,
    /// Diijang を暗い見た目にする
    pub web_dark: bool,
    /// WST の時差 (時間, -4..=5)
    pub tz: i64,
    /// マウスカーソルの大きさ (1..=3 倍)
    pub cursor: u8,
    /// Diijang の ^ v ボタン 1 回で動く行数 (1..=12)
    pub scroll: u8,
    /// 新しい Tabu で最初に開く URL ("" なら Diijang のホーム)
    pub home: String,
    /// 起動したときに自動で開くアプリ (0 なし / 1 Diijang / 2 ぶんシょ / 3 Fairu)
    pub autostart: u8,
    /// 入力の初めのモード (0 ことばに合わせる / 1 にほんご / 2 英語)
    pub ime: u8,
    /// 画面の拡大率 (0 自動 / 1..=4)。次の起動から効く
    pub ui_scale: u8,
    /// .gpxv の中の xal-vagar (.xv) を動かしてよいか
    pub scripts: bool,
    /// .gpxv の中の画像 (.vpr) を出してよいか
    pub images: bool,
    /// Node.js ネット画像中継サーバーの URL
    pub net_server: String,
    pub bookmarks: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            lang: None,
            night: false,
            web_dark: false,
            tz: 0,
            cursor: 1,
            scroll: 3,
            home: String::new(),
            autostart: 0,
            ime: 0,
            ui_scale: 0,
            scripts: true,
            images: true,
            net_server: String::from(DEFAULT_NET_SERVER),
            bookmarks: Vec::new(),
        }
    }
}

fn b(v: bool) -> &'static str {
    if v {
        "1"
    } else {
        "0"
    }
}

fn parse_bool(v: &str) -> Option<bool> {
    match v.trim() {
        "1" | "true" | "on" | "yes" => Some(true),
        "0" | "false" | "off" | "no" => Some(false),
        _ => None,
    }
}

fn parse_int(v: &str, lo: i64, hi: i64) -> Option<i64> {
    v.trim().parse::<i64>().ok().map(|n| n.clamp(lo, hi))
}

/// 末尾に付ける詰め物 (注釈)。ファイルの終わりが欠けても設定は無傷で残る
const PAD: &str = "#--------------------------------------------------------------\n";

impl Settings {
    pub fn to_text(&self) -> String {
        let mut s = String::new();
        s.push_str("# Lunade OS settings (keep the first line: lang)\n");
        if let Some(l) = self.lang {
            s.push_str(&format!("lang={}\n", l.code()));
        }
        s.push_str(&format!("night={}\n", b(self.night)));
        s.push_str(&format!("webdark={}\n", b(self.web_dark)));
        s.push_str(&format!("tz={}\n", self.tz));
        s.push_str(&format!("cursor={}\n", self.cursor));
        s.push_str(&format!("scroll={}\n", self.scroll));
        s.push_str(&format!("autostart={}\n", self.autostart));
        s.push_str(&format!("ime={}\n", self.ime));
        s.push_str(&format!("uiscale={}\n", self.ui_scale));
        s.push_str(&format!("scripts={}\n", b(self.scripts)));
        s.push_str(&format!("images={}\n", b(self.images)));
        s.push_str(&format!("netserver={}\n", self.net_server.replace(['\n', '\r'], "")));
        s.push_str(&format!("home={}\n", self.home.replace(['\n', '\r'], "")));
        for u in self.bookmarks.iter().take(MAX_BOOKMARKS) {
            s.push_str(&format!("bm={}\n", u.replace(['\n', '\r'], "")));
        }
        s.push_str(PAD);
        s.push_str(PAD);
        s
    }

    pub fn parse(text: &str) -> Self {
        let mut st = Self::default();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else { continue };
            match k.trim() {
                "lang" => st.lang = Lang::from_code(v),
                "night" => st.night = parse_bool(v).unwrap_or(st.night),
                "webdark" => st.web_dark = parse_bool(v).unwrap_or(st.web_dark),
                "tz" => st.tz = parse_int(v, -4, 5).unwrap_or(st.tz),
                "cursor" => st.cursor = parse_int(v, 1, 3).map(|n| n as u8).unwrap_or(st.cursor),
                "scroll" => st.scroll = parse_int(v, 1, 12).map(|n| n as u8).unwrap_or(st.scroll),
                "autostart" => st.autostart = parse_int(v, 0, 3).map(|n| n as u8).unwrap_or(st.autostart),
                "ime" => st.ime = parse_int(v, 0, 2).map(|n| n as u8).unwrap_or(st.ime),
                "uiscale" => st.ui_scale = parse_int(v, 0, 4).map(|n| n as u8).unwrap_or(st.ui_scale),
                "scripts" => st.scripts = parse_bool(v).unwrap_or(st.scripts),
                "images" => st.images = parse_bool(v).unwrap_or(st.images),
                "netserver" => {
                    let u = v.trim();
                    if u.starts_with("http://") {
                        st.net_server = u.to_string();
                    }
                }
                "home" => st.home = v.trim().to_string(),
                "bm" => {
                    let u = v.trim();
                    // 末尾が欠けた行は捨てる (URL は ://  を含む)
                    if u.contains("://") && st.bookmarks.len() < MAX_BOOKMARKS {
                        st.bookmarks.push(u.to_string());
                    }
                }
                _ => {}
            }
        }
        st
    }
}

/// 「はじめの ページ」を 1 つ先の候補にする (候補に無い URL なら先頭へ)
pub fn next_home(cur: &str) -> String {
    let i = HOME_PRESETS.iter().position(|p| *p == cur);
    let n = match i {
        Some(i) => (i + 1) % HOME_PRESETS.len(),
        None => 0,
    };
    HOME_PRESETS[n].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let mut s = Settings::default();
        s.lang = Some(Lang::Ja2026);
        s.night = true;
        s.tz = -3;
        s.cursor = 2;
        s.home = "file:///start.gpxv".to_string();
        s.bookmarks = alloc::vec!["https://gov.sl/".to_string(), "file:///a.gpxv".to_string()];
        let t = s.to_text();
        assert_eq!(Settings::parse(&t), s);
    }

    #[test]
    fn truncated_tail_keeps_everything_that_matters() {
        let mut s = Settings::default();
        s.lang = Some(Lang::EcJa);
        s.night = true;
        let t = s.to_text();
        // 末尾が 60 バイト欠けても (詰め物しか欠けない)
        let cut = &t[..t.len() - 60];
        assert_eq!(Settings::parse(cut), s);
    }

    #[test]
    fn old_broken_file_still_loads() {
        // 実際に出ていた壊れたファイル (末尾の "6" が欠けている / 末尾にゴミが付いている)
        assert_eq!(Settings::parse("lang=ja-202").lang, Some(Lang::Ja2026));
        assert_eq!(Settings::parse("lang=ja-2026\n").lang, Some(Lang::Ja2026));
        assert_eq!(Settings::parse("lang=ec-j").lang, Some(Lang::EcJa));
        assert_eq!(Settings::parse("lang=ec-enaas").lang, Some(Lang::EcEn));
        assert_eq!(Settings::parse("lang=ec-").lang, None);
        assert_eq!(Settings::parse("").lang, None);
    }

    #[test]
    fn bad_values_fall_back() {
        let s = Settings::parse("tz=99\ncursor=x\nscroll=0\nbm=garbage\nbm=https://a.b/\nunknown=1\n");
        assert_eq!(s.tz, 5);
        assert_eq!(s.cursor, 1);
        assert_eq!(s.scroll, 1);
        assert_eq!(s.bookmarks, alloc::vec!["https://a.b/".to_string()]);
    }

    #[test]
    fn home_cycle() {
        assert_eq!(next_home(""), "https://hengonsha.ch/");
        assert_eq!(next_home("file:///start.gpxv"), "");
        assert_eq!(next_home("https://custom/"), "");
    }
}