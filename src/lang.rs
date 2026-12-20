//! Lunade OS の言語設定。
//!
//! パソコン全体の言語は 3 つ。セットアップ画面で選び、ESP の `\lunade.cfg` に保存する (読み書きは cfg.rs)。
//!
//! - `EcEn`   東暦英語   https://toreki.kgar.f5.si/2045english/
//! - `EcJa`   東暦日本語 https://toreki.kgar.f5.si/2045japanese/ (漢字なし・ひらがな + ラテン文字)
//! - `Ja2026` 古文風を楽しむ東暦の人へ。西暦 2026 年の日本語 (漢字かなまじり。東暦から見れば古文)
//!
//! 現在の言語は `cur()` で取れる (全画面が同じ言語を見るので、引数で持ち回らない)。
//! 画面に出す文言は `tr(K::...)` で引く。Ja2026 の漢字は `font16.rs` (16x16) で描く。

use crate::east;
use alloc::format;
use alloc::string::String;
use core::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    EcEn,
    EcJa,
    Ja2026,
}

pub const ALL: [Lang; 3] = [Lang::EcEn, Lang::EcJa, Lang::Ja2026];

impl Lang {
    fn idx(self) -> usize {
        match self {
            Lang::EcEn => 0,
            Lang::EcJa => 1,
            Lang::Ja2026 => 2,
        }
    }

    fn from_idx(i: u8) -> Lang {
        match i {
            0 => Lang::EcEn,
            1 => Lang::EcJa,
            _ => Lang::Ja2026,
        }
    }

    /// 設定ファイルに書く名前
    pub fn code(self) -> &'static str {
        match self {
            Lang::EcEn => "ec-en",
            Lang::EcJa => "ec-ja",
            Lang::Ja2026 => "ja-2026",
        }
    }

    pub fn from_code(s: &str) -> Option<Lang> {
        let s = s.trim();
        match s {
            "ec-en" => return Some(Lang::EcEn),
            "ec-ja" => return Some(Lang::EcJa),
            "ja-2026" => return Some(Lang::Ja2026),
            _ => {}
        }
        // ファイル末尾にゴミが付いた場合 (例: "ec-enaas") でも先頭が一致すれば読む
        for l in ALL {
            if s.starts_with(l.code()) {
                return Some(l);
            }
        }
        // ファイルの終わりが欠けた値 (例: "ja-202") でも、1 つに決まるなら読む。
        // これが無いと、欠けたファイルのせいで起動のたびにセットアップから始まってしまう。
        if s.len() >= 4 {
            let mut found = None;
            for l in ALL {
                if l.code().starts_with(s) {
                    if found.is_some() {
                        return None;
                    }
                    found = Some(l);
                }
            }
            return found;
        }
        None
    }

    /// Docs / アドレスらんの入力の初期モード (true = 日本語ローマ字入力)
    pub fn ime_jp(self) -> bool {
        self != Lang::EcEn
    }
}

static CUR: AtomicU8 = AtomicU8::new(2);

pub fn cur() -> Lang {
    Lang::from_idx(CUR.load(Ordering::Relaxed))
}

pub fn set(l: Lang) {
    CUR.store(l.idx() as u8, Ordering::Relaxed);
}

// ---------------------------------------------------------------- 設定ファイル (互換テスト用; 本番は cfg.rs)

#[cfg(test)]
pub fn cfg_text(l: Lang) -> String {
    format!("lang={}\n", l.code())
}

#[cfg(test)]
pub fn parse_cfg(text: &str) -> Option<Lang> {
    for line in text.lines() {
        if let Some(v) = line.trim().strip_prefix("lang=") {
            return Lang::from_code(v);
        }
    }
    None
}

// ---------------------------------------------------------------- 文言

#[derive(Clone, Copy)]
pub enum K {
    // ホーム
    Tagline,
    TileDocs,
    TileWorks,
    TileComms,
    // アプリ名 (ドックとタイトルバー)
    AppFiles,
    AppDocs,
    AppStudio,
    AppCalc,
    AppClock,
    AppSettings,
    AppSat,
    // Files
    FUp,
    FOpen,
    FEdit,
    FNew,
    FHint,
    FEmpty,
    FReadFail,
    // Docs
    DHint,
    DModeJp,
    DModeEn,
    DUnsaved,
    DSave,
    DSaved,
    DSaveFail,
    // Clock
    CToday,
    CJapan,
    // Settings
    SNight,
    SRing,
    SOpen,
    SRingEsc,
    SLang,
    SLangName,
    SWebDark,
    SCursor,
    SUiScale,
    STz,
    SScroll,
    SHome,
    SAutostart,
    SIme,
    SScripts,
    SImages,
    SReset,
    SDo,
    SSaveFail,
    VAuto,
    VNone,
    VOn,
    VOff,
    // Satellite
    SatLink,
    SatRelay,
    SatAuth,
    // Ring
    RingConnected,
    RingBack,
    // Diijang の画面
    WNewTab,
    WHistory,
    WBookmarks,
    WSettings,
    WQuick,
    WPlaceholder,
    WSearchHelp,
    WNoResult,
    WError,
    WDnsError,
    WPageError,
    WVisit,
    WEmpty,
    WClear,
    WAppearance,
    WLight,
    WDark,
    WResults,
    // セットアップ
    SetBack,
    SetNext,
    SetStart,
    SetDoneTitle,
    SetDoneBody,
    SetLangLine,
    SetRescue,
    // 初回に置く readme.txt
    Readme,
}

/// [東暦英語, 東暦日本語, 2026年の日本語]
fn row(k: K) -> [&'static str; 3] {
    match k {
        K::Tagline => ["What shal we meik tudei?", "きょお wa なに wo つくる?", "今日は何をつくろう？"],
        K::TileDocs => ["Doks", "ぶんシょ", "文書"],
        K::TileWorks => ["Werks", "さぎょお", "作業"],
        K::TileComms => ["Koms", "つうシん", "通信"],

        K::AppFiles => ["Failz", "Fairu", "ファイル"],
        K::AppDocs => ["Doks", "ぶんシょ", "文書"],
        K::AppStudio => ["Studio", "Studio", "スタジオ"],
        K::AppCalc => ["Kalk", "けえさん", "電卓"],
        K::AppClock => ["Klok", "とけえ", "時計"],
        K::AppSettings => ["Setingz", "せってい", "設定"],
        K::AppSat => ["Satelait", "Satelaito", "衛星"],

        K::FUp => ["Ap", "うえ", "上へ"],
        K::FOpen => ["Open", "ひらく", "開く"],
        K::FEdit => ["Edit", "へんしゅう", "編集"],
        K::FNew => ["Nu", "あたらしい", "新規"],
        K::FHint => ["klik twais = open", "2かい おす = ひらく", "2回押すと開く"],
        K::FEmpty => ["(empti)", "(Kara)", "(空)"],
        K::FReadFail => ["Riid failsed", "よめのり", "読めません"],

        K::DHint => [
            "Taip wiþ þe kiibord... (F1: あ/A)",
            "Kiiboodo de うつ... (F1: あ/A)",
            "キーボードで入力… (F1: あ/A)",
        ],
        K::DModeJp => ["F1: JP [あ]", "F1: にほんご [あ]", "F1: 日本語 [あ]"],
        K::DModeEn => ["F1: EN [A]", "F1: Eego [A]", "F1: 英語 [A]"],
        K::DUnsaved => ["(not seiv)", "(Mihozon)", "(未保存)"],
        K::DSave => ["Seiv F2", "ほぞん F2", "保存 F2"],
        K::DSaved => ["Seivsed", "ほぞん した", "保存しました"],
        K::DSaveFail => ["Seiv failsed", "ほぞん できのり", "保存できません"],

        K::CToday => ["tudei", "きょお", "今日"],
        K::CJapan => ["Japan", "にほん", "日本"],

        K::SNight => ["Nait thiim", "よる Teema", "ナイトテーマ"],
        K::SRing => ["Ring leiaut priviu", "Ringu Reiauto Purebyuu", "リングレイアウトの確認"],
        K::SOpen => ["Open", "ひらく", "開く"],
        K::SRingEsc => ["Esc: bak from ring", "Esc: Ringu kara もどる", "Esc: リングから戻る"],
        K::SLang => ["Langwij", "ことば", "言語"],
        K::SLangName => ["Eastern Calendar English", "とおれき にほんご", "古文風の日本語（西暦2026年）"],
        K::SWebDark => ["Diijang dark", "Diijang wo くらく", "Diijangを暗く"],
        K::SCursor => ["Kerser sais", "Kaasoru no おおきさ", "カーソルの大きさ"],
        K::SUiScale => ["Skrin sais (nekst bot)", "がめん no おおきさ (つぎ no きどお)", "画面の大きさ（次の起動から）"],
        K::STz => ["Taim zoon", "じさ", "時差"],
        K::SScroll => ["Skrol speed", "Sukuruuru no はやさ", "スクロールの量"],
        K::SHome => ["Fast peij", "はじめ no Peeji", "最初のページ"],
        K::SAutostart => ["Open at stat", "きどお de ひらく", "起動時に開く"],
        K::SIme => ["Taip moode", "にゅうりょく no はじめ", "入力の初期モード"],
        K::SScripts => ["Skripts in peijiz (.xv)", "Peeji no Sukuriputo (.xv)", "ページ内スクリプト（.xv）"],
        K::SImages => ["Imijiz in peijiz (.vpr)", "Peeji no がぞお (.vpr)", "ページ内の画像（.vpr）"],
        K::SReset => ["Riset setingz", "せってい wo もどす", "設定を初期化"],
        K::SDo => ["Du it", "する", "実行"],
        K::SSaveFail => ["Setingz not seivd", "せってい wo ほぞん できのり", "設定を保存できません"],
        K::VAuto => ["auto", "じどお", "自動"],
        K::VNone => ["none", "なし", "なし"],
        K::VOn => ["on", "あり", "あり"],
        K::VOff => ["off", "なし", "なし"],

        K::SatLink => ["Link: konektid", "Rinku: つながる", "リンク: 接続中"],
        K::SatRelay => ["Reilei: bilding mesh", "Rireei: Meshu wo つくる", "中継: メッシュ構築中"],
        K::SatAuth => ["Oth : simbol OK", "Ninシょお: Shimboru OK", "認証: シンボルOK"],

        K::RingConnected => ["Konektid", "つながる", "接続中"],
        K::RingBack => ["Esc: bak to PC leiaut", "Esc: PC Reiauto ni もどる", "Esc: PCレイアウトに戻る"],

        K::WNewTab => ["Nu Tab", "あたらしい Tabu", "新しいタブ"],
        K::WHistory => ["Histori", "れきし", "履歴"],
        K::WBookmarks => ["Bukmaak", "Bukkumaaku", "ブックマーク"],
        K::WSettings => ["Setingz", "せってい", "設定"],
        K::WQuick => ["Frikwent saits", "よく つかう Saito", "よく使うサイト"],
        K::WPlaceholder => ["Taip wordz", "ことば wo いれる", "言葉を入力"],
        K::WSearchHelp => [
            "Taip wordz in þe adres bar and pres Enter. F1 switches Japanese and English.",
            "ことば wo うえ no らん ni いれて Enter wo おす. F1 de Eego to きりかえる.",
            "言葉を上のアドレス欄に入力してEnterを押す。F1で日本語と英語を切りかえる。",
        ],
        K::WNoResult => ["No maching peijiz.", "あう Peeji wa ありのり.", "一致するページはありません。"],
        K::WError => ["Kant open þe peij", "Peeji wo ひらけのり", "ページを開けません"],
        K::WDnsError => [
            "Þis domein aint registerd.",
            "この Doomein wa とおろくされのり.",
            "このドメインは登録されていません。",
        ],
        K::WPageError => [
            "No peij at þis adres.",
            "この アドレス ni あう Peeji wa ありのり.",
            "このアドレスのページはありません。",
        ],
        K::WVisit => ["To þe top of þe sait", "Saito no Toppu e", "サイトのトップへ"],
        K::WEmpty => ["Nuthing yet.", "まだ なにも ありのり.", "まだ何もありません。"],
        K::WClear => ["Klier histori", "れきし wo けす", "履歴を消す"],
        K::WAppearance => ["Apiarans", "みため", "見た目"],
        K::WLight => ["Lait", "あかるい", "明るい"],
        K::WDark => ["Dark", "くらい", "暗い"],
        K::WResults => ["rizults", "けん no けっか", "件の結果"],

        K::SetBack => ["Bak", "もどる", "戻る"],
        K::SetNext => ["Nekst", "つぎ e", "次へ"],
        K::SetStart => ["Start", "はじめる", "はじめる"],
        K::SetDoneTitle => ["Redi.", "じゅんび ができた.", "準備ができました。"],
        K::SetDoneBody => [
            "Þis PC wil yuz Eastern Calendar English.",
            "この PC wa とおれき にほんご wo つかう.",
            "このパソコンは、古文風の日本語（西暦2026年）で動きます。",
        ],
        K::SetLangLine => ["Langwij", "ことば", "言語"],
        K::SetRescue => [
            "Pres F12 eniwer to swich to Kobun-stail Japanese (2026).",
            "F12 de いつでも こぶんふう (2026ねん no にほんご) ni きりかえる.",
            "F12 で、いつでも古文風の日本語（2026年）に切りかえられます。",
        ],

        K::Readme => [
            "Welkam to Lunade OS.\n\
             Þis Fail iz in þe ESP.\n\
             Pik a Fail in Failz, twais, and it opens in Doks.\n\
             F1 switches Japanese and English. F2 seivs.\n\
             Diijang shows þe saits of Toreki.\n",
            "Lunade OS e よおこそ.\n\
             この Fairu wa ESP no なか ni ある.\n\
             Fairu de Fairu wo えらんで 2かい おすと ぶんシょ de ひらく.\n\
             F1 de にほんご to Eego wo きりかえる. F2 de ほぞん する.\n\
             Diijang de とおれき no Saito wo みれる.\n",
            "Lunade OS へようこそ。\n\
             このファイルは ESP の中にあります。\n\
             ファイルでファイルを選んで2回押すと、文書で開きます。\n\
             F1で日本語と英語を切りかえ、F2で保存します。\n\
             Diijang で東暦のサイトを見られます。\n",
        ],
    }
}

pub fn tr(k: K) -> &'static str {
    row(k)[cur().idx()]
}

pub fn tr_in(l: Lang, k: K) -> &'static str {
    row(k)[l.idx()]
}

// ---------------------------------------------------------------- 東暦の表記

const WEEKDAYS_EN: [&str; 7] = ["Ten", "Chi", "Jin", "Wa", "Shun", "Ritsu", "Sui"];
const WEEKDAYS_JA26: [&str; 7] = ["天", "知", "人", "和", "駿", "律", "水"];

pub fn weekday(i: usize) -> &'static str {
    let i = i % 7;
    match cur() {
        Lang::EcEn => WEEKDAYS_EN[i],
        Lang::EcJa => east::WEEKDAYS[i],
        Lang::Ja2026 => WEEKDAYS_JA26[i],
    }
}

/// 「とおれき 2045 ねん 1 がつ 1 にち (てん)」の言語版
pub fn date_text(e: &east::East) -> String {
    let wd = weekday(e.wday);
    match cur() {
        Lang::EcEn => format!("EC {}  munth {}  dei {} ({})", e.year, e.month, e.day, wd),
        Lang::EcJa => format!("とおれき {} ねん {} がつ {} にち ({})", e.year, e.month, e.day, wd),
        Lang::Ja2026 => format!("東暦{}年{}月{}日（{}）", e.year, e.month, e.day, wd),
    }
}

/// Clock の文字盤の下 (年)
pub fn year_text(year: i32) -> String {
    match cur() {
        Lang::EcEn => format!("EC {}", year),
        Lang::EcJa => format!("とおれき {} ねん", year),
        Lang::Ja2026 => format!("東暦{}年", year),
    }
}

/// Clock の文字盤の下 (月日と曜日)
pub fn month_day_text(e: &east::East) -> String {
    let wd = weekday(e.wday);
    match cur() {
        Lang::EcEn => format!("munth {} dei {} ({})", e.month, e.day, wd),
        Lang::EcJa => format!("{} がつ {} にち ({})", e.month, e.day, wd),
        Lang::Ja2026 => format!("{}月{}日（{}）", e.month, e.day, wd),
    }
}

/// カレンダーの見出し
pub fn year_month_text(year: i32, month: u32) -> String {
    match cur() {
        Lang::EcEn => format!("EC {}  munth {}", year, month),
        Lang::EcJa => format!("{} ねん {} がつ", year, month),
        Lang::Ja2026 => format!("{}年{}月", year, month),
    }
}

/// 「n けん no けっか」の言語版
pub fn results_text(n: usize) -> String {
    match cur() {
        Lang::EcEn => format!("{} {}", n, tr(K::WResults)),
        Lang::EcJa => format!("{} {}", n, tr(K::WResults)),
        Lang::Ja2026 => format!("{}{}", n, tr(K::WResults)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cfg_roundtrip() {
        for l in ALL {
            assert_eq!(parse_cfg(&cfg_text(l)), Some(l));
        }
        assert_eq!(parse_cfg("nothing"), None);
        assert_eq!(parse_cfg("lang=xx"), None);
    }
}
