//! USB HID ポインタ (マウス / タブレット) 用の最小実装。
//!
//! QEMU の aarch64 ファームウェア (ArmVirt) には UsbMouseDxe が入っていないので、
//! SimplePointer / AbsolutePointer は生えない。そこで UsbIo から直接
//! レポートディスクリプタを読んで解釈し、割り込み転送で届くレポートを自前で読む。
//!
//! ここは UEFI に依存しない純粋なロジックだけ (ホストでテストできる)。

use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

// ---------------------------------------------------------------- Layout

/// レポート内の 1 フィールド (ビット単位の位置と範囲)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Field {
    pub bit_off: u32,
    pub bits: u32,
    pub signed: bool,
    pub relative: bool,
    pub min: i32,
    pub max: i32,
}

/// ポインタとして使うのに必要な最小限のレイアウト (X / Y / ボタン1)
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    pub x: Option<Field>,
    pub y: Option<Field>,
    pub btn_off: Option<u32>,
    pub report_id: Option<u8>,
    /// このレポートが使う総ビット数 (Report ID の 8bit を含む)
    pub bits: u32,
}

/// 1 回分のレポートを解釈した結果
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
    pub left: bool,
    pub x: i32,
    pub y: i32,
    /// true なら x,y は絶対座標 (xr,yr がその範囲)。false なら相対移動量
    pub abs: bool,
    pub xr: (i32, i32),
    pub yr: (i32, i32),
}

fn get_bits(d: &[u8], off: u32, n: u32) -> Option<u32> {
    if n == 0 || n > 32 || ((off + n + 7) / 8) as usize > d.len() {
        return None;
    }
    let mut v = 0u32;
    for b in 0..n {
        let bit = off + b;
        let byte = d[(bit / 8) as usize];
        v |= (((byte >> (bit % 8)) & 1) as u32) << b;
    }
    Some(v)
}

impl Field {
    pub fn read(&self, d: &[u8]) -> Option<i32> {
        let raw = get_bits(d, self.bit_off, self.bits)?;
        if self.signed && self.bits < 32 && raw & (1 << (self.bits - 1)) != 0 {
            Some((raw | !((1u32 << self.bits) - 1)) as i32)
        } else {
            Some(raw as i32)
        }
    }
}

impl Layout {
    /// QEMU の usb-tablet 既知のレイアウト (ディスクリプタが取れない時の保険)。
    /// レポート: [ボタン(3bit+pad5), X(16bit), Y(16bit), wheel(8bit)]、座標は 0..32767
    pub fn qemu_tablet() -> Self {
        let f = |bit_off| Field { bit_off, bits: 16, signed: false, relative: false, min: 0, max: 32767 };
        Self { x: Some(f(8)), y: Some(f(24)), btn_off: Some(0), report_id: None, bits: 48 }
    }

    pub fn is_pointer(&self) -> bool {
        self.x.is_some() && self.y.is_some()
    }

    /// レポート 1 個ぶんのバイト数
    pub fn report_bytes(&self) -> usize {
        ((self.bits + 7) / 8) as usize
    }

    pub fn decode(&self, rep: &[u8]) -> Option<Sample> {
        if let Some(id) = self.report_id {
            if rep.first() != Some(&id) {
                return None;
            }
        }
        let (fx, fy) = (self.x?, self.y?);
        let left = match self.btn_off {
            Some(o) => get_bits(rep, o, 1)? != 0,
            None => false,
        };
        Some(Sample {
            left,
            x: fx.read(rep)?,
            y: fy.read(rep)?,
            abs: !fx.relative,
            xr: (fx.min, fx.max),
            yr: (fy.min, fy.max),
        })
    }
}

// ---------------------------------------------------------------- Parser

/// HID レポートディスクリプタを読んで、X / Y / ボタン1 の位置を取り出す。
/// (short item のみ対応。Report ID が複数ある場合は X/Y を含む最初のレポートを使う)
pub fn parse_descriptor(d: &[u8]) -> Layout {
    let mut lay = Layout::default();

    // global
    let mut usage_page = 0u32;
    let mut lmin = 0i32;
    let mut lmax_u = 0u32;
    let mut lmax_s = 0i32;
    let mut rsize = 0u32;
    let mut rcount = 0u32;
    // local
    let mut usages: Vec<u32> = Vec::new();
    let mut umin: Option<u32> = None;
    let mut umax = 0u32;

    let mut bit_pos = 0u32;
    let mut i = 0usize;

    while i < d.len() {
        let b = d[i];
        if b == 0xFE {
            // long item: 読み飛ばす
            let l = *d.get(i + 1).unwrap_or(&0) as usize;
            i += 3 + l;
            continue;
        }
        let size = match b & 3 {
            0 => 0,
            1 => 1,
            2 => 2,
            _ => 4,
        };
        let typ = (b >> 2) & 3;
        let tag = b >> 4;
        if i + 1 + size > d.len() {
            break;
        }
        let mut uv = 0u32;
        for k in 0..size {
            uv |= (d[i + 1 + k] as u32) << (8 * k);
        }
        let sv = match size {
            1 => uv as u8 as i8 as i32,
            2 => uv as u16 as i16 as i32,
            _ => uv as i32,
        };
        i += 1 + size;

        match typ {
            // Main
            0 => {
                if tag == 8 {
                    // Input
                    let constant = uv & 1 != 0;
                    let relative = uv & 4 != 0;
                    let max = if lmin >= 0 { lmax_u as i32 } else { lmax_s };
                    if !constant {
                        for k in 0..rcount {
                            let usage = if !usages.is_empty() {
                                Some(*usages.get(k as usize).unwrap_or(usages.last().unwrap()))
                            } else {
                                umin.filter(|m| m + k <= umax).map(|m| m + k)
                            };
                            let Some(usage) = usage else { continue };
                            let off = bit_pos + k * rsize;
                            let field = Field {
                                bit_off: off,
                                bits: rsize,
                                signed: lmin < 0,
                                relative,
                                min: lmin,
                                max,
                            };
                            match (usage_page, usage) {
                                (9, 1) if lay.btn_off.is_none() => lay.btn_off = Some(off),
                                (1, 0x30) if lay.x.is_none() => lay.x = Some(field),
                                (1, 0x31) if lay.y.is_none() => lay.y = Some(field),
                                _ => {}
                            }
                        }
                    }
                    bit_pos += rcount * rsize;
                    lay.bits = bit_pos;
                }
                // どの Main アイテムでも local はクリア
                usages.clear();
                umin = None;
                umax = 0;
            }
            // Global
            1 => match tag {
                0 => usage_page = uv,
                1 => lmin = sv,
                2 => {
                    lmax_u = uv;
                    lmax_s = sv;
                }
                7 => rsize = uv,
                8 => {
                    let id = uv as u8;
                    if lay.is_pointer() {
                        // 別レポートに入ったので、X/Y が見つかった方だけ使って終わり
                        break;
                    }
                    // これまで見たフィールドは別レポートのものなので捨てる
                    lay = Layout::default();
                    lay.report_id = Some(id);
                    bit_pos = 8;
                    lay.bits = 8;
                }
                9 => rcount = uv,
                _ => {}
            },
            // Local
            2 => match tag {
                0 => usages.push(if size == 4 { uv & 0xFFFF } else { uv }),
                1 => umin = Some(uv),
                2 => umax = uv,
                _ => {}
            },
            _ => {}
        }
    }
    lay
}

// ---------------------------------------------------------------- Queue

pub const SLOT: usize = 16;
const SLOTS: usize = 64;

#[derive(Clone, Copy)]
struct Slot {
    len: usize,
    data: [u8; SLOT],
}

/// 割り込み転送のコールバック (生産者) とメインループ (消費者) の間の SPSC リング。
pub struct Queue {
    slots: UnsafeCell<[Slot; SLOTS]>,
    head: AtomicUsize, // 次に書く位置 (コールバックだけが進める)
    tail: AtomicUsize, // 次に読む位置 (メインループだけが進める)
    /// 直近の転送エラー (UsbTransferStatus のビット)。0 ならエラー無し
    pub err: AtomicU32,
    /// コールバックが呼ばれた回数
    pub calls: AtomicU32,
}

// head/tail の Acquire/Release で受け渡しを守っている
unsafe impl Sync for Queue {}

impl Queue {
    pub fn new() -> Self {
        Self {
            slots: UnsafeCell::new([Slot { len: 0, data: [0; SLOT] }; SLOTS]),
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
            err: AtomicU32::new(0),
            calls: AtomicU32::new(0),
        }
    }

    /// 生産者側 (コールバック) から呼ぶ。いっぱいなら捨てる。
    pub fn push(&self, d: &[u8]) {
        let h = self.head.load(Ordering::Relaxed);
        let t = self.tail.load(Ordering::Acquire);
        if h.wrapping_sub(t) >= SLOTS {
            return;
        }
        let n = d.len().min(SLOT);
        unsafe {
            let slot = &mut (*self.slots.get())[h % SLOTS];
            slot.data[..n].copy_from_slice(&d[..n]);
            slot.len = n;
        }
        self.head.store(h.wrapping_add(1), Ordering::Release);
    }

    /// 消費者側 (メインループ) から呼ぶ。
    pub fn pop(&self) -> Option<([u8; SLOT], usize)> {
        let t = self.tail.load(Ordering::Relaxed);
        let h = self.head.load(Ordering::Acquire);
        if t == h {
            return None;
        }
        let slot = unsafe { (*self.slots.get())[t % SLOTS] };
        self.tail.store(t.wrapping_add(1), Ordering::Release);
        Some((slot.data, slot.len))
    }
}