//! 東暦日本語 (Toreki Japanese) のローマ字入力。
//!
//! 仕様: https://toreki.kgar.f5.si/2045japanese/
//! - 漢字なし。ひらがな + ラテン文字。変換候補は無く、打った端からひらがなになる。
//! - `r` = ら行 /ɾ/、`l` = ラ行 /l/ (ラリルレロ)。`si`=し、`shi`=シ、`chi`=ち、ん は常に /n/。
//! - `q` = 曖昧母音 (結合文字 U+0300)。`qa`→あ̀、`kq`→か̀、`qq` で直前の文字に付ける。
//! - `x` = 小書き (`xa`→ぁ、`xtu`→っ)。
//! - Shift+英字 = 外来語モード。スペースや句読点でひらがなモードに戻る。
//! - 助詞 (わ が を に の で と から も え) は、スペースで区切ると小文字ラテン (wa ga wo ...) になる。
//!   `けり` は `Keri`、`かなろ` は `かなロ` になる。
//!
//! UEFI には依存しない純粋なロジック。

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// 曖昧母音を表す結合文字 (左上から右下への斜線)
pub const COMB: char = '\u{0300}';

/// 文書の末尾に対する編集: `del` 文字消してから `ins` を足す
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Edit {
    pub del: usize,
    pub ins: String,
}

const VOWELS: [(char, &str); 5] = [('a', "あ"), ('i', "い"), ('u', "う"), ('e', "え"), ('o', "お")];

/// 子音ごとの 5 母音 (a i u e o) のかな
const ROWS: &[(&str, [&str; 5])] = &[
    ("k", ["か", "き", "く", "け", "こ"]),
    ("g", ["が", "ぎ", "ぐ", "げ", "ご"]),
    ("s", ["さ", "し", "す", "せ", "そ"]),
    ("z", ["ざ", "じ", "ず", "ぜ", "ぞ"]),
    ("t", ["た", "ち", "つ", "て", "と"]),
    ("d", ["だ", "ぢ", "づ", "で", "ど"]),
    ("n", ["な", "に", "ぬ", "ね", "の"]),
    ("h", ["は", "ひ", "ふ", "へ", "ほ"]),
    ("b", ["ば", "び", "ぶ", "べ", "ぼ"]),
    ("p", ["ぱ", "ぴ", "ぷ", "ぺ", "ぽ"]),
    ("m", ["ま", "み", "む", "め", "も"]),
    ("y", ["や", "い", "ゆ", "いぇ", "よ"]),
    ("r", ["ら", "り", "る", "れ", "ろ"]),
    ("l", ["ラ", "リ", "ル", "レ", "ロ"]),
    ("w", ["わ", "うぃ", "う", "ゑ", "を"]),
    ("f", ["ふぁ", "ふぃ", "ふ", "ふぇ", "ふぉ"]),
    ("j", ["じゃ", "じ", "じゅ", "じぇ", "じょ"]),
    ("sh", ["シゃ", "シ", "シゅ", "シぇ", "シょ"]),
    ("ch", ["ちゃ", "ち", "ちゅ", "ちぇ", "ちょ"]),
    ("ts", ["つぁ", "つぃ", "つ", "つぇ", "つぉ"]),
];

/// 拗音 (子音 + y + 母音) を作れる子音
const YOON: &[&str] = &["k", "g", "s", "z", "t", "d", "n", "h", "b", "p", "m", "r", "l"];

const SMALL: &[(&str, &str)] = &[
    ("xa", "ぁ"),
    ("xi", "ぃ"),
    ("xu", "ぅ"),
    ("xe", "ぇ"),
    ("xo", "ぉ"),
    ("xya", "ゃ"),
    ("xyu", "ゅ"),
    ("xyo", "ょ"),
    ("xtu", "っ"),
    ("xtsu", "っ"),
    ("xwa", "ゎ"),
];

fn build_table() -> Vec<(String, String)> {
    let mut t: Vec<(String, String)> = Vec::new();
    let vs = ['a', 'i', 'u', 'e', 'o'];
    for (c, ks) in ROWS {
        for k in 0..5 {
            t.push((format!("{}{}", c, vs[k]), String::from(ks[k])));
        }
        // 子音 + q = 曖昧母音 (a 段 + 結合斜線)
        if c.len() == 1 {
            t.push((format!("{}q", c), format!("{}{}", ks[0], COMB)));
        }
    }
    for c in YOON {
        let ik = ROWS.iter().find(|(r, _)| r == c).map(|(_, ks)| ks[1]).unwrap_or("");
        for (suf, small) in [("ya", "ゃ"), ("yu", "ゅ"), ("yo", "ょ"), ("ye", "ぇ"), ("yi", "ぃ")] {
            t.push((format!("{}{}", c, suf), format!("{}{}", ik, small)));
        }
    }
    for (k, v) in SMALL {
        t.push((String::from(*k), String::from(*v)));
    }
    t
}

fn is_vowel(c: char) -> bool {
    matches!(c, 'a' | 'i' | 'u' | 'e' | 'o')
}

/// 母音か q (曖昧母音) — n の直後でこれが来たら な行になる
fn is_vowelish(c: char) -> bool {
    is_vowel(c) || c == 'q'
}

enum Res {
    Emit(usize, String),
    Wait,
}

/// スペースなどで区切られた「語」全体を見て、東暦日本語の表記に直す
fn convert_word(w: &str) -> Option<&'static str> {
    Some(match w {
        "わ" => "wa",
        "が" => "ga",
        "を" => "wo",
        "に" => "ni",
        "の" => "no",
        "で" => "de",
        "と" => "to",
        "から" => "kara",
        "も" => "mo",
        "え" => "e",
        "けり" => "Keri",
        "かなろ" => "かなロ",
        _ => return None,
    })
}

pub struct Ime {
    /// true = 日本語 (東暦日本語)、false = 英語 (そのまま入力)
    pub jp: bool,
    pending: String, // まだ確定していないローマ字
    word: String,    // 文書の末尾にある「いま打っている語」
    latin: bool,     // 外来語モード中
    table: Vec<(String, String)>,
}

impl Ime {
    pub fn new() -> Self {
        Self { jp: true, pending: String::new(), word: String::new(), latin: false, table: build_table() }
    }

    pub fn pending(&self) -> &str {
        &self.pending
    }

    /// フォーカスが外れた時など、状態だけ捨てる
    #[allow(dead_code)]
    pub fn reset(&mut self) {
        self.pending.clear();
        self.word.clear();
        self.latin = false;
    }

    /// 英語 <-> 日本語。未確定のローマ字は確定してから切り替える。
    pub fn toggle(&mut self) -> Edit {
        let flushed = self.resolve_all(true);
        self.jp = !self.jp;
        self.word.clear();
        self.latin = false;
        Edit { del: 0, ins: flushed }
    }

    pub fn backspace(&mut self) -> Edit {
        if self.pending.pop().is_some() {
            return Edit::default();
        }
        self.word.pop();
        Edit { del: 1, ins: String::new() }
    }

    /// 印字可能な ASCII 1 文字 (スペース、改行を含む) を入力する。
    pub fn key(&mut self, c: char) -> Edit {
        if !self.jp {
            return Edit { del: 0, ins: c.to_string() };
        }

        // 外来語モード: 英数字はそのまま、それ以外で終わる
        if self.latin {
            if c.is_ascii_alphanumeric() {
                self.word.push(c);
                return Edit { del: 0, ins: c.to_string() };
            }
            self.latin = false;
        } else if c.is_ascii_uppercase() {
            // Shift+英字 = 外来語モード開始
            let mut ins = self.resolve_all(true);
            ins.push(c);
            self.latin = true;
            self.word.push_str(&ins);
            return Edit { del: 0, ins };
        } else if c.is_ascii_lowercase() || (c == '\'' && !self.pending.is_empty()) {
            self.pending.push(c);
            let out = self.resolve_all(false);
            self.word.push_str(&out);
            return Edit { del: 0, ins: out };
        } else if c.is_ascii_digit() {
            let mut ins = self.resolve_all(true);
            ins.push(c);
            self.word.push_str(&ins);
            return Edit { del: 0, ins };
        }

        // 区切り (スペース、句読点、改行 ...)
        let flushed = self.resolve_all(true);
        let before = core::mem::take(&mut self.word);
        let mut full = before.clone();
        full.push_str(&flushed);
        let (del, mut ins) = match convert_word(&full) {
            Some(rep) => (before.chars().count(), String::from(rep)),
            None => (0, flushed),
        };
        match c {
            '.' => ins.push('。'),
            ',' => ins.push('、'),
            _ => ins.push(c),
        }
        Edit { del, ins }
    }

    fn resolve(&self, p: &str, fin: bool) -> Res {
        let b = p.as_bytes();
        let c0 = b[0] as char;

        if let Some((_, k)) = VOWELS.iter().find(|(v, _)| *v == c0) {
            return Res::Emit(1, String::from(*k));
        }

        // q: 曖昧母音の結合斜線
        if c0 == 'q' {
            if b.len() == 1 {
                return if fin { Res::Emit(1, COMB.to_string()) } else { Res::Wait };
            }
            let c1 = b[1] as char;
            if let Some((_, k)) = VOWELS.iter().find(|(v, _)| *v == c1) {
                return Res::Emit(2, format!("{}{}", k, COMB));
            }
            if c1 == 'q' {
                return Res::Emit(2, COMB.to_string());
            }
            return Res::Emit(1, COMB.to_string());
        }

        // ん
        if c0 == 'n' {
            if b.len() == 1 {
                return if fin { Res::Emit(1, String::from("ん")) } else { Res::Wait };
            }
            let c1 = b[1] as char;
            if c1 == 'n' {
                if b.len() == 2 {
                    return if fin { Res::Emit(2, String::from("ん")) } else { Res::Wait };
                }
                let c2 = b[2] as char;
                // konna → こ ん な (nn + 母音 は ん + な 行)
                return if is_vowelish(c2) || c2 == 'y' {
                    Res::Emit(1, String::from("ん"))
                } else {
                    Res::Emit(2, String::from("ん"))
                };
            }
            if c1 == '\'' {
                return Res::Emit(2, String::from("ん"));
            }
            if !(is_vowelish(c1) || c1 == 'y') {
                return Res::Emit(1, String::from("ん"));
            }
            // na ni nu ne no / nya ... は表で引く
        }

        // 促音: kk, tt, ss ... と tch
        if b.len() >= 2 {
            let c1 = b[1] as char;
            let cons = c0.is_ascii_lowercase() && !is_vowel(c0) && c0 != 'n' && c0 != 'q';
            if (cons && c0 == c1) || (c0 == 't' && c1 == 'c') {
                return Res::Emit(1, String::from("っ"));
            }
        }

        // 表引き
        if let Some((_, v)) = self.table.iter().find(|(k, _)| k == p) {
            return Res::Emit(p.len(), v.clone());
        }
        if self.table.iter().any(|(k, _)| k.starts_with(p)) && !fin {
            return Res::Wait;
        }
        if self.table.iter().any(|(k, _)| k.starts_with(p)) && fin {
            return Res::Emit(1, c0.to_string());
        }
        // 表に無い並び: 先頭 1 文字をそのまま出す
        Res::Emit(1, c0.to_string())
    }

    fn resolve_all(&mut self, fin: bool) -> String {
        let mut out = String::new();
        while !self.pending.is_empty() {
            let p = self.pending.clone();
            match self.resolve(&p, fin) {
                Res::Wait => break,
                Res::Emit(n, s) => {
                    out.push_str(&s);
                    self.pending.drain(..n);
                }
            }
        }
        out
    }
}