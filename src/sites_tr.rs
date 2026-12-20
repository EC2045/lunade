//! Diijang の架空サイトの翻訳 (東暦英語 / 古文風の日本語・西暦2026年)。
//! 東暦日本語は web.rs の `SITES` が原本。ここに無い項目は原本をそのまま使う。
//!
//! 本文の書式は web.rs と同じ: "# 見出し" / "> ラベル | URL" / "" (空行) / 本文。{TIME} {DATE} は現在の東暦。

use crate::lang::{self, Lang};

pub struct PageTr {
    pub slug: &'static str,
    pub title: &'static str,
    pub body: &'static [&'static str],
}

pub struct SiteTr {
    pub host: &'static str,
    pub name: &'static str,
    pub cat: &'static str,
    pub desc: &'static str,
    pub pages: &'static [PageTr],
}

/// いまの言語での、このホストの翻訳 (東暦日本語なら None = 原本を使う)
pub fn site(host: &str) -> Option<&'static SiteTr> {
    let table: &'static [SiteTr] = match lang::cur() {
        Lang::EcJa => return None,
        Lang::EcEn => &EN,
        Lang::Ja2026 => &JA26,
    };
    table.iter().find(|s| s.host == host)
}

pub fn page(host: &str, slug: &str) -> Option<&'static PageTr> {
    site(host)?.pages.iter().find(|p| p.slug == slug)
}

// ---------------------------------------------------------------- 東暦英語

pub static EN: [SiteTr; 12] = [
    SiteTr {
        host: "hengonsha.ch",
        name: "Hengonsha",
        cat: "Serch",
        desc: "Find evrithing on þe Web.",
        pages: &[PageTr {
            slug: "",
            title: "Hengonsha",
            body: &[
                "# Hengonsha",
                "Þe serch sait for evrithing on þe Web.",
                "Taip wordz in þe adres bar and pres Enter.",
                "",
                "> Nu Tab | diijang://newtab",
            ],
        }],
    },
    SiteTr {
        host: "gov.sl",
        name: "Waon Republic Government",
        cat: "Govament",
        desc: "Windoz to publik servis and laif in þe Waon Republic.",
        pages: &[
            PageTr {
                slug: "",
                title: "Waon Republic Government",
                body: &[
                    "# Waon Republic Government",
                    "Þe windo to publik servis and laif noutisez of þe Waon Republic.",
                    "",
                    "> Laif Gaid | https://gov.sl/life",
                    "> School Gaid | https://school.sl/",
                    "> Wedar | https://weather.sl/",
                    "> Standard Taim | https://time.net/",
                ],
            },
            PageTr {
                slug: "life",
                title: "Laif Gaid",
                body: &[
                    "# Laif Gaid",
                    "Chek þe ferri paij for transport.",
                    "Chek þe wedar paij for þe wedar.",
                    "Chek þe taim paij for taim and kalendar.",
                    "",
                    "> Ferri | https://ferry.sl/",
                    "> Wedar | https://weather.sl/",
                    "> Standard Taim | https://time.net/",
                    "> Govament Top | https://gov.sl/",
                ],
            },
        ],
    },
    SiteTr {
        host: "press.sl",
        name: "Waon Daili",
        cat: "Nius",
        desc: "Þe morning paper on laif, transport and tekh.",
        pages: &[PageTr {
            slug: "",
            title: "Waon Daili",
            body: &[
                "# Waon Daili",
                "Þe morning paper on laif, transport and tekh.",
                "",
                "> Transport Noutis | https://ferry.sl/",
                "> Tekh Stori | https://lunade.sl/",
                "> Wedar | https://weather.sl/",
            ],
        }],
    },
    SiteTr {
        host: "weather.sl",
        name: "Waon Republic Weather Sevis",
        cat: "Wedar",
        desc: "Wedar and Midius forekast.",
        pages: &[PageTr {
            slug: "",
            title: "Waon Republic Weather Sevis",
            body: &[
                "# Waon Republic Weather Sevis",
                "Wedar and Midius forekast for þe Waon Republic.",
                "Toreki nau: {DATE}",
                "Taim nau: {TIME}",
                "",
                "> Standard Taim | https://time.net/",
                "> Laif Gaid | https://gov.sl/life",
            ],
        }],
    },
    SiteTr {
        host: "time.net",
        name: "WST-TIME",
        cat: "Taim and Kalendar",
        desc: "Reference for taim and kalendar (Toreki Standard Taim).",
        pages: &[
            PageTr {
                slug: "",
                title: "WST-TIME",
                body: &[
                    "# WST-TIME",
                    "Taim and kalendar of Toreki Standard Taim (WST).",
                    "",
                    "Nau: {TIME}",
                    "Deit: {DATE}",
                    "",
                    "1 dei = 29 aurz, 1 aur = 145 minits, 1 minit = 145 sekondz.",
                    "1 wiik = 7 deiz (Ten Chi Jin Wa Shun Ritsu Sui).",
                    "",
                    "> How to riid þe kalendar | https://time.net/calendar",
                ],
            },
            PageTr {
                slug: "calendar",
                title: "How to riid þe kalendar",
                body: &[
                    "# How to riid þe kalendar",
                    "1 yiar = 15 munthz. Munth 1 hav 31 deiz, munth 3 hav 33, munth 6 hav 34,",
                    "munth 10 hav 19, and þe rest hav 35.",
                    "Yuz þe Klok app of Lunade OS to see þe taim nau.",
                    "",
                    "> WST-TIME Top | https://time.net/",
                ],
            },
        ],
    },
    SiteTr {
        host: "lunade.sl",
        name: "Lunade Distribyushen Senter",
        cat: "Softwer",
        desc: "Nius on Lunade OS and its relizez.",
        pages: &[
            PageTr {
                slug: "",
                title: "Lunade Distribyushen Senter",
                body: &[
                    "# Lunade Distribyushen Senter",
                    "Nius on Lunade OS and its relizez.",
                    "",
                    "> About þis OS | https://lunade.sl/about",
                    "> Monsanpas | https://monsanpas.sl/",
                ],
            },
            PageTr {
                slug: "about",
                title: "About þis OS",
                body: &[
                    "# Lunade OS",
                    "Lunade OS iz an OS maid by Monsanpas.",
                    "Þe langwij iz set in Setup. Yuz Setingz to chenj it. F12 swichez to Kobun-stail Japanese (2026).",
                    "Riid Failz in Failz, rait in Doks and pres F2 to seiv.",
                    "",
                    "> Distribyushen Senter Top | https://lunade.sl/",
                ],
            },
        ],
    },
    SiteTr {
        host: "monsanpas.sl",
        name: "Monsanpas",
        cat: "Kompani",
        desc: "A group of IT kompaniz of þe Waon Republic.",
        pages: &[PageTr {
            slug: "",
            title: "Monsanpas",
            body: &[
                "# Monsanpas",
                "A group of IT kompaniz of þe Waon Republic.",
                "",
                "> Lunade Distribyushen Senter | https://lunade.sl/",
            ],
        }],
    },
    SiteTr {
        host: "kinome.org",
        name: "Kinome Ensaiklopiidia",
        cat: "Ensaiklopiidia",
        desc: "Lern about tuulz, yunits and laiv thingz.",
        pages: &[PageTr {
            slug: "",
            title: "Kinome Ensaiklopiidia",
            body: &[
                "# Kinome Ensaiklopiidia",
                "An ensaiklopiidia on tuulz, yunits and laiv thingz in dailei laif.",
                "",
                "> Serch for wordz | https://hengonsha.ch/",
            ],
        }],
    },
    SiteTr {
        host: "ferry.sl",
        name: "Ferri Sevis Gaid",
        cat: "Transport",
        desc: "Taim and pier gaid for þe ferriz.",
        pages: &[PageTr {
            slug: "",
            title: "Ferri Sevis Gaid",
            body: &[
                "# Ferri Sevis Gaid",
                "Taim and pier gaid for þe ferriz.",
                "Chek þe taim in Toreki Standard Taim.",
                "",
                "> Standard Taim | https://time.net/",
                "> Waon Daili | https://press.sl/",
            ],
        }],
    },
    SiteTr {
        host: "table.sl",
        name: "Street Dining Hall",
        cat: "Laif",
        desc: "Tudei menyu and teik-awei noutisez.",
        pages: &[PageTr {
            slug: "",
            title: "Street Dining Hall",
            body: &[
                "# Street Dining Hall",
                "Tudei menyu and teik-awei noutisez.",
                "",
                "> Laif Gaid | https://gov.sl/life",
            ],
        }],
    },
    SiteTr {
        host: "signal.net",
        name: "AS Link Gaid",
        cat: "Netwerk",
        desc: "Stetus of AS komyunikeishen and konekshen gaid.",
        pages: &[PageTr {
            slug: "",
            title: "AS Link Gaid",
            body: &[
                "# AS Link Gaid",
                "Stetus of AS komyunikeishen and konekshen gaid.",
                "Þe Satelait app of Lunade OS shoz þe stetus too.",
                "",
                "> Lunade Distribyushen Senter | https://lunade.sl/",
            ],
        }],
    },
    SiteTr {
        host: "school.sl",
        name: "Waon Republic School Gaid",
        cat: "School",
        desc: "Klas shedyuulz for studentz and noutisez from þe library.",
        pages: &[PageTr {
            slug: "",
            title: "Waon Republic School Gaid",
            body: &[
                "# Waon Republic School Gaid",
                "Klas shedyuulz for studentz and noutisez from þe library.",
                "",
                "> Govament Top | https://gov.sl/",
                "> Standard Taim | https://time.net/",
            ],
        }],
    },
];

// ---------------------------------------------------------------- 古文風の日本語（西暦2026年）

pub static JA26: [SiteTr; 12] = [
    SiteTr {
        host: "hengonsha.ch",
        name: "Hengonsha",
        cat: "検索",
        desc: "ウェブのすべてを探せます。",
        pages: &[PageTr {
            slug: "",
            title: "Hengonsha",
            body: &[
                "# Hengonsha",
                "ウェブのすべてを探せる検索サイトです。",
                "言葉をアドレス欄に入力してEnterを押します。",
                "",
                "> 新しいタブ | diijang://newtab",
            ],
        }],
    },
    SiteTr {
        host: "gov.sl",
        name: "和音人民国 政府",
        cat: "政府",
        desc: "和音人民国の行政の窓口と暮らしのお知らせ。",
        pages: &[
            PageTr {
                slug: "",
                title: "和音人民国 政府広報",
                body: &[
                    "# 和音人民国 政府広報",
                    "和音人民国の行政の窓口と、暮らしのお知らせを載せています。",
                    "",
                    "> 暮らしの案内 | https://gov.sl/life",
                    "> 通学案内 | https://school.sl/",
                    "> 天気 | https://weather.sl/",
                    "> 標準時 | https://time.net/",
                ],
            },
            PageTr {
                slug: "life",
                title: "暮らしの案内",
                body: &[
                    "# 暮らしの案内",
                    "交通は連絡船のページで確かめます。",
                    "天気は気象庁のページで確かめます。",
                    "時間と暦は標準時のページで確かめます。",
                    "",
                    "> 連絡船 | https://ferry.sl/",
                    "> 天気 | https://weather.sl/",
                    "> 標準時 | https://time.net/",
                    "> 政府のトップ | https://gov.sl/",
                ],
            },
        ],
    },
    SiteTr {
        host: "press.sl",
        name: "和音日報",
        cat: "ニュース",
        desc: "暮らし・交通・技術を伝える朝の新聞。",
        pages: &[PageTr {
            slug: "",
            title: "和音日報",
            body: &[
                "# 和音日報",
                "暮らし・交通・技術を伝える朝の新聞です。",
                "",
                "> 交通のお知らせ | https://ferry.sl/",
                "> 技術の話 | https://lunade.sl/",
                "> 天気 | https://weather.sl/",
            ],
        }],
    },
    SiteTr {
        host: "weather.sl",
        name: "和音人民国 気象庁",
        cat: "気象",
        desc: "天気の観測とMidiusの予報。",
        pages: &[PageTr {
            slug: "",
            title: "和音人民国 気象庁",
            body: &[
                "# 和音人民国 気象庁",
                "和音人民国の天気の観測と、Midiusの予報をお知らせします。",
                "いまの東暦: {DATE}",
                "いまの時刻: {TIME}",
                "",
                "> 標準時 | https://time.net/",
                "> 暮らしの案内 | https://gov.sl/life",
            ],
        }],
    },
    SiteTr {
        host: "time.net",
        name: "WST-TIME",
        cat: "時間・暦",
        desc: "時間と暦の参照（東暦標準時）。",
        pages: &[
            PageTr {
                slug: "",
                title: "WST-TIME",
                body: &[
                    "# WST-TIME",
                    "東暦標準時（WST）の時刻と暦です。",
                    "",
                    "いま: {TIME}",
                    "日付: {DATE}",
                    "",
                    "1日＝29時、1時＝145分、1分＝145秒。",
                    "1週＝7日（天 知 人 和 駿 律 水）。",
                    "",
                    "> 暦の見方 | https://time.net/calendar",
                ],
            },
            PageTr {
                slug: "calendar",
                title: "暦の見方",
                body: &[
                    "# 暦の見方",
                    "1年は15か月です。1月は31日、3月は33日、6月は34日、",
                    "10月は19日、ほかは35日です。",
                    "Lunade OSの時計アプリで、いまの時間を見られます。",
                    "",
                    "> WST-TIMEのトップ | https://time.net/",
                ],
            },
        ],
    },
    SiteTr {
        host: "lunade.sl",
        name: "Lunade配布センター",
        cat: "ソフト",
        desc: "Lunade OSの更新情報と公開配布物。",
        pages: &[
            PageTr {
                slug: "",
                title: "Lunade配布センター",
                body: &[
                    "# Lunade配布センター",
                    "Lunade OSの更新情報と公開配布物を載せています。",
                    "",
                    "> このOSについて | https://lunade.sl/about",
                    "> Monsanpas | https://monsanpas.sl/",
                ],
            },
            PageTr {
                slug: "about",
                title: "このOSについて",
                body: &[
                    "# Lunade OS",
                    "Lunade OSはMonsanpasが作るOSです。",
                    "言語はセットアップで選び、設定アプリで変えられます。F12で古文風の日本語（2026年）に切り替えられます。",
                    "ファイルはファイルアプリで読み、文書アプリで書いてF2で保存します。",
                    "",
                    "> 配布センターのトップ | https://lunade.sl/",
                ],
            },
        ],
    },
    SiteTr {
        host: "monsanpas.sl",
        name: "Monsanpas",
        cat: "企業",
        desc: "和音人民国のIT企業グループ。",
        pages: &[PageTr {
            slug: "",
            title: "Monsanpas",
            body: &[
                "# Monsanpas",
                "和音人民国のIT企業グループです。",
                "",
                "> Lunade配布センター | https://lunade.sl/",
            ],
        }],
    },
    SiteTr {
        host: "kinome.org",
        name: "木の芽百科",
        cat: "百科事典",
        desc: "暮らしの道具・単位・生き物を調べる。",
        pages: &[PageTr {
            slug: "",
            title: "木の芽百科",
            body: &[
                "# 木の芽百科",
                "暮らしの道具・単位・生き物を調べる百科事典です。",
                "",
                "> 言葉を探す | https://hengonsha.ch/",
            ],
        }],
    },
    SiteTr {
        host: "ferry.sl",
        name: "連絡船 運航案内",
        cat: "交通",
        desc: "連絡船の時刻と乗り場の案内。",
        pages: &[PageTr {
            slug: "",
            title: "連絡船 運航案内",
            body: &[
                "# 連絡船 運航案内",
                "連絡船の時刻と乗り場の案内です。",
                "時刻は東暦標準時で確かめます。",
                "",
                "> 標準時 | https://time.net/",
                "> 和音日報 | https://press.sl/",
            ],
        }],
    },
    SiteTr {
        host: "table.sl",
        name: "街角食堂",
        cat: "暮らし",
        desc: "今日の献立と持ち帰りのお知らせ。",
        pages: &[PageTr {
            slug: "",
            title: "街角食堂",
            body: &[
                "# 街角食堂",
                "今日の献立と持ち帰りのお知らせです。",
                "",
                "> 暮らしの案内 | https://gov.sl/life",
            ],
        }],
    },
    SiteTr {
        host: "signal.net",
        name: "AS回線案内",
        cat: "ネットワーク",
        desc: "AS通信の状況と接続ガイド。",
        pages: &[PageTr {
            slug: "",
            title: "AS回線案内",
            body: &[
                "# AS回線案内",
                "AS通信の状況と接続ガイドです。",
                "Lunade OSの衛星アプリにも状況が出ます。",
                "",
                "> Lunade配布センター | https://lunade.sl/",
            ],
        }],
    },
    SiteTr {
        host: "school.sl",
        name: "和音人民国 通学案内",
        cat: "学校",
        desc: "生徒向けの授業予定と図書室からのお知らせ。",
        pages: &[PageTr {
            slug: "",
            title: "和音人民国 通学案内",
            body: &[
                "# 和音人民国 通学案内",
                "生徒向けの授業予定と、図書室からのお知らせです。",
                "",
                "> 政府のトップ | https://gov.sl/",
                "> 標準時 | https://time.net/",
            ],
        }],
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web;

    /// 翻訳表が原本とずれていない (ホストの並び・ページのスラッグが同じ)
    #[test]
    fn tables_match_originals() {
        for table in [&EN, &JA26] {
            for (i, s) in web::SITES.iter().enumerate() {
                assert_eq!(table[i].host, s.host);
                assert_eq!(table[i].pages.len(), s.pages.len(), "{}", s.host);
                for (a, b) in table[i].pages.iter().zip(s.pages.iter()) {
                    assert_eq!(a.slug, b.slug, "{}", s.host);
                }
            }
        }
    }

    /// 本文中のリンク先 (URL) が原本と同じ
    #[test]
    fn links_match_originals() {
        fn urls(body: &[&str]) -> alloc::vec::Vec<alloc::string::String> {
            body.iter()
                .filter_map(|l| l.strip_prefix("> "))
                .map(|l| l.rsplit_once(" | ").map(|x| x.1).unwrap_or("").into())
                .collect()
        }
        for table in [&EN, &JA26] {
            for (i, s) in web::SITES.iter().enumerate() {
                for (a, b) in table[i].pages.iter().zip(s.pages.iter()) {
                    assert_eq!(urls(a.body), urls(b.body), "{} /{}", s.host, b.slug);
                }
            }
        }
    }
}
