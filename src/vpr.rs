//! .vpr — 東暦の画像ファイル (最大 1024 x 1024)。
//!
//! 和温陣国のサイト (https://toreki.kgar.f5.si/Waon-Jinkoku/) の png / webp は
//! `tools/png2vpr.py` で .vpr にできる。
//!
//! ```text
//! 0   4  "VPR1"
//! 4   2  はば   (u16 LE, 1..=1024)
//! 6   2  たかさ (u16 LE, 1..=1024)
//! 8   2  いろの かず (u16 LE)  0 = フルカラー / 1..=256 = パレット
//! 10  .. パレット: いろの かず x 4 バイト (R G B A)        … パレットのときだけ
//!     .. 本体 (RLE。左上から右へ、上から下へ):
//!          くりかえし (1..=255) の 1 バイト + 色
//!          色 = パレットなら番号 1 バイト / フルカラーなら R G B A の 4 バイト
//! ```
//!
//! A (不透明度) が 128 未満の画素は透明として描かない。
//! 壊れたファイルでもパニックしない (どこかで足りなければ Err)。

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

pub const MAGIC: &[u8; 4] = b"VPR1";
pub const MAX_SIDE: usize = 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub w: usize,
    pub h: usize,
    /// 0xAARRGGBB
    pub px: Vec<u32>,
}

impl Image {
    #[allow(dead_code)]
    pub fn pixel(&self, x: usize, y: usize) -> u32 {
        self.px[y * self.w + x]
    }
}

fn pack(r: u8, g: u8, b: u8, a: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | b as u32
}

pub fn decode(data: &[u8]) -> Result<Image, &'static str> {
    if data.len() < 10 || &data[0..4] != MAGIC {
        return Err("VPR ja ない");
    }
    let w = u16::from_le_bytes([data[4], data[5]]) as usize;
    let h = u16::from_le_bytes([data[6], data[7]]) as usize;
    let colors = u16::from_le_bytes([data[8], data[9]]) as usize;
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE {
        return Err("おおきさ ga ただしくない (1024 x 1024 まで)");
    }
    if colors > 256 {
        return Err("いろ ga おおすぎる");
    }
    let mut pos = 10;
    let mut pal = Vec::with_capacity(colors);
    if colors > 0 {
        let end = pos + colors * 4;
        if data.len() < end {
            return Err("パレット ga たりない");
        }
        for c in data[pos..end].chunks_exact(4) {
            pal.push(pack(c[0], c[1], c[2], c[3]));
        }
        pos = end;
    }
    let total = w * h;
    let mut px = Vec::with_capacity(total);
    while px.len() < total {
        let Some(&run) = data.get(pos) else { return Err("データ ga たりない") };
        pos += 1;
        if run == 0 {
            return Err("くりかえし ga 0");
        }
        let c = if colors > 0 {
            let Some(&i) = data.get(pos) else { return Err("データ ga たりない") };
            pos += 1;
            match pal.get(i as usize) {
                Some(c) => *c,
                None => return Err("パレット no ばんごお ga へん"),
            }
        } else {
            let Some(b) = data.get(pos..pos + 4) else { return Err("データ ga たりない") };
            pos += 4;
            pack(b[0], b[1], b[2], b[3])
        };
        if px.len() + run as usize > total {
            return Err("データ ga おおすぎる");
        }
        px.extend(core::iter::repeat(c).take(run as usize));
    }
    Ok(Image { w, h, px })
}

pub fn encode(w: usize, h: usize, px: &[u32]) -> Result<Vec<u8>, &'static str> {
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE || px.len() != w * h {
        return Err("おおきさ ga ただしくない");
    }
    let mut index: BTreeMap<u32, u8> = BTreeMap::new();
    let mut pal: Vec<u32> = Vec::new();
    let mut paletted = true;
    for &c in px {
        if !index.contains_key(&c) {
            if pal.len() >= 256 {
                paletted = false;
                break;
            }
            index.insert(c, pal.len() as u8);
            pal.push(c);
        }
    }
    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&(w as u16).to_le_bytes());
    out.extend_from_slice(&(h as u16).to_le_bytes());
    out.extend_from_slice(&(if paletted { pal.len() as u16 } else { 0 }).to_le_bytes());
    let put = |out: &mut Vec<u8>, c: u32| {
        out.extend_from_slice(&[(c >> 16) as u8, (c >> 8) as u8, c as u8, (c >> 24) as u8]);
    };
    if paletted {
        for &c in &pal {
            put(&mut out, c);
        }
    }
    let mut i = 0;
    while i < px.len() {
        let c = px[i];
        let mut run = 1;
        while i + run < px.len() && px[i + run] == c && run < 255 {
            run += 1;
        }
        out.push(run as u8);
        if paletted {
            out.push(index[&c]);
        } else {
            put(&mut out, c);
        }
        i += run;
    }
    Ok(out)
}

/// 画面に出す大きさ。縦横比を保ち、max_w x max_h に収める。want_w が 0 なら元の幅
pub fn fit(img_w: usize, img_h: usize, want_w: usize, max_w: usize, max_h: usize) -> (usize, usize) {
    let mut w = if want_w == 0 { img_w } else { want_w };
    w = w.clamp(1, max_w.max(1));
    let mut h = (img_h * w).div_ceil(img_w.max(1)).max(1);
    if h > max_h {
        h = max_h.max(1);
        w = (img_w * h / img_h.max(1)).max(1);
    }
    (w, h)
}

/// 最初に ESP に置く見本 (三日月 + 星)。バイナリを持たずに済むように、ここで描く
pub fn sample_moon() -> Vec<u8> {
    const N: usize = 96;
    let mut px = alloc::vec![0u32; N * N];
    let mut seed: u32 = 0x1234_5678;
    for y in 0..N {
        for x in 0..N {
            // 夜空: 上が濃い藍、下が少し明るい
            let t = y as u32 * 255 / N as u32;
            let (r, g, b) = (10 + t / 12, 16 + t / 8, 40 + t / 3);
            let mut c = pack(r as u8, g as u8, b as u8, 255);
            // 月: 大きい円から、ずらした円を引く
            let d = |cx: i32, cy: i32| {
                let (dx, dy) = (x as i32 - cx, y as i32 - cy);
                dx * dx + dy * dy
            };
            if d(44, 50) <= 30 * 30 && d(58, 40) > 27 * 27 {
                c = pack(236, 240, 252, 255);
            }
            // 星
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            if seed >> 24 < 3 && d(44, 50) > 33 * 33 {
                c = pack(255, 255, 255, 255);
            }
            px[y * N + x] = c;
        }
    }
    encode(N, N, &px).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_palette_and_truecolor() {
        let mut px = Vec::new();
        for i in 0..64 * 48 {
            px.push(pack((i % 7) as u8 * 30, 10, 200, if i % 11 == 0 { 0 } else { 255 }));
        }
        let b = encode(64, 48, &px).unwrap();
        assert_eq!(decode(&b).unwrap(), Image { w: 64, h: 48, px: px.clone() });
        assert_eq!(u16::from_le_bytes([b[8], b[9]]), 14); // パレット

        // 300 色 → フルカラー
        let px: Vec<u32> = (0..300u32).map(|i| pack(i as u8, (i / 2) as u8, (i % 5) as u8, 255)).collect();
        let b = encode(300, 1, &px).unwrap();
        assert_eq!(u16::from_le_bytes([b[8], b[9]]), 0);
        assert_eq!(decode(&b).unwrap().px, px);
    }

    #[test]
    fn long_runs_split_at_255() {
        let px = alloc::vec![pack(1, 2, 3, 255); 1000];
        let b = encode(1000, 1, &px).unwrap();
        assert_eq!(decode(&b).unwrap().px, px);
    }

    #[test]
    fn max_size_ok_and_oversize_rejected() {
        let px = alloc::vec![pack(9, 9, 9, 255); 1024 * 1024];
        let b = encode(1024, 1024, &px).unwrap();
        assert!(b.len() < 20_000);
        assert_eq!(decode(&b).unwrap().w, 1024);
        assert!(encode(1025, 1, &alloc::vec![0; 1025]).is_err());
        let mut bad = b.clone();
        bad[4..6].copy_from_slice(&2000u16.to_le_bytes());
        assert!(decode(&bad).is_err());
    }

    #[test]
    fn broken_files_never_panic() {
        let good = sample_moon();
        assert!(decode(&good).is_ok());
        // どこで切っても、どこを壊しても、Err になるだけ
        for n in 0..good.len().min(400) {
            let _ = decode(&good[..n]);
        }
        let mut seed = 99u32;
        for _ in 0..3000 {
            let mut v = good.clone();
            for _ in 0..4 {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let i = (seed >> 8) as usize % v.len();
                v[i] = (seed >> 3) as u8;
            }
            let _ = decode(&v);
        }
        assert!(decode(b"").is_err());
        assert!(decode(b"PNG....").is_err());
    }

    #[test]
    fn zero_run_and_overrun_are_errors() {
        let mut b = Vec::new();
        b.extend_from_slice(MAGIC);
        b.extend_from_slice(&2u16.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&0u16.to_le_bytes());
        let mut z = b.clone();
        z.extend_from_slice(&[0, 1, 2, 3, 255]);
        assert!(decode(&z).is_err());
        let mut o = b.clone();
        o.extend_from_slice(&[3, 1, 2, 3, 255]);
        assert!(decode(&o).is_err());
    }

    #[test]
    fn fit_keeps_aspect() {
        assert_eq!(fit(100, 50, 0, 400, 300), (100, 50));
        assert_eq!(fit(100, 50, 200, 400, 300), (200, 100));
        assert_eq!(fit(1024, 1024, 0, 400, 300), (300, 300));
        assert_eq!(fit(100, 50, 900, 400, 300), (400, 200));
    }

    #[test]
    fn sample_is_small() {
        let b = sample_moon();
        assert!(b.len() > 100 && b.len() < 12_000, "{}", b.len());
        let img = decode(&b).unwrap();
        assert_eq!((img.w, img.h), (96, 96));
    }
}