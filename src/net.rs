//! UEFI ネットワーク (Ip4Config2 + HTTP) を使ったネット通信。
//!
//! QEMU の `-netdev user,id=net0 -device virtio-net-pci,netdev=net0` 等で接続された
//! NIC を使い、Node.js 中継サーバー (`server/lunade-net-bridge.mjs`) と HTTP 通信する。

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use uefi::boot;
use uefi::prelude::*;
use uefi::proto::network::http::HttpHelper;
use uefi::proto::network::ip4config2::Ip4Config2;
use uefi_raw::protocol::network::http::HttpStatusCode;
use uefi_raw::protocol::network::ip4_config2::Ip4Config2Policy;
use uefi_raw::Ipv4Address;

/// 最大ダウンロードサイズ (2 MB)
pub const MAX_BODY: usize = 2 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct NewsItem {
    pub time: String,
    pub source: String,
    pub title: String,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BoardPost {
    pub time: String,
    pub via: String,
    pub author: String,
    pub message: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorldFeed {
    pub tick_count: u64,
    pub east_date: String,
    pub east_time: String,
    pub last_updated: String,
    pub spot: String,
    pub weather_cond: String,
    pub weather_temp: String,
    pub weather_wind: String,
    pub weather_forecast: String,
    pub ferry_status: String,
    pub ferry_next: String,
    pub ferry_route: String,
    pub signal_status: String,
    pub signal_latency: String,
    pub signal_nodes: String,
    pub news: Vec<NewsItem>,
    pub board: Vec<BoardPost>,
    pub kv: Vec<(String, String)>,
}

impl WorldFeed {
    pub fn kv_get(&self, key: &str) -> Option<&str> {
        self.kv.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    pub fn field(&self, name: &str) -> String {
        match name {
            "tick" => format!("{}", self.tick_count),
            "date" => self.east_date.clone(),
            "time" => self.east_time.clone(),
            "updated" => self.last_updated.clone(),
            "spot" => self.spot.clone(),
            "weather" => self.weather_cond.clone(),
            "temp" => self.weather_temp.clone(),
            "wind" => self.weather_wind.clone(),
            "forecast" => self.weather_forecast.clone(),
            "ferry" => self.ferry_status.clone(),
            "ferry_next" => self.ferry_next.clone(),
            "ferry_route" => self.ferry_route.clone(),
            "signal" => self.signal_status.clone(),
            "latency" => self.signal_latency.clone(),
            "nodes" => self.signal_nodes.clone(),
            "news" => self.news.first().map(|n| n.title.clone()).unwrap_or_default(),
            "news_body" => self.news.first().map(|n| n.body.clone()).unwrap_or_default(),
            "board" => self
                .board
                .first()
                .map(|b| format!("{}: {}", b.author, b.message))
                .unwrap_or_default(),
            other => self.kv_get(other).unwrap_or("").to_string(),
        }
    }
}

/// `/world/feed` のタブ区切りテキストを構造化する
pub fn parse_world_feed(text: &str) -> Result<WorldFeed, String> {
    let mut w = WorldFeed::default();
    let mut has_meta = false;

    for raw_line in text.lines() {
        let line = raw_line.trim_end_matches('\r');
        if line.is_empty() {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        match cols.first().copied().unwrap_or("") {
            "META" => {
                has_meta = true;
                w.tick_count = cols.get(1).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
                w.east_date = cols.get(2).unwrap_or(&"").to_string();
                w.east_time = cols.get(3).unwrap_or(&"").to_string();
                w.last_updated = cols.get(4).unwrap_or(&"").to_string();
                w.spot = cols.get(5).unwrap_or(&"").to_string();
            }
            "WEATHER" => {
                w.weather_cond = cols.get(1).unwrap_or(&"").to_string();
                w.weather_temp = cols.get(2).unwrap_or(&"").to_string();
                w.weather_wind = cols.get(3).unwrap_or(&"").to_string();
                w.weather_forecast = cols.get(4).unwrap_or(&"").to_string();
            }
            "FERRY" => {
                w.ferry_status = cols.get(1).unwrap_or(&"").to_string();
                w.ferry_next = cols.get(2).unwrap_or(&"").to_string();
                w.ferry_route = cols.get(3).unwrap_or(&"").to_string();
            }
            "SIGNAL" => {
                w.signal_status = cols.get(1).unwrap_or(&"").to_string();
                w.signal_latency = cols.get(2).unwrap_or(&"").to_string();
                w.signal_nodes = cols.get(3).unwrap_or(&"").to_string();
            }
            "NEWS" => {
                if let (Some(t), Some(src), Some(title)) = (cols.get(1), cols.get(2), cols.get(3)) {
                    w.news.push(NewsItem {
                        time: (*t).to_string(),
                        source: (*src).to_string(),
                        title: (*title).to_string(),
                        body: cols.get(4).copied().unwrap_or("").to_string(),
                    });
                }
            }
            "BOARD" => {
                if let (Some(t), Some(via), Some(author), Some(msg)) =
                    (cols.get(1), cols.get(2), cols.get(3), cols.get(4))
                {
                    w.board.push(BoardPost {
                        time: (*t).to_string(),
                        via: (*via).to_string(),
                        author: (*author).to_string(),
                        message: (*msg).to_string(),
                    });
                }
            }
            "KV" => {
                if let (Some(k), Some(v)) = (cols.get(1), cols.get(2)) {
                    w.kv.push(((*k).to_string(), (*v).to_string()));
                }
            }
            _ => {}
        }
    }

    if !has_meta {
        return Err(String::from("invalid world feed"));
    }
    Ok(w)
}

/// URL クエリパラメータ用にパーセントエンコードする (UTF-8 対応)
pub fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else if b == b' ' {
            out.push_str("%20");
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

/// 利用可能な NIC ハンドルを見つけ、DHCP で IPv4 アドレスが取れるまで待つ (最大約 8 秒)。
pub fn ensure_ip4() -> Result<Handle, String> {
    let handles = boot::find_handles::<Ip4Config2>()
        .map_err(|e| format!("no NIC (Ip4Config2): {:?}", e.status()))?;
    if handles.is_empty() {
        return Err(String::from("no NIC found (check QEMU virtio-net-pci)"));
    }

    let no_addr = Ipv4Address::default();
    let mut last_err = String::from("DHCP failed");

    for nic in handles {
        let Ok(mut cfg) = Ip4Config2::new(nic) else {
            continue;
        };
        if let Ok(info) = cfg.get_interface_info() {
            if info.station_addr != no_addr {
                return Ok(nic);
            }
        }
        if let Err(e) = cfg.set_policy(Ip4Config2Policy::DHCP) {
            last_err = format!("DHCP policy err: {:?}", e.status());
            continue;
        }
        for _ in 0..80 {
            boot::stall(100_000);
            if let Ok(info) = cfg.get_interface_info() {
                if info.station_addr != no_addr {
                    return Ok(nic);
                }
            }
        }
        last_err = String::from("DHCP timeout");
    }

    Err(last_err)
}

/// HTTP GET を送り、レスポンスボディを丸ごと返す。
pub fn http_get(url: &str) -> Result<Vec<u8>, String> {
    if !url.starts_with("http://") {
        return Err(String::from("UEFI HTTP supports http:// bridge URL"));
    }
    let nic = ensure_ip4()?;
    let mut http = HttpHelper::new(nic).map_err(|e| format!("http init: {:?}", e.status()))?;
    http.configure().map_err(|e| format!("http cfg: {:?}", e.status()))?;
    http.request_get(url).map_err(|e| format!("http req: {:?}", e.status()))?;

    let rsp = http
        .response_first(true)
        .map_err(|e| format!("http rsp: {:?}", e.status()))?;

    if rsp.status != HttpStatusCode::STATUS_200_OK {
        return Err(format!("HTTP {:?}", rsp.status));
    }

    let content_len = rsp
        .headers
        .iter()
        .find(|(k, _)| k == "content-length")
        .and_then(|(_, v)| v.trim().parse::<usize>().ok());

    let mut body = rsp.body;
    if body.len() > MAX_BODY {
        body.truncate(MAX_BODY);
        return Ok(body);
    }

    loop {
        if let Some(total) = content_len {
            if body.len() >= total {
                break;
            }
        }
        if body.len() >= MAX_BODY {
            break;
        }
        match http.response_more() {
            Ok(chunk) if !chunk.is_empty() => {
                let remain = MAX_BODY - body.len();
                let take = chunk.len().min(remain);
                body.extend_from_slice(&chunk[..take]);
            }
            _ => break,
        }
    }

    Ok(body)
}

fn norm_base(server: &str) -> String {
    server.trim().trim_end_matches('/').to_string()
}

/// 中継サーバーで画像検索し、(タイトル, 画像URL) の一覧を返す
pub fn search_images(server: &str, query: &str) -> Result<Vec<(String, String)>, String> {
    let url = format!("{}/search?q={}", norm_base(server), url_encode(query.trim()));
    let bytes = http_get(&url)?;
    let text = String::from_utf8_lossy(&bytes);
    let mut out = Vec::new();
    for line in text.lines() {
        if let Some((title, img_url)) = line.split_once('\t') {
            let t = title.trim();
            let u = img_url.trim();
            if !u.is_empty() {
                out.push((t.to_string(), u.to_string()));
            }
        }
    }
    Ok(out)
}

/// 中継サーバー経由で画像を取得し、.vpr バイト列を返す
pub fn fetch_vpr(server: &str, img_url: &str, w: u16, h: u16) -> Result<Vec<u8>, String> {
    let url = format!(
        "{}/fetch?url={}&w={}&h={}",
        norm_base(server),
        url_encode(img_url.trim()),
        w,
        h
    );
    let bytes = http_get(&url)?;
    if bytes.len() < 8 || &bytes[..4] != b"VPR1" {
        let preview = String::from_utf8_lossy(&bytes[..bytes.len().min(80)]);
        return Err(format!("invalid vpr: {}", preview));
    }
    Ok(bytes)
}

/// 中継サーバーから東暦世界の最新フィード (/world/feed) を取得する
pub fn fetch_world_feed(server: &str) -> Result<WorldFeed, String> {
    let url = format!("{}/world/feed", norm_base(server));
    let bytes = http_get(&url)?;
    let text = String::from_utf8_lossy(&bytes);
    parse_world_feed(&text)
}

/// 掲示板へ投稿する
pub fn post_board(server: &str, author: &str, message: &str) -> Result<(), String> {
    let a = if author.trim().is_empty() { "Lunade User" } else { author.trim() };
    let m = message.trim();
    if m.is_empty() {
        return Err(String::from("empty message"));
    }
    let url = format!(
        "{}/world/board/post?author={}&message={}&via=Lunade%20OS",
        norm_base(server),
        url_encode(a),
        url_encode(m)
    );
    let bytes = http_get(&url)?;
    let resp = String::from_utf8_lossy(&bytes);
    if !resp.starts_with("OK") {
        return Err(format!("board post failed: {}", resp));
    }
    Ok(())
}

/// 共有 KV から値を取得する
pub fn kv_get(server: &str, key: &str) -> Result<String, String> {
    let url = format!("{}/world/kv/get?key={}", norm_base(server), url_encode(key.trim()));
    let bytes = http_get(&url)?;
    Ok(String::from_utf8_lossy(&bytes).trim_end_matches(['\r', '\n']).to_string())
}

/// 共有 KV に値を保存する
pub fn kv_set(server: &str, key: &str, value: &str) -> Result<String, String> {
    let url = format!(
        "{}/world/kv/set?key={}&value={}",
        norm_base(server),
        url_encode(key.trim()),
        url_encode(value.trim())
    );
    let bytes = http_get(&url)?;
    Ok(String::from_utf8_lossy(&bytes).trim_end_matches(['\r', '\n']).to_string())
}

/// サーバー側の定期更新を手動トリガーする
pub fn trigger_world_tick(server: &str) -> Result<String, String> {
    let url = format!("{}/world/tick", norm_base(server));
    let bytes = http_get(&url)?;
    Ok(String::from_utf8_lossy(&bytes).to_string())
}

/// ブリッジ上の任意パス、または /page?url=... でテキストを取得する
pub fn fetch_text(server: &str, path_or_url: &str) -> Result<String, String> {
    let t = path_or_url.trim();
    let url = if t.starts_with("http://") || t.starts_with("https://") {
        format!("{}/page?url={}", norm_base(server), url_encode(t))
    } else if t.starts_with('/') {
        format!("{}{}", norm_base(server), t)
    } else {
        format!("{}/{}", norm_base(server), t)
    };
    let bytes = http_get(&url)?;
    Ok(String::from_utf8_lossy(&bytes).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_world_feed_and_fields() {
        let sample = "\
META\t7\tとおれき 2045ねん 3がつ 12にち (りつ)\t12:040:010\t2045/03/12\tUSSO
WEATHER\tはれ\t21\tみなみ 3m\tよい てんき
FERRY\tつうじょお うんこお\t13:010\tほんとお <-> みっどうす
SIGNAL\tりょおこお (OK)\t22\t14
NEWS\t12:030\tわおん にっぽお\tみだし\tほんぶん
BOARD\t12:020\tWeb\tりつと\tこんにちは
KV\tmotd\tげんき
";
        let w = parse_world_feed(sample).unwrap();
        assert_eq!(w.tick_count, 7);
        assert_eq!(w.weather_cond, "はれ");
        assert_eq!(w.weather_temp, "21");
        assert_eq!(w.news.len(), 1);
        assert_eq!(w.board.len(), 1);
        assert_eq!(w.board[0].via, "Web");
        assert_eq!(w.field("motd"), "げんき");
        assert_eq!(w.field("weather"), "はれ");
    }
}
