//! Lunade OS (Monsanpas / 東暦IT) — aarch64 UEFI 版の再現
//!
//! GOP フレームバッファへの自前描画 + Pointer / キーボード入力。
//! 文字は 8x8 ビットマップフォント (ASCII + ひらがな + 一部カタカナ)。
//! 描画は物理解像度で行い、UI は解像度に応じて整数倍 (`Canvas::s`) に拡大する。

#![no_main]
#![no_std]

extern crate alloc;

mod cfg;
mod east;
mod font16;
mod font32;
mod gpxv;
mod hid;
mod ime;
mod lang;
mod net;
mod portal;
mod sites_tr;
mod studio;
mod vpr;
mod web;
mod xv;

use alloc::boxed::Box;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use font8x8::legacy::{BASIC_LEGACY, HIRAGANA_LEGACY};
use ime::Ime;
use lang::{tr, Lang, K};
use uefi::boot::{OpenProtocolAttributes, OpenProtocolParams, ScopedProtocol, SearchType};
use uefi::prelude::*;
use uefi::proto::console::gop::{BltOp, BltPixel, BltRegion, GraphicsOutput};
use uefi::proto::console::pointer::Pointer;
use uefi::proto::unsafe_protocol;
use uefi::proto::console::text::{Key, ScanCode};
use uefi::StatusExt;
use uefi::CString16;
use uefi_raw::protocol::console::{AbsolutePointerProtocol as RawAbsolutePointer, AbsolutePointerState};
use uefi_raw::protocol::usb::io::UsbIoProtocol;
use uefi_raw::protocol::usb::{DataDirection, DeviceDescriptor, DeviceRequest, EndpointDescriptor, InterfaceDescriptor, UsbTransferStatus};
use core::ffi::c_void;
use core::sync::atomic::Ordering;

const TITLE_H: i32 = 24;
/// ブラウザ (Diijang) の内容領域の大きさ
const WEB_W: i32 = 800;
const WEB_H: i32 = 460;
/// Diijang の本文の文字倍率 (8x8 ドットの 2 倍 = 16px)。見出しは 3 倍
const WEB_TS: i32 = 2;
const WEB_HS: i32 = 3;
/// Diijang の上のタブ列 / ツールバー / 下の帯 の高さ
const WEB_TAB_H: i32 = 28;
const WEB_TOOL_H: i32 = 36;
const WEB_BAR_H: i32 = 28;
const WEB_BTN: i32 = 28;
/// タブ 1 枚の幅 (6 枚 + 新規ボタンが横幅に収まる)
const WEB_TAB_W: i32 = 124;
/// ページ本文の描きはじめ (アクセント線の下)
const WEB_PAGE_Y: i32 = WEB_TAB_H + WEB_TOOL_H + 8;
/// 文書の最大文字数
const DOC_MAX: usize = 8000;
/// 選ぶ解像度の上限。重い場合は小さくする
const MAX_W: usize = 3840;
const MAX_H: usize = 2160;
/// マウス速度 (大きいほど速い)
const MOUSE_SPEED: i32 = 2;
/// 矢印キーでのカーソル移動量 (px)
const KEY_STEP: i32 = 16;

#[derive(Debug)]
#[repr(transparent)]
#[unsafe_protocol("8d59d32b-c655-4ae9-9b15-f25904992a43")]
struct AbsolutePointer(RawAbsolutePointer);

impl AbsolutePointer {
    fn reset(&mut self) {
        unsafe { let _ = (self.0.reset)(&mut self.0, false.into()); }
    }

    fn read_state(&mut self) -> uefi::Result<Option<AbsolutePointerState>> {
        let mut state = AbsolutePointerState::default();
        let status = unsafe { (self.0.get_state)(&self.0, &mut state) };
        if status == Status::NOT_READY { Ok(None) } else { status.to_result_with_val(|| Some(state)) }
    }

    fn bounds(&self) -> (u64, u64, u64, u64) {
        let mode = unsafe { &*self.0.mode };
        (mode.absolute_min_x, mode.absolute_max_x, mode.absolute_min_y, mode.absolute_max_y)
    }
}

// ---------------------------------------------------------------- USB HID (UsbIo 直読み)
//
// QEMU の ArmVirt ファームウェアには UsbMouseDxe が無く、USB マウス / タブレットに
// SimplePointer も AbsolutePointer も付かない。UsbBusDxe が出す EFI_USB_IO_PROTOCOL を
// 直接使って HID レポートを読む。

#[derive(Debug)]
#[repr(transparent)]
#[unsafe_protocol("2b2f68d6-0cd2-44cf-8e8b-bba20b1b5b75")]
struct UsbIo(UsbIoProtocol);

impl UsbIo {
    fn interface(&mut self) -> Option<InterfaceDescriptor> {
        let mut d: InterfaceDescriptor = unsafe { core::mem::zeroed() };
        let st = unsafe { (self.0.get_interface_descriptor)(&mut self.0, &mut d) };
        if st == Status::SUCCESS { Some(d) } else { None }
    }

    fn device(&mut self) -> Option<DeviceDescriptor> {
        let mut d: DeviceDescriptor = unsafe { core::mem::zeroed() };
        let st = unsafe { (self.0.get_device_descriptor)(&mut self.0, &mut d) };
        if st == Status::SUCCESS { Some(d) } else { None }
    }

    fn endpoint(&mut self, index: u8) -> Option<EndpointDescriptor> {
        let mut d: EndpointDescriptor = unsafe { core::mem::zeroed() };
        let st = unsafe { (self.0.get_endpoint_descriptor)(&mut self.0, index, &mut d) };
        if st == Status::SUCCESS { Some(d) } else { None }
    }

    fn control_in(&mut self, request_type: u8, request: u8, value: u16, index: u16, len: usize) -> Result<Vec<u8>, Status> {
        let mut buf = vec![0u8; len];
        let mut req = DeviceRequest { request_type, request, value, index, length: len as u16 };
        let mut ts = UsbTransferStatus::SUCCESS;
        let st = unsafe {
            (self.0.control_transfer)(
                &mut self.0,
                &mut req,
                DataDirection::DATA_IN,
                3000,
                buf.as_mut_ptr() as *mut c_void,
                len,
                &mut ts,
            )
        };
        if st == Status::SUCCESS { Ok(buf) } else { Err(st) }
    }

    fn control_none(&mut self, request_type: u8, request: u8, value: u16, index: u16) -> bool {
        let mut req = DeviceRequest { request_type, request, value, index, length: 0 };
        let mut ts = UsbTransferStatus::SUCCESS;
        let st = unsafe {
            (self.0.control_transfer)(
                &mut self.0,
                &mut req,
                DataDirection::NO_DATA,
                3000,
                core::ptr::null_mut(),
                0,
                &mut ts,
            )
        };
        st == Status::SUCCESS
    }

    fn start_async(&mut self, ep: u8, interval: usize, len: usize, ctx: *mut c_void) -> Status {
        unsafe { (self.0.async_interrupt_transfer)(&mut self.0, ep, true.into(), interval, len, hid_callback, ctx) }
    }

    fn cancel_async(&mut self, ep: u8) {
        unsafe {
            let _ = (self.0.async_interrupt_transfer)(&mut self.0, ep, false.into(), 0, 0, hid_callback, core::ptr::null_mut());
        }
    }
}

/// 割り込み転送のコールバック。キューに積むだけにして、解釈はメインループでやる。
unsafe extern "efiapi" fn hid_callback(
    data: *mut c_void,
    len: usize,
    ctx: *mut c_void,
    status: UsbTransferStatus,
) -> Status {
    if ctx.is_null() {
        return Status::SUCCESS;
    }
    let q = unsafe { &*(ctx as *const hid::Queue) };
    q.calls.fetch_add(1, Ordering::Relaxed);
    if status != UsbTransferStatus::SUCCESS {
        q.err.store(status.bits(), Ordering::Relaxed);
        return Status::SUCCESS;
    }
    if !data.is_null() && len > 0 {
        q.push(unsafe { core::slice::from_raw_parts(data as *const u8, len) });
    }
    Status::SUCCESS
}

struct HidPointer {
    io: ScopedProtocol<UsbIo>,
    layout: hid::Layout,
    q: Box<hid::Queue>, // コールバックに生ポインタを渡すので Box で固定
    ep: u8,
    interval: usize,
    len: usize,
    note: String,
}

impl HidPointer {
    /// HID のマウス / タブレットなら転送を開始して返す。それ以外 (キーボード等) は触らない。
    fn probe(mut io: ScopedProtocol<UsbIo>) -> Result<Self, String> {
        let ifd = io.interface().ok_or_else(|| String::from("if:err"))?;
        let tag = format!("c{}s{}p{}", ifd.interface_class, ifd.interface_subclass, ifd.interface_protocol);
        // HID 以外、ブートキーボードは対象外 (キーボードは UsbKbDxe が使っている)
        if ifd.interface_class != 3 || ifd.interface_protocol == 1 {
            return Err(format!("{} skip", tag));
        }
        let iface = ifd.interface_number as u16;

        // 割り込み IN エンドポイントを探す
        let mut ep = None;
        for i in 0..ifd.num_endpoints {
            let e = io.endpoint(i).ok_or_else(|| format!("{} ep{}:err", tag, i))?;
            if e.attributes & 3 == 3 && e.endpoint_address & 0x80 != 0 {
                ep = Some(e);
                break;
            }
        }
        let ep = ep.ok_or_else(|| format!("{} no-int-in", tag))?;

        // レポートディスクリプタを取る。HID ディスクリプタで長さが分かればその長さ、
        // 駄目 / 失敗なら長めの 256 でも試す。経過は note に残す (診断表示用)。
        let mut note = String::new();
        let hd_len = (match io.control_in(0x81, 0x06, 0x2100, iface, 9) {
            Ok(d) if d.len() >= 9 && d[1] == 0x21 => Some(u16::from_le_bytes([d[7], d[8]]) as usize),
            Ok(_) => {
                note.push_str("hd:bad ");
                None
            }
            Err(e) => {
                note.push_str(&format!("hd:{:?} ", e));
                None
            }
        })
        .filter(|n| *n > 0 && *n <= 4096);
        let mut lens = Vec::new();
        if let Some(n) = hd_len {
            note.push_str(&format!("hd:{}B ", n));
            lens.push(n);
        }
        lens.push(256);
        let mut layout = None;
        for n in lens {
            match io.control_in(0x81, 0x06, 0x2200, iface, n) {
                Ok(desc) => {
                    let l = hid::parse_descriptor(&desc);
                    if l.is_pointer() {
                        layout = Some(l);
                    } else {
                        note.push_str(&format!("np{}B ", desc.len()));
                    }
                    break;
                }
                Err(e) => note.push_str(&format!("rd{}:{:?} ", n, e)),
            }
        }
        // QEMU (vendor 0x0627) の usb-tablet なら、ディスクリプタが取れなくても既知のレイアウトで読める
        if layout.is_none() && io.device().map(|d| d.id_vendor) == Some(0x0627) {
            layout = Some(hid::Layout::qemu_tablet());
            note.push_str("builtin ");
        }
        let layout = layout.ok_or_else(|| format!("{} {}", tag, note))?;

        let _ = io.control_none(0x21, 0x0A, 0, iface); // SET_IDLE(0)

        let q = Box::new(hid::Queue::new());
        let len = ((ep.max_packet_size & 0x7ff) as usize).max(layout.report_bytes()).clamp(1, hid::SLOT);
        let interval = (ep.interval as usize).clamp(1, 255);
        let st = io.start_async(ep.endpoint_address, interval, len, &*q as *const hid::Queue as *mut c_void);
        if st != Status::SUCCESS {
            return Err(format!("{} async:{:?}", tag, st));
        }
        Ok(Self { io, layout, q, ep: ep.endpoint_address, interval, len, note })
    }

    /// 転送エラーが出た時に、やり直す
    fn rearm(&mut self) {
        self.io.cancel_async(self.ep);
        let ctx = &*self.q as *const hid::Queue as *mut c_void;
        let _ = self.io.start_async(self.ep, self.interval, self.len, ctx);
    }
}

/// 開ける HID ポインタを全部開く。戻り値は (開けたもの, 見つかった UsbIo ハンドル数)
fn open_hid_pointers() -> (Vec<HidPointer>, usize, String) {
    let mut v = Vec::new();
    let mut found = 0;
    let mut log = String::new();
    if let Ok(handles) = boot::find_handles::<UsbIo>() {
        found = handles.len();
        for hd in handles {
            let opened = unsafe {
                boot::open_protocol::<UsbIo>(
                    OpenProtocolParams { handle: hd, agent: boot::image_handle(), controller: None },
                    OpenProtocolAttributes::GetProtocol,
                )
                .ok()
            };
            match opened {
                Some(io) => match HidPointer::probe(io) {
                    Ok(h) => {
                        log.push_str(&format!("ok {}| ", h.note));
                        v.push(h);
                    }
                    Err(m) => {
                        log.push_str(&m);
                        log.push_str(" | ");
                    }
                },
                None => log.push_str("open:err | "),
            }
        }
    }
    (v, found, log)
}

fn rgb(r: u8, g: u8, b: u8) -> BltPixel {
    BltPixel::new(r, g, b)
}

/// ミリ秒待つ。`boot::stall` の引数型が版によって違う場合はここだけ直す
/// (例: `boot::stall(core::time::Duration::from_millis(ms as u64))`)
fn wait_ms(ms: usize) {
    boot::stall(ms * 1000);
}

/// 現在時刻 (UNIX 秒)。RTC は UTC として扱い、タイムゾーン情報があれば補正する
fn now_unix_s() -> i64 {
    uefi::runtime::get_time()
        .map(|t| {
            let s = east::unix_from_ymdhms(
                t.year() as i64,
                t.month() as i64,
                t.day() as i64,
                t.hour() as i64,
                t.minute() as i64,
                t.second() as i64,
            );
            match t.time_zone() {
                Some(z) => s + z as i64 * 60,
                None => s,
            }
        })
        .unwrap_or(0)
}

/// sin (ラジアン)。no_std には三角関数が無いので多項式で近似する (針の描画には十分)
fn sin_f(x: f32) -> f32 {
    const PI: f32 = 3.141_592_7;
    const TAU: f32 = 6.283_185_5;
    let mut x = x - TAU * libm_floor(x / TAU + 0.5);
    if x > PI / 2.0 {
        x = PI - x;
    } else if x < -PI / 2.0 {
        x = -PI - x;
    }
    let x2 = x * x;
    x * (1.0 - x2 / 6.0 * (1.0 - x2 / 20.0 * (1.0 - x2 / 42.0 * (1.0 - x2 / 72.0))))
}

fn libm_floor(v: f32) -> f32 {
    let t = v as i32 as f32;
    if t > v { t - 1.0 } else { t }
}

/// 12 時方向から時計回りに centi (1/100 度) 回した方向の点 (中心 cx,cy・半径 r)
fn polar(cx: i32, cy: i32, centi: i64, r: i32) -> (i32, i32) {
    let rad = centi as f32 * 3.141_592_7 / 18000.0;
    let (sn, cs) = (sin_f(rad), sin_f(rad + 1.570_796_3));
    (cx + (r as f32 * sn + if sn >= 0.0 { 0.5 } else { -0.5 }) as i32, cy - (r as f32 * cs + if cs >= 0.0 { 0.5 } else { -0.5 }) as i32)
}

// ---- ファイル (起動したボリューム = QEMU なら esp/ ) ----

fn fs_open() -> Option<uefi::fs::FileSystem> {
    let sfs = boot::get_image_file_system(boot::image_handle()).ok()?;
    Some(uefi::fs::FileSystem::new(sfs))
}

/// ディレクトリの中身 (名前, ディレクトリか, サイズ)。ディレクトリが先、名前順
fn fs_list(dir: &str) -> Vec<(String, bool, u64)> {
    let mut v = Vec::new();
    let Some(mut fs) = fs_open() else { return v };
    let Ok(p) = CString16::try_from(dir) else { return v };
    if let Ok(it) = fs.read_dir(&*p) {
        for e in it.flatten() {
            let name = e.file_name().to_string();
            if name == "." || name == ".." {
                continue;
            }
            v.push((name, e.is_directory(), e.file_size()));
        }
    }
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.to_lowercase().cmp(&b.0.to_lowercase())));
    v
}

fn fs_read(path: &str) -> Option<Vec<u8>> {
    let mut fs = fs_open()?;
    let p = CString16::try_from(path).ok()?;
    fs.read(&*p).ok()
}

fn fs_write(path: &str, data: &[u8]) -> bool {
    let Some(mut fs) = fs_open() else { return false };
    let Ok(p) = CString16::try_from(path) else { return false };
    fs.write(&*p, data).is_ok()
}

fn fs_exists(path: &str) -> bool {
    let Some(mut fs) = fs_open() else { return false };
    let Ok(p) = CString16::try_from(path) else { return false };
    fs.try_exists(&*p).unwrap_or(false)
}

/// ディレクトリ + 名前 → パス ("\\" がルート)
fn fs_join(dir: &str, name: &str) -> String {
    if dir == "\\" {
        format!("\\{}", name)
    } else {
        format!("{}\\{}", dir, name)
    }
}

fn fs_parent(dir: &str) -> String {
    match dir.rfind('\\') {
        Some(0) | None => String::from("\\"),
        Some(i) => String::from(&dir[..i]),
    }
}

// ---------------------------------------------------------------- Canvas

/// 8x8 ビットマップ (LSB が左)。ASCII・ひらがな・一部のカタカナと句読点に対応。
fn glyph_bits(ch: char) -> Option<[u8; 8]> {
    let c = ch as u32;
    if c < 0x80 {
        return Some(BASIC_LEGACY[c as usize]);
    }
    if (0x3040..0x30a0).contains(&c) {
        return Some(HIRAGANA_LEGACY[(c - 0x3040) as usize]);
    }
    // font8x8 に無い文字 (東暦日本語の l 行 / sh 行と句読点) は自前で持つ
    let rows = match ch {
        'ラ' => ["..####..", "........", "########", ".....##.", "....##..", "..###...", ".##.....", "........"],
        'リ' => [".#...#..", ".#...#..", ".#...#..", ".#...#..", ".#...#..", ".....#..", "....#...", "..##...."],
        'ル' => [".#...#..", ".#...#.#", ".#...#.#", ".#..##.#", ".#.#.#.#", ".##..#.#", ".#...#.#", ".#..###."],
        'レ' => [".#......", ".#......", ".#......", ".#......", ".#....#.", ".#...#..", ".#.##...", ".##....."],
        'ロ' => [".######.", ".#....#.", ".#....#.", ".#....#.", ".#....#.", ".#....#.", ".######.", "........"],
        'シ' => ["##....#.", ".##....#", "......#.", ".....#..", "#...#...", "#..#....", ".##.....", "........"],
        'þ' => [".##.....", ".##.....", ".####...", ".##.##..", ".##.##..", ".####...", ".##.....", ".##....."],
        'Þ' => [".###....", ".##.##..", ".##.##..", ".###....", ".##.....", ".##.....", ".##.....", "........"],
        '。' => ["........", "........", "..###...", ".#...#..", ".#...#..", "..###...", "........", "........"],
        '、' => ["........", "........", "........", "........", "..##....", "..##....", "...#....", "..#....."],
        _ => return None,
    };
    let mut g = [0u8; 8];
    for (i, r) in rows.iter().enumerate() {
        for (col, b) in r.bytes().enumerate().take(8) {
            if b == b'#' {
                g[i] |= 1 << col;
            }
        }
    }
    Some(g)
}

struct Canvas {
    w: usize, // 論理サイズ (UI の座標系)
    h: usize,
    s: usize, // 論理 1px = 物理 s px
    pw: usize, // 物理サイズ (= GOP の解像度)
    ph: usize,
    buf: Vec<BltPixel>, // 物理解像度のバッファ
    /// true の間は、16x16 フォント (漢字・かな) があればそれで描く (2026年の日本語用)
    hi: bool,
}

impl Canvas {
    fn new(pw: usize, ph: usize, s: usize) -> Self {
        Self { w: pw / s, h: ph / s, s, pw, ph, buf: vec![BltPixel::new(0, 0, 0); pw * ph], hi: false }
    }

    /// 物理ピクセル座標で塗る
    fn rect_px(&mut self, x: i32, y: i32, rw: i32, rh: i32, c: BltPixel) {
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + rw).min(self.pw as i32);
        let y1 = (y + rh).min(self.ph as i32);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        for yy in y0..y1 {
            let row = yy as usize * self.pw;
            self.buf[row + x0 as usize..row + x1 as usize].fill(c);
        }
    }

    /// 論理座標で塗る (物理解像度に拡大して塗るので、ぼやけない)
    fn rect(&mut self, x: i32, y: i32, rw: i32, rh: i32, c: BltPixel) {
        let s = self.s as i32;
        self.rect_px(x * s, y * s, rw * s, rh * s, c);
    }

    fn put_px(&mut self, x: i32, y: i32, c: BltPixel) {
        if x >= 0 && y >= 0 && (x as usize) < self.pw && (y as usize) < self.ph {
            self.buf[y as usize * self.pw + x as usize] = c;
        }
    }

    /// 透明度 a (0..=256) で重ねる
    fn blend_px(&mut self, x: i32, y: i32, c: BltPixel, a: i32) {
        if a <= 0 || x < 0 || y < 0 || x as usize >= self.pw || y as usize >= self.ph {
            return;
        }
        let d = &mut self.buf[y as usize * self.pw + x as usize];
        if a >= 256 {
            *d = c;
            return;
        }
        let m = |dst: u8, src: u8| (dst as i32 + (((src as i32 - dst as i32) * a) >> 8)) as u8;
        *d = BltPixel::new(m(d.red, c.red), m(d.green, c.green), m(d.blue, c.blue));
    }

    /// 円 (論理座標で指定、物理解像度で描くので縁が滑らか)
    fn disc(&mut self, cx: i32, cy: i32, r: i32, c: BltPixel) {
        let s = self.s as i32;
        let (cx, cy, r) = (cx * s, cy * s, r * s);
        for dy in -r..=r {
            for dx in -r..=r {
                if dx * dx + dy * dy <= r * r {
                    self.put_px(cx + dx, cy + dy, c);
                }
            }
        }
    }

    /// 太さ th (論理 px) の線。物理解像度で引く
    fn line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, th: i32, c: BltPixel) {
        let s = self.s as i32;
        let (x0, y0, x1, y1) = (x0 * s, y0 * s, x1 * s, y1 * s);
        let t = (th * s).max(1);
        let (dx, dy) = (x1 - x0, y1 - y0);
        let n = dx.abs().max(dy.abs()).max(1);
        for i in 0..=n {
            self.rect_px(x0 + dx * i / n - t / 2, y0 + dy * i / n - t / 2, t, t, c);
        }
    }

    /// 32x32 4bit AA フォントを優先して描く。無ければ font16 -> font8x8 へフォールバック。
    fn glyph(&mut self, x: i32, y: i32, ch: char, scale: i32, c: BltPixel) {
        if let Some(g32) = font32::lookup(ch) {
            self.glyph32(x, y, g32, scale, c);
            return;
        }
        if self.hi {
            if let Some(g16) = font16::lookup(ch) {
                self.glyph16(x, y, g16, scale, c);
                return;
            }
        }
        let Some(g) = glyph_bits(ch) else { return };
        let s = self.s as i32;
        let px = scale * s; // 元の 1 ドットが物理で何 px か
        let (x0, y0) = (x * s, y * s);
        if px <= 1 {
            for (row, bits) in g.iter().enumerate() {
                for col in 0..8i32 {
                    if (*bits >> col) & 1 != 0 {
                        self.put_px(x0 + col, y0 + row as i32, c);
                    }
                }
            }
            return;
        }
        let bit = |ix: i32, iy: i32| -> i32 {
            if (0..8).contains(&ix) && (0..8).contains(&iy) && (g[iy as usize] >> ix) & 1 != 0 {
                256
            } else {
                0
            }
        };
        let n = 8 * px;
        for oy in 0..n {
            let sy = ((2 * oy + 1) * 256) / (2 * px) - 128; // ドット中心基準の 1/256 単位
            let (iy, fy) = (sy >> 8, sy & 255);
            for ox in 0..n {
                let sx = ((2 * ox + 1) * 256) / (2 * px) - 128;
                let (ix, fx) = (sx >> 8, sx & 255);
                let top = bit(ix, iy) * (256 - fx) + bit(ix + 1, iy) * fx;
                let bot = bit(ix, iy + 1) * (256 - fx) + bit(ix + 1, iy + 1) * fx;
                let v = (top * (256 - fy) + bot * fy) >> 16; // 0..=256
                let t = (v - 96).clamp(0, 64) * 4;
                let a = (t * t * (768 - 2 * t)) >> 16;
                self.blend_px(x0 + ox, y0 + oy, c, a);
            }
        }
    }

    /// 32x32 4bit グレースケールフォントを 8*scale*s px のセルに描く。
    fn glyph32(&mut self, x: i32, y: i32, g: &[u8; 512], scale: i32, c: BltPixel) {
        let s = self.s as i32;
        let total = 8 * scale * s;
        if total <= 0 {
            return;
        }
        let (x0, y0) = (x * s, y * s);
        if x0 + total <= 0 || y0 + total <= 0 || x0 >= self.pw as i32 || y0 >= self.ph as i32 {
            return;
        }
        let px_val = |ix: i32, iy: i32| -> i32 {
            if !(0..32).contains(&ix) || !(0..32).contains(&iy) {
                return 0;
            }
            let b = g[(iy as usize) * 16 + ((ix as usize) >> 1)];
            let nib = if (ix & 1) == 0 { b >> 4 } else { b & 0xF } as i32;
            if nib == 15 { 256 } else { nib * 17 }
        };

        if total == 32 {
            for oy in 0..32 {
                let row = oy * 16;
                for ox_pair in 0..16 {
                    let b = g[row + ox_pair];
                    if b == 0 {
                        continue;
                    }
                    let hi = (b >> 4) as i32;
                    let lo = (b & 0xF) as i32;
                    if hi > 0 {
                        let a = if hi == 15 { 256 } else { hi * 17 };
                        self.blend_px(x0 + ox_pair as i32 * 2, y0 + oy as i32, c, a);
                    }
                    if lo > 0 {
                        let a = if lo == 15 { 256 } else { lo * 17 };
                        self.blend_px(x0 + ox_pair as i32 * 2 + 1, y0 + oy as i32, c, a);
                    }
                }
            }
            return;
        }

        if total < 32 {
            // 縮小時はボックス平均 (エリアサンプリング) で細線を潰さず滑らかに描画
            for oy in 0..total {
                let sy0 = (oy * 32) / total;
                let sy1 = (((oy + 1) * 32 + total - 1) / total).min(32);
                for ox in 0..total {
                    let sx0 = (ox * 32) / total;
                    let sx1 = (((ox + 1) * 32 + total - 1) / total).min(32);
                    let mut sum = 0i32;
                    let mut cnt = 0i32;
                    for iy in sy0..sy1 {
                        for ix in sx0..sx1 {
                            sum += px_val(ix, iy);
                            cnt += 1;
                        }
                    }
                    if cnt > 0 && sum > 0 {
                        // 小さい文字でも線が痩せすぎないよう軽くコントラスト補正
                        let avg = sum / cnt;
                        let a = ((avg * 9) >> 3).min(256);
                        self.blend_px(x0 + ox, y0 + oy, c, a);
                    }
                }
            }
            return;
        }

        // 拡大時は双線形補間
        for oy in 0..total {
            let sy = ((2 * oy + 1) * 32 * 256) / (2 * total) - 128;
            let (iy, fy) = (sy >> 8, sy & 255);
            for ox in 0..total {
                let sx = ((2 * ox + 1) * 32 * 256) / (2 * total) - 128;
                let (ix, fx) = (sx >> 8, sx & 255);
                let top = px_val(ix, iy) * (256 - fx) + px_val(ix + 1, iy) * fx;
                let bot = px_val(ix, iy + 1) * (256 - fx) + px_val(ix + 1, iy + 1) * fx;
                let a = (top * (256 - fy) + bot * fy) >> 16;
                if a > 0 {
                    self.blend_px(x0 + ox, y0 + oy, c, a);
                }
            }
        }
    }

    /// 16x16 のビットマップを、8x8 と同じ大きさのセルに描く (フォールバック用)。
    /// 物理解像度で 16 px 以上あれば 1 ドット = 1 px 以上でくっきり出る。
    fn glyph16(&mut self, x: i32, y: i32, g: &[u16; 16], scale: i32, c: BltPixel) {
        let s = self.s as i32;
        let total = 8 * scale * s; // セルの物理ピクセル数
        let (x0, y0) = (x * s, y * s);
        let bit = |ix: i32, iy: i32| -> i32 {
            if (0..16).contains(&ix) && (0..16).contains(&iy) && (g[iy as usize] >> (15 - ix)) & 1 != 0 {
                256
            } else {
                0
            }
        };
        for oy in 0..total {
            let sy = ((2 * oy + 1) * 16 * 256) / (2 * total) - 128;
            let (iy, fy) = (sy >> 8, sy & 255);
            for ox in 0..total {
                let sx = ((2 * ox + 1) * 16 * 256) / (2 * total) - 128;
                let (ix, fx) = (sx >> 8, sx & 255);
                let top = bit(ix, iy) * (256 - fx) + bit(ix + 1, iy) * fx;
                let bot = bit(ix, iy + 1) * (256 - fx) + bit(ix + 1, iy + 1) * fx;
                let v = (top * (256 - fy) + bot * fy) >> 16; // 0..=256
                let t = (v - 64).clamp(0, 128) * 2;
                let a = (t * t * (768 - 2 * t)) >> 16;
                self.blend_px(x0 + ox, y0 + oy, c, a);
            }
        }
    }

    /// 結合文字 (U+0300 曖昧母音) の斜線。(x, y) はベースになる文字のセルの左上。
    fn slash(&mut self, x: i32, y: i32, scale: i32, c: BltPixel) {
        let px = scale * self.s as i32;
        let (x0, y0) = (x * self.s as i32, y * self.s as i32);
        let th = px.max(1); // 1 ドット分の太さ
        // 左上 → 右下 の斜線 (セルの上 1/8 〜 下 7/8)
        let steps = 6 * px;
        for i in 0..steps {
            let (dx, dy) = (px + i, px / 2 + i);
            self.rect_px(x0 + dx, y0 + dy, th, 1, c);
        }
    }

    fn text(&mut self, x: i32, y: i32, s: &str, scale: i32, c: BltPixel) {
        let mut cell = 0;
        for ch in s.chars() {
            if ch == ime::COMB {
                // 直前のセルに重ねる
                self.slash(x + (cell - 1).max(0) * 8 * scale, y, scale, c);
                continue;
            }
            self.glyph(x + cell * 8 * scale, y, ch, scale, c);
            cell += 1;
        }
    }

    /// 結合文字は幅を取らない
    fn text_width(s: &str, scale: i32) -> i32 {
        s.chars().filter(|c| *c != ime::COMB).count() as i32 * 8 * scale
    }

    fn text_center(&mut self, cx: i32, y: i32, s: &str, scale: i32, c: BltPixel) {
        let x = cx - Self::text_width(s, scale) / 2;
        self.text(x, y, s, scale, c);
    }

    /// 縦グラデーション (物理解像度の行ごとに塗るので縞が出ない)
    fn gradient(&mut self, top: (u8, u8, u8), bottom: (u8, u8, u8)) {
        let h = self.ph as i32;
        let w = self.pw as i32;
        for y in 0..h {
            let l = |a: u8, b: u8| (a as i32 + (b as i32 - a as i32) * y / h) as u8;
            self.rect_px(0, y, w, 1, rgb(l(top.0, bottom.0), l(top.1, bottom.1), l(top.2, bottom.2)));
        }
    }

    /// .vpr 画像を論理座標 (x, y) に (dw x dh) で描く (A < 128 は透明、clip_bottom 未満のみ)
    fn image(&mut self, x: i32, y: i32, img: &vpr::Image, dw: i32, dh: i32, clip_bottom: i32) {
        if dw <= 0 || dh <= 0 || img.w == 0 || img.h == 0 {
            return;
        }
        let s = self.s as i32;
        let (x0, y0) = (x * s, y * s);
        let (pw, ph) = (dw * s, dh * s);
        let max_py = (clip_bottom * s).min(self.ph as i32);
        let ox0 = (-x0).max(0);
        let ox1 = (self.pw as i32 - x0).min(pw);
        let oy0 = (-y0).max(0);
        let oy1 = (max_py - y0).min(ph);
        if ox0 >= ox1 || oy0 >= oy1 {
            return;
        }
        for oy in oy0..oy1 {
            let sy = (oy as usize * img.h) / ph as usize;
            let dst_row = (y0 + oy) as usize * self.pw;
            let src_row = sy * img.w;
            for ox in ox0..ox1 {
                let sx = (ox as usize * img.w) / pw as usize;
                let c = img.px[src_row + sx];
                if (c >> 24) >= 128 {
                    self.buf[dst_row + (x0 + ox) as usize] =
                        BltPixel::new((c >> 16) as u8, (c >> 8) as u8, c as u8);
                }
            }
        }
    }

    fn flush(&self, gop: &mut GraphicsOutput) {
        let _ = gop.blt(BltOp::BufferToVideo {
            buffer: &self.buf,
            src: BltRegion::Full,
            dest: (0, 0),
            dims: (self.pw, self.ph),
        });
    }
}

// ---------------------------------------------------------------- State

#[derive(Clone, Copy, PartialEq)]
enum App {
    Files,
    Docs,
    Studio,
    Calc,
    Clock,
    Web,
    Settings,
    Sat,
}

impl App {
    fn title(self) -> &'static str {
        match self {
            App::Files => tr(K::AppFiles),
            App::Docs => tr(K::AppDocs),
            App::Studio => tr(K::AppStudio),
            App::Calc => tr(K::AppCalc),
            App::Clock => tr(K::AppClock),
            App::Web => "Diijang",
            App::Settings => tr(K::AppSettings),
            App::Sat => tr(K::AppSat),
        }
    }

    fn size(self) -> (i32, i32) {
        match self {
            App::Files => (480, TITLE_H + 300),
            App::Docs => (440, TITLE_H + 280),
            App::Studio => (820, TITLE_H + 520),
            App::Calc => (264, TITLE_H + 244),
            App::Clock => (500, TITLE_H + 320),
            App::Web => (WEB_W, TITLE_H + WEB_H),
            App::Settings => (480, TITLE_H + 320),
            App::Sat => (320, TITLE_H + 190),
        }
    }
}

struct Win {
    app: App,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    maximized: bool,
    saved: (i32, i32, i32, i32),
}

struct Calc {
    cur: i64,
    acc: i64,
    op: Option<char>,
    fresh: bool,
}

impl Calc {
    fn new() -> Self {
        Self { cur: 0, acc: 0, op: None, fresh: true }
    }

    fn eval(&mut self) {
        if let Some(op) = self.op {
            self.cur = match op {
                '+' => self.acc.saturating_add(self.cur),
                '-' => self.acc.saturating_sub(self.cur),
                '*' => self.acc.saturating_mul(self.cur),
                '/' => {
                    if self.cur == 0 {
                        0
                    } else {
                        self.acc / self.cur
                    }
                }
                _ => self.cur,
            };
        }
    }

    fn press(&mut self, k: char) {
        match k {
            '0'..='9' => {
                if self.fresh {
                    self.cur = 0;
                    self.fresh = false;
                }
                self.cur = self.cur.saturating_mul(10).saturating_add(k as i64 - '0' as i64);
            }
            'C' => *self = Calc::new(),
            '=' => {
                self.eval();
                self.op = None;
                self.fresh = true;
            }
            _ => {
                if self.op.is_some() && !self.fresh {
                    self.eval();
                }
                self.acc = self.cur;
                self.op = Some(k);
                self.fresh = true;
            }
        }
    }
}

const CALC_KEYS: [char; 16] = [
    '7', '8', '9', '/', '4', '5', '6', '*', '1', '2', '3', '-', 'C', '0', '=', '+',
];

const DOCK: [(App, char); 8] = [
    (App::Files, 'F'),
    (App::Docs, 'D'),
    (App::Studio, 'C'),
    (App::Clock, 'T'),
    (App::Web, 'W'),
    (App::Calc, '+'),
    (App::Settings, '*'),
    (App::Sat, '@'),
];

/// セットアップ画面の状態
struct Setup {
    step: u8,   // 0 = 言語を選ぶ / 1 = 確認
    sel: usize, // lang::ALL の何番目を選んでいるか
}

struct State {
    sw: i32,
    sh: i32,
    lang: Lang,
    cfg: cfg::Settings,
    cfg_msg: String,
    set_scroll: usize,
    setup: Option<Setup>, // Some の間はセットアップ画面だけを出す
    lang_saved: bool,     // 設定ファイルに言語が書いてあるか (true なら Esc でセットアップをやめられる)
    wins: Vec<Win>, // 末尾が最前面
    drag: Option<(i32, i32)>,
    doc: String,
    ime: Ime, // Docs の入力 (東暦日本語ローマ字 / 英語)
    doc_path: Option<String>, // 開いているファイル (None なら未保存)
    doc_msg: String,          // 保存結果など
    calc: Calc,
    fs_dir: String,                      // Files で開いているディレクトリ
    fs_entries: Vec<(String, bool, u64)>, // その中身
    fs_scroll: usize,
    file_sel: usize,
    now_ms: i64, // 現在の UNIX ミリ秒 (UEFI の RTC + 経過時間)
    tz: i64,     // WST の時差 (時間)
    cal: (i32, u32), // Clock のカレンダーに出している (年, 月)
    web: web::Browser,
    addr: String,       // アドレスらんの入力
    addr_focus: bool,
    addr_ime: Ime,
    web_input: Option<String>, // ページ内入力らん (?? var) のフォーカス中変数名
    web_input_ime: Ime,
    web_scroll: usize,
    studio: studio::Studio,
    night: bool,
    ring: bool,
    ptr_count: usize, // 開けた Pointer の数 (トップバーに表示)
    ptr_found: usize, // 見つかった Pointer ハンドル数
    ev: u32,          // 受け取ったイベント数
    ptr_error: String, // 直近の Pointer 読み取りエラー
    abs_count: usize,
    abs_found: usize,
    abs_ev: u32,
    hid_count: usize, // 開けた HID ポインタ (UsbIo 直読み) の数
    hid_found: usize, // 見つかった UsbIo ハンドル数
    hid_ev: u32,      // 解釈できたレポート数
    hid_cb: u32,      // 割り込み転送コールバックの呼ばれた回数
    hid_err: u32,     // 転送エラー回数
    hid_log: String,  // UsbIo ごとの probe 結果 (診断用)
    last: (i32, i32, bool), // 直近の生の移動量とボタン
    keys: u32,        // 受け取ったキー入力の数
    lastk: u32,       // 直近のキー (文字コード / 0x10000+スキャンコード)
    hb: u32,          // ループが動いているか確認する心拍
    world_auto_ok: bool,    // 1度でもサーバー接続に成功したら定期同期する
    last_world_sync_ms: i64,
}

impl State {
    fn new(sw: i32, sh: i32) -> Self {
        Self {
            sw,
            sh,
            lang: Lang::EcJa,
            cfg: cfg::Settings::default(),
            cfg_msg: String::new(),
            set_scroll: 0,
            setup: None,
            lang_saved: false,
            wins: Vec::new(),
            drag: None,
            doc: String::new(),
            ime: Ime::new(),
            doc_path: None,
            doc_msg: String::new(),
            calc: Calc::new(),
            fs_dir: String::from("\\"),
            fs_entries: Vec::new(),
            fs_scroll: 0,
            file_sel: 0,
            now_ms: 0,
            tz: 0,
            cal: (east::BASE_YEAR, 1),
            web: web::Browser::new(),
            addr: String::new(),
            addr_focus: false,
            addr_ime: Ime::new(),
            web_input: None,
            web_input_ime: Ime::new(),
            web_scroll: 0,
            studio: studio::Studio::new(),
            night: false,
            ring: false,
            ptr_count: 0,
            ptr_found: 0,
            ev: 0,
            ptr_error: String::from("-"),
            abs_count: 0,
            abs_found: 0,
            abs_ev: 0,
            hid_count: 0,
            hid_found: 0,
            hid_ev: 0,
            hid_cb: 0,
            hid_err: 0,
            hid_log: String::new(),
            last: (0, 0, false),
            keys: 0,
            lastk: 0,
            hb: 0,
            world_auto_ok: false,
            last_world_sync_ms: 0,
        }
    }

    fn open(&mut self, app: App) {
        if let Some(i) = self.wins.iter().position(|w| w.app == app) {
            let w = self.wins.remove(i);
            self.wins.push(w);
            return;
        }
        match app {
            App::Files => self.refresh_files(),
            App::Studio => self.studio_open_init(),
            App::Clock => {
                let e = self.east_now();
                self.cal = (e.year, e.month);
            }
            _ => {}
        }
        let n = self.wins.len() as i32;
        let (w, h) = app.size();
        let (x, y) = (90 + 34 * n, 50 + 30 * n);
        self.wins.push(Win { app, x, y, w, h, maximized: false, saved: (x, y, w, h) });
    }

    fn top_app(&self) -> Option<App> {
        self.wins.last().map(|w| w.app)
    }

    fn win_size(&self, app: App) -> (i32, i32) {
        self.wins.iter().rfind(|w| w.app == app).map(|w| (w.w, w.h)).unwrap_or_else(|| app.size())
    }

    fn toggle_maximize_top(&mut self) {
        let Some(win) = self.wins.last_mut() else { return };
        if win.maximized {
            let (x, y, w, h) = win.saved;
            win.x = x;
            win.y = y;
            win.w = w;
            win.h = h;
            win.maximized = false;
        } else {
            win.saved = (win.x, win.y, win.w, win.h);
            win.x = 0;
            win.y = 0;
            win.w = self.sw;
            win.h = self.sh;
            win.maximized = true;
        }
        self.drag = None;
    }

    // --- 位置計算 ---
    fn dock_rect(i: usize, sw: i32, sh: i32) -> (i32, i32, i32, i32) {
        let n = DOCK.len() as i32;
        let total = n * 64 + (n - 1) * 16;
        let x0 = (sw - total) / 2;
        (x0 + i as i32 * 80, sh - 96, 64, 64)
    }

    fn tile_rect(i: usize, sw: i32, sh: i32) -> (i32, i32, i32, i32) {
        let total = 3 * 150 + 2 * 20;
        let x0 = (sw - total) / 2;
        (x0 + i as i32 * 170, sh / 2 - 10, 150, 70)
    }

    fn inside(r: (i32, i32, i32, i32), x: i32, y: i32) -> bool {
        x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3
    }

    // --- 入力 ---
    fn click(&mut self, mx: i32, my: i32, sw: i32, sh: i32) {
        if self.setup.is_some() {
            self.setup_click(mx, my, sw, sh);
            return;
        }
        if self.ring {
            return;
        }
        // ウィンドウ (前面から)
        if let Some(i) = self
            .wins
            .iter()
            .rposition(|w| mx >= w.x && mx < w.x + w.w && my >= w.y && my < w.y + w.h)
        {
            let win = self.wins.remove(i);
            let (wx, wy, ww, maximized) = (win.x, win.y, win.w, win.maximized);
            let app = win.app;
            self.wins.push(win);

            // 閉じるボタン
            if mx >= wx + ww - 20 && mx < wx + ww - 4 && my >= wy + 4 && my < wy + 20 {
                self.wins.pop();
                return;
            }
            // 最大化 / フルスクリーンボタン
            if mx >= wx + ww - 40 && mx < wx + ww - 24 && my >= wy + 4 && my < wy + 20 {
                self.toggle_maximize_top();
                return;
            }
            // タイトルバー → ドラッグ開始 (最大化中は移動しない)
            if my < wy + TITLE_H {
                if !maximized {
                    self.drag = Some((mx - wx, my - wy));
                }
                return;
            }
            self.content_click(app, mx - wx, my - (wy + TITLE_H));
            return;
        }
        // ドック
        for (i, (app, _)) in DOCK.iter().enumerate() {
            if Self::inside(Self::dock_rect(i, sw, sh), mx, my) {
                self.open(*app);
                return;
            }
        }
        // ホームのタイル
        let tiles = [App::Docs, App::Files, App::Sat];
        for (i, app) in tiles.iter().enumerate() {
            if Self::inside(Self::tile_rect(i, sw, sh), mx, my) {
                self.open(*app);
                return;
            }
        }
        // トップバー右側の [Sync] / Live ステータスクリック
        if my < 28 && mx >= sw - 240 && mx < sw - 60 {
            self.sync_world();
            return;
        }
        // デスクトップの Toreki World Hub カード
        let hub_w = 500.min(sw - 40);
        let hub_x = (sw - hub_w) / 2;
        let hub_y = sh / 2 + 78;
        if mx >= hub_x && mx < hub_x + hub_w && my >= hub_y && my < hub_y + 52 {
            if mx >= hub_x + hub_w - 64 {
                self.sync_world();
            } else if mx >= hub_x + hub_w - 134 {
                self.open(App::Web);
                self.web_go(web::BOARD);
            } else {
                self.open(App::Web);
                self.web_go("https://weather.sl/");
            }
            return;
        }
    }

    fn content_click(&mut self, app: App, lx: i32, ly: i32) {
        match app {
            App::Files => self.files_click(lx, ly),
            App::Studio => self.studio_click(lx, ly),
            App::Docs => {
                let (w, h) = self.win_size(App::Docs);
                if ly >= h - TITLE_H - 24 && lx >= w - 72 {
                    self.save_doc();
                }
            }
            App::Clock => self.clock_click(lx, ly),
            App::Web => self.web_click(lx, ly),
            App::Calc => {
                if lx >= 8 && ly >= 52 {
                    let (cx, cy) = (lx - 8, ly - 52);
                    let (col, row) = (cx / 64, cy / 48);
                    if cx % 64 < 56 && cy % 48 < 40 && col < 4 && row < 4 {
                        self.calc.press(CALC_KEYS[(row * 4 + col) as usize]);
                    }
                }
            }
            App::Settings => self.settings_click(lx, ly),
            _ => {}
        }
    }

    // --- 言語 / 設定 / セットアップ ---

    const SET_COUNT: usize = 14;
    const SET_ROW_H: i32 = 30;

    /// 言語を切り替える (画面の文言と、入力の初期モードが変わる)
    fn apply_lang(&mut self, l: Lang) {
        self.lang = l;
        lang::set(l);
        let jp = match self.cfg.ime {
            1 => true,
            2 => false,
            _ => l.ime_jp(),
        };
        self.ime.jp = jp;
        self.addr_ime.jp = jp;
        self.web_input_ime.jp = jp;
        self.studio.ime.jp = jp;
        self.studio.find_ime.jp = jp;
        self.studio.term_ime.jp = jp;
        self.ime.reset();
        self.addr_ime.reset();
        self.web_input_ime.reset();
        self.studio.ime.reset();
        self.doc_msg.clear();
        self.cfg_msg.clear();
    }

    fn apply_cfg(&mut self) {
        self.night = self.cfg.night;
        self.web.dark = self.cfg.web_dark;
        self.tz = self.cfg.tz;
        self.web.bookmarks = self.cfg.bookmarks.clone();
        self.web.net_server = self.cfg.net_server.clone();
        let jp = match self.cfg.ime {
            1 => true,
            2 => false,
            _ => self.lang.ime_jp(),
        };
        self.ime.jp = jp;
        self.addr_ime.jp = jp;
        self.web_input_ime.jp = jp;
        self.studio.ime.jp = jp;
        self.studio.find_ime.jp = jp;
        self.studio.term_ime.jp = jp;
    }

    fn save_cfg(&mut self) {
        if self.lang_saved {
            self.cfg.lang = Some(self.lang);
        }
        self.cfg.night = self.night;
        self.cfg.web_dark = self.web.dark;
        self.cfg.tz = self.tz;
        self.cfg.bookmarks = self.web.bookmarks.clone();
        self.cfg.net_server = self.web.net_server.clone();
        if fs_write(cfg::PATH, self.cfg.to_text().as_bytes()) {
            self.cfg_msg.clear();
        } else {
            self.cfg_msg = String::from(tr(K::SSaveFail));
        }
    }

    /// 言語を決めて ESP に保存する
    fn commit_lang(&mut self, l: Lang) {
        self.apply_lang(l);
        self.cfg.lang = Some(l);
        self.lang_saved = true;
        self.save_cfg();
        seed_files();
    }

    fn begin_setup(&mut self) {
        let sel = lang::ALL.iter().position(|l| *l == self.lang).unwrap_or(1);
        self.setup = Some(Setup { step: 0, sel });
    }

    /// F12: いつでも古文風の日本語 (2026年) に切り替えられる
    fn rescue_lang(&mut self) {
        self.setup = None;
        self.ring = false;
        self.commit_lang(Lang::Ja2026);
    }

    fn settings_row(&self, i: usize) -> (&'static str, String, bool) {
        let onoff = |v: bool| String::from(if v { tr(K::VOn) } else { tr(K::VOff) });
        match i {
            0 => (tr(K::SLang), String::from(tr(K::SLangName)), true),
            1 => (tr(K::SNight), onoff(self.night), self.night),
            2 => (tr(K::SWebDark), onoff(self.web.dark), self.web.dark),
            3 => (tr(K::SCursor), format!("{}x", self.cfg.cursor), true),
            4 => (
                tr(K::SUiScale),
                if self.cfg.ui_scale == 0 {
                    String::from(tr(K::VAuto))
                } else {
                    format!("{}x", self.cfg.ui_scale)
                },
                true,
            ),
            5 => (tr(K::STz), format!("WST{:+}", self.tz), true),
            6 => (tr(K::SScroll), format!("{}", self.cfg.scroll), true),
            7 => (
                tr(K::SHome),
                if self.cfg.home.is_empty() {
                    String::from(tr(K::WNewTab))
                } else {
                    self.cfg.home.clone()
                },
                true,
            ),
            8 => (
                tr(K::SAutostart),
                String::from(match self.cfg.autostart {
                    1 => "Diijang",
                    2 => tr(K::AppDocs),
                    3 => tr(K::AppFiles),
                    _ => tr(K::VNone),
                }),
                self.cfg.autostart != 0,
            ),
            9 => (
                tr(K::SIme),
                String::from(match self.cfg.ime {
                    1 => tr(K::DModeJp),
                    2 => tr(K::DModeEn),
                    _ => tr(K::VAuto),
                }),
                true,
            ),
            10 => (tr(K::SScripts), onoff(self.cfg.scripts), self.cfg.scripts),
            11 => (tr(K::SImages), onoff(self.cfg.images), self.cfg.images),
            12 => (tr(K::SRing), String::from(tr(K::SOpen)), true),
            _ => (tr(K::SReset), String::from(tr(K::SDo)), false),
        }
    }

    fn settings_vis(&self) -> usize {
        let (_, h) = self.win_size(App::Settings);
        ((h - TITLE_H - 36) / Self::SET_ROW_H).max(1) as usize
    }

    fn settings_click(&mut self, lx: i32, ly: i32) {
        let (w, h) = self.win_size(App::Settings);
        let ch = h - TITLE_H;
        let vis = self.settings_vis();
        let max_scroll = Self::SET_COUNT.saturating_sub(vis);
        if ly >= ch - 28 {
            if lx >= w - 60 && lx < w - 34 {
                self.set_scroll = self.set_scroll.saturating_sub(1);
            } else if lx >= w - 32 {
                self.set_scroll = (self.set_scroll + 1).min(max_scroll);
            }
            return;
        }
        if ly < 8 {
            return;
        }
        let idx = ((ly - 8) / Self::SET_ROW_H) as usize + self.set_scroll;
        if idx >= Self::SET_COUNT {
            return;
        }
        match idx {
            0 => {
                self.begin_setup();
                return;
            }
            1 => self.night = !self.night,
            2 => self.web.dark = !self.web.dark,
            3 => self.cfg.cursor = (self.cfg.cursor % 3) + 1,
            4 => self.cfg.ui_scale = (self.cfg.ui_scale + 1) % 5,
            5 => self.tz = if self.tz >= 5 { -4 } else { self.tz + 1 },
            6 => {
                self.cfg.scroll = match self.cfg.scroll {
                    1 => 3,
                    3 => 6,
                    6 => 9,
                    9 => 12,
                    _ => 1,
                };
            }
            7 => self.cfg.home = cfg::next_home(&self.cfg.home),
            8 => self.cfg.autostart = (self.cfg.autostart + 1) % 4,
            9 => {
                self.cfg.ime = (self.cfg.ime + 1) % 3;
                self.apply_cfg();
            }
            10 => {
                self.cfg.scripts = !self.cfg.scripts;
                self.web_sync(true);
            }
            11 => {
                self.cfg.images = !self.cfg.images;
                self.web_sync(true);
            }
            12 => {
                self.ring = true;
                return;
            }
            _ => {
                let lang = self.cfg.lang.or(Some(self.lang));
                self.cfg = cfg::Settings::default();
                self.cfg.lang = lang;
                self.apply_cfg();
                self.web_sync(true);
            }
        }
        self.save_cfg();
    }

    fn setup_finish(&mut self) {
        if let Some(st) = self.setup.take() {
            let l = lang::ALL[st.sel.min(lang::ALL.len() - 1)];
            self.commit_lang(l);
            self.refresh_files();
        }
    }

    // セットアップ画面の部品の位置 (描画とクリック判定で共有)
    fn setup_card_rect(i: usize, sw: i32, sh: i32) -> (i32, i32, i32, i32) {
        let w = (sw - 80).min(680);
        let h = 76;
        let top = (sh * 36 / 100).max(150);
        ((sw - w) / 2, top + i as i32 * (h + 14), w, h)
    }

    /// (ボタンの矩形) 0 = 戻る, 1 = 次へ / はじめる
    fn setup_button_rect(i: usize, sw: i32, sh: i32) -> (i32, i32, i32, i32) {
        let w = (sw - 80).min(680);
        let x0 = (sw - w) / 2;
        let y = sh - 84;
        if i == 0 {
            (x0, y, 150, 44)
        } else {
            (x0 + w - 190, y, 190, 44)
        }
    }

    fn setup_click(&mut self, mx: i32, my: i32, sw: i32, sh: i32) {
        let Some(st) = self.setup.as_mut() else { return };
        if st.step == 0 {
            for i in 0..lang::ALL.len() {
                if Self::inside(Self::setup_card_rect(i, sw, sh), mx, my) {
                    if st.sel == i {
                        st.step = 1; // 選んでいるカードをもう一度押すと次へ
                    } else {
                        st.sel = i;
                    }
                    return;
                }
            }
            if Self::inside(Self::setup_button_rect(1, sw, sh), mx, my) {
                st.step = 1;
            } else if self.lang_saved && Self::inside(Self::setup_button_rect(0, sw, sh), mx, my) {
                self.setup = None; // 前の言語のまま閉じる
            }
        } else if Self::inside(Self::setup_button_rect(0, sw, sh), mx, my) {
            st.step = 0;
        } else if Self::inside(Self::setup_button_rect(1, sw, sh), mx, my) {
            self.setup_finish();
        }
    }

    /// セットアップ中のキー入力。扱ったら true (カーソル移動などに回さない)
    fn setup_key(&mut self, k: &Key) -> bool {
        let Some(st) = self.setup.as_mut() else { return false };
        let n = lang::ALL.len();
        let mut next = false;
        let mut back = false;
        match k {
            Key::Special(ScanCode::UP) if st.step == 0 => st.sel = (st.sel + n - 1) % n,
            Key::Special(ScanCode::DOWN) if st.step == 0 => st.sel = (st.sel + 1) % n,
            Key::Special(ScanCode::ESCAPE) => back = true,
            Key::Printable(c) => match char::from(*c) {
                '1' if st.step == 0 => st.sel = 0,
                '2' if st.step == 0 => st.sel = 1,
                '3' if st.step == 0 => st.sel = 2,
                'k' | 'w' if st.step == 0 => st.sel = (st.sel + n - 1) % n,
                'j' | 's' if st.step == 0 => st.sel = (st.sel + 1) % n,
                '\r' | '\n' | ' ' | '\t' => next = true,
                '\u{8}' => back = true,
                _ => {}
            },
            _ => {}
        }
        if next {
            if st.step == 0 {
                st.step = 1;
            } else {
                self.setup_finish();
            }
        } else if back {
            if st.step == 1 {
                st.step = 0;
            } else if self.lang_saved {
                self.setup = None;
            }
        }
        true
    }

    fn draw_setup(&self, cv: &mut Canvas, mx: i32, my: i32, st: &Setup) {
        let (sw, sh) = (cv.w as i32, cv.h as i32);
        let white = rgb(255, 255, 255);
        let pale = rgb(200, 218, 250);
        cv.hi = false;
        cv.gradient((34, 76, 155), (96, 150, 225));

        // トップバー
        cv.rect(0, 0, sw, 28, rgb(16, 34, 80));
        cv.text(12, 10, "Lunade OS", 1, white);
        let step = format!("{}/2", st.step + 1);
        cv.text(sw - 12 - Canvas::text_width(&step, 1), 10, &step, 1, white);

        // 見出し: どの言語の人にも読めるように 3 言語で書く
        if st.step == 0 {
            cv.text_center(sw / 2, 46, "Setup", 4, white);
        }
        let top = 46 + 44;
        if st.step == 0 {
            cv.text_center(sw / 2, top, "Choose your language", 2, pale);
            cv.hi = true;
            cv.text_center(sw / 2, top + 20, "ことば wo えらぶ", 2, pale);
            cv.text_center(sw / 2, top + 40, "言語を選んでください", 2, pale);
            cv.hi = false;
        }

        let chosen = lang::ALL[st.sel.min(lang::ALL.len() - 1)];

        if st.step == 0 {
            // 言語カード
            let names = ["Eastern Calendar English", "とおれき にほんご", "古文風の日本語（西暦2026年）"];
            let subs = [
                "とおれき えいご  toreki.kgar.f5.si/2045english",
                "Toreki Japanese  toreki.kgar.f5.si/2045japanese",
                "こぶんふう（2026ねん）  漢字かなまじり・古文風を楽しむ東暦の人へ",
            ];
            for i in 0..lang::ALL.len() {
                let (x, y, w, h) = Self::setup_card_rect(i, sw, sh);
                let on = i == st.sel;
                cv.rect(x + 4, y + 4, w, h, rgb(12, 24, 60));
                cv.rect(x, y, w, h, if on { rgb(240, 244, 252) } else { rgb(214, 224, 244) });
                if on {
                    cv.rect(x, y, 6, h, rgb(34, 76, 155));
                }
                let key = format!("{}", i + 1);
                cv.text(x + 22, y + h / 2 - 4, &key, 1, rgb(110, 126, 170));
                cv.disc(x + 56, y + h / 2, 11, rgb(34, 76, 155));
                cv.disc(x + 56, y + h / 2, 8, rgb(240, 244, 252));
                if on {
                    cv.disc(x + 56, y + h / 2, 5, rgb(34, 76, 155));
                }
                cv.hi = i >= 1;
                cv.text(x + 84, y + 16, names[i], 2, rgb(30, 40, 70));
                cv.hi = false;
                cv.hi = i >= 1;
                cv.text(x + 84, y + 48, subs[i], 1, rgb(90, 100, 130));
                cv.hi = false;
            }
            cv.text_center(sw / 2, sh - 118, "1 2 3 / Up Down: select   Enter: next   F12: Kobun (2026)", 1, pale);
        } else {
            // 確認
            cv.text_center(sw / 2, top, "Lunade.", 6, white);
            cv.hi = chosen != Lang::EcEn;
            let mut y = top + 78;
            cv.text_center(sw / 2, y, lang::tr_in(chosen, K::SetDoneTitle), 3, white);
            y += 44;
            cv.text_center(sw / 2, y, lang::tr_in(chosen, K::SetDoneBody), 2, pale);
            y += 36;
            let line = format!("{}: {}", lang::tr_in(chosen, K::SetLangLine), lang::tr_in(chosen, K::SLangName));
            cv.text_center(sw / 2, y, &line, 2, white);
            y += 44;
            cv.text_center(sw / 2, y, lang::tr_in(chosen, K::SetRescue), 1, pale);
            cv.hi = false;
        }

        // ボタン
        let back_ok = st.step == 1 || self.lang_saved;
        if back_ok {
            let (x, y, w, h) = Self::setup_button_rect(0, sw, sh);
            cv.rect(x, y, w, h, rgb(214, 224, 244));
            cv.hi = chosen != Lang::EcEn;
            let label = if st.step == 1 { lang::tr_in(chosen, K::SetBack) } else { "Cancel" };
            cv.text_center(x + w / 2, y + 14, label, 2, rgb(30, 40, 70));
            cv.hi = false;
        }
        let (x, y, w, h) = Self::setup_button_rect(1, sw, sh);
        cv.rect(x, y, w, h, rgb(240, 244, 252));
        cv.hi = chosen != Lang::EcEn;
        let label = if st.step == 0 { lang::tr_in(chosen, K::SetNext) } else { lang::tr_in(chosen, K::SetStart) };
        cv.text_center(x + w / 2, y + 14, label, 2, rgb(34, 76, 155));
        cv.hi = false;

        draw_cursor(cv, mx, my, self.cfg.cursor);
    }

    // --- 時刻 ---
    fn east_now(&self) -> east::East {
        east::from_unix_ms(self.now_ms, self.tz)
    }

    fn east_date_text(e: &east::East) -> String {
        lang::date_text(e)
    }

    fn east_time_text(e: &east::East) -> String {
        format!("{:02}:{:03}:{:03}", e.hour, e.minute, e.second)
    }

    // --- Files ---
    fn refresh_files(&mut self) {
        self.fs_entries = fs_list(&self.fs_dir);
        self.file_sel = 0;
        self.fs_scroll = 0;
    }

    fn files_visible(&self) -> usize {
        let (_, h) = self.win_size(App::Files);
        ((h - TITLE_H - 30 - 34) / 20).max(1) as usize
    }

    fn files_click(&mut self, lx: i32, ly: i32) {
        let (w, h) = self.win_size(App::Files);
        let ch = h - TITLE_H;
        if ly < 28 {
            if lx >= w - 56 {
                self.fs_dir = fs_parent(&self.fs_dir);
                self.refresh_files();
            }
            return;
        }
        if ly >= ch - 30 {
            let max_scroll = self.fs_entries.len().saturating_sub(self.files_visible());
            if (8..68).contains(&lx) {
                self.files_open_sel();
            } else if (74..134).contains(&lx) {
                self.files_edit_sel();
            } else if (140..204).contains(&lx) {
                self.new_file();
            } else if lx >= w - 60 && lx < w - 34 {
                self.fs_scroll = self.fs_scroll.saturating_sub(1);
            } else if lx >= w - 32 {
                self.fs_scroll = (self.fs_scroll + 1).min(max_scroll);
            }
            return;
        }
        if ly >= 30 {
            let i = ((ly - 30) / 20) as usize + self.fs_scroll;
            if i < self.fs_entries.len() {
                if i == self.file_sel {
                    self.files_open_sel(); // 選択済みをもう一度押すと開く
                } else {
                    self.file_sel = i;
                }
            }
        }
    }

    fn files_open_sel(&mut self) {
        let Some((name, is_dir, _)) = self.fs_entries.get(self.file_sel).cloned() else { return };
        let path = fs_join(&self.fs_dir, &name);
        if is_dir {
            self.fs_dir = path;
            self.refresh_files();
        } else if matches!(gpxv::kind_of(&path), gpxv::Kind::Gpxv | gpxv::Kind::Vpr) {
            let u = gpxv::file_url(&gpxv::from_fs(&path));
            self.open(App::Web);
            self.web_go(&u);
        } else {
            self.open_file(path);
        }
    }

    fn files_edit_sel(&mut self) {
        let Some((name, is_dir, _)) = self.fs_entries.get(self.file_sel).cloned() else { return };
        let path = fs_join(&self.fs_dir, &name);
        if is_dir {
            self.fs_dir = path;
            self.refresh_files();
        } else if matches!(gpxv::kind_of(&path), gpxv::Kind::Gpxv | gpxv::Kind::Xv)
            || path.to_ascii_lowercase().ends_with(".cfg")
        {
            self.open_in_studio(path);
        } else if gpxv::kind_of(&path) != gpxv::Kind::Vpr {
            self.open_file(path);
        }
    }

    fn open_in_studio(&mut self, path: String) {
        if let Some(bytes) = fs_read(&path) {
            self.studio.open_tab(path, &String::from_utf8_lossy(&bytes));
            self.open(App::Studio);
        }
    }

    /// テキストファイルを読んで Docs で開く (UTF-8。長すぎる分は切る)
    fn open_file(&mut self, path: String) {
        let Some(bytes) = fs_read(&path) else {
            self.doc_msg = String::from(tr(K::FReadFail));
            return;
        };
        let text = String::from_utf8_lossy(&bytes);
        self.doc = text.chars().filter(|c| *c != '\r').take(DOC_MAX).collect();
        self.doc_path = Some(path);
        self.doc_msg = String::new();
        self.ime.reset();
        self.open(App::Docs);
    }

    fn new_file(&mut self) {
        for n in 1..100 {
            let name = format!("memo-{}.txt", n);
            if self.fs_entries.iter().any(|e| e.0 == name) {
                continue;
            }
            let path = fs_join(&self.fs_dir, &name);
            if fs_write(&path, b"") {
                self.refresh_files();
                if let Some(i) = self.fs_entries.iter().position(|e| e.0 == name) {
                    self.file_sel = i;
                    self.fs_scroll = i.saturating_sub(self.files_visible() - 1);
                }
                self.open_file(path);
            }
            return;
        }
    }

    fn save_doc(&mut self) {
        let path = self.doc_path.clone().unwrap_or_else(|| String::from("\\memo.txt"));
        if fs_write(&path, self.doc.as_bytes()) {
            self.doc_path = Some(path);
            self.doc_msg = String::from(tr(K::DSaved));
            if self.top_app().is_some() && self.wins.iter().any(|w| w.app == App::Files) {
                self.refresh_files();
            }
        } else {
            self.doc_msg = String::from(tr(K::DSaveFail));
        }
    }

    // --- Studio (VSCode 風エディタ) ---
    fn studio_refresh_tree(&mut self) {
        self.studio.entries = fs_list(&self.studio.dir);
        self.studio.tree_scroll = 0;
    }

    fn studio_open_init(&mut self) {
        if self.studio.entries.is_empty() {
            self.studio_refresh_tree();
        }
        if self.studio.tabs.is_empty() {
            for cand in ["\\start.gpxv", "\\start.xv", "\\readme.txt"] {
                if let Some(bytes) = fs_read(cand) {
                    self.studio.open_tab(String::from(cand), &String::from_utf8_lossy(&bytes));
                    break;
                }
            }
        }
    }

    fn studio_new_file(&mut self) {
        for n in 1..100 {
            let name = format!("page-{}.gpxv", n);
            if self.studio.entries.iter().any(|e| e.0 == name) {
                continue;
            }
            let path = fs_join(&self.studio.dir, &name);
            let tmpl = "# New Page\n\n> Back | diijang://newtab\n";
            if fs_write(&path, tmpl.as_bytes()) {
                self.studio_refresh_tree();
                self.studio.open_tab(path, tmpl);
            }
            return;
        }
    }

    fn studio_save_active(&mut self) -> Option<String> {
        let (path, content) = {
            let tab = self.studio.active()?;
            (tab.path.clone(), tab.text())
        };
        if fs_write(&path, content.as_bytes()) {
            if let Some(tab) = self.studio.active_mut() {
                tab.dirty = false;
            }
            self.studio.status_msg = format!("Saved {}", path);
            self.studio_refresh_tree();
            if self.wins.iter().any(|w| w.app == App::Files) {
                self.refresh_files();
            }
            Some(path)
        } else {
            self.studio.status_msg = String::from("Save failed");
            None
        }
    }

    fn studio_exec_action(&mut self, act: studio::Action) {
        match act {
            studio::Action::None => {}
            studio::Action::OpenDir(d) => {
                self.studio.dir = d;
                self.studio_refresh_tree();
            }
            studio::Action::OpenFile(p) => {
                if gpxv::kind_of(&p) == gpxv::Kind::Vpr {
                    let u = gpxv::file_url(&gpxv::from_fs(&p));
                    self.open(App::Web);
                    self.web_go(&u);
                } else if let Some(bytes) = fs_read(&p) {
                    self.studio.open_tab(p, &String::from_utf8_lossy(&bytes));
                } else {
                    self.studio.status_msg = format!("Read fail: {}", p);
                }
            }
            studio::Action::NewFile => self.studio_new_file(),
            studio::Action::SaveActive => {
                self.studio_save_active();
            }
            studio::Action::PreviewActive => {
                if let Some(path) = self.studio_save_active() {
                    let u = gpxv::file_url(&gpxv::from_fs(&path));
                    self.open(App::Web);
                    self.web_go(&u);
                }
            }
            studio::Action::OpenInBrowser(u) => {
                self.open(App::Web);
                self.web_go(&u);
            }
            studio::Action::FetchImage(q) => {
                self.studio_fetch_image(&q);
            }
            studio::Action::SyncWorld => {
                self.sync_world();
                if let Some(w) = &self.web.world {
                    self.studio.log_push(format!(
                        "[Hub #{}] {} {}C | ferry: {} | {}",
                        w.tick_count, w.weather_cond, w.weather_temp, w.ferry_status, w.field("news")
                    ));
                } else {
                    self.studio.log_push(format!("world err: {}", self.web.world_status));
                }
            }
            studio::Action::WorldTick => {
                self.trigger_world_tick();
                self.studio.log_push(self.web.world_status.clone());
            }
            studio::Action::BoardCmd(arg) => {
                if arg.is_empty() {
                    self.sync_world();
                    if let Some(w) = &self.web.world {
                        for p in w.board.iter().take(5) {
                            self.studio.log_push(format!("[{}/{}] {}: {}", p.time, p.via, p.author, p.message));
                        }
                    } else {
                        self.studio.log_push(format!("board err: {}", self.web.world_status));
                    }
                } else {
                    let server = self.web.net_server.clone();
                    match net::post_board(&server, "Studio", &arg) {
                        Ok(()) => {
                            self.studio.log_push(format!("posted: {}", arg));
                            self.sync_world();
                        }
                        Err(e) => self.studio.log_push(format!("board err: {}", e)),
                    }
                }
            }
            studio::Action::KvCmd(arg) => {
                let server = self.web.net_server.clone();
                let mut parts = arg.splitn(2, char::is_whitespace);
                let sub = parts.next().unwrap_or("");
                let rest = parts.next().unwrap_or("").trim();
                if sub == "get" && !rest.is_empty() {
                    match net::kv_get(&server, rest) {
                        Ok(v) => self.studio.log_push(format!("kv[{}] = {}", rest, v)),
                        Err(e) => self.studio.log_push(format!("kv err: {}", e)),
                    }
                } else if sub == "set" {
                    let mut kvp = rest.splitn(2, char::is_whitespace);
                    let k = kvp.next().unwrap_or("").trim();
                    let v = kvp.next().unwrap_or("").trim();
                    if k.is_empty() {
                        self.studio.log_push(String::from("usage: kv set <key> <val>"));
                    } else {
                        match net::kv_set(&server, k, v) {
                            Ok(saved) => {
                                self.studio.log_push(format!("kv[{}] <= {}", k, saved));
                                self.sync_world();
                            }
                            Err(e) => self.studio.log_push(format!("kv err: {}", e)),
                        }
                    }
                } else {
                    self.studio.log_push(String::from("usage: kv get <key> | kv set <key> <val>"));
                }
            }
        }
    }

    fn net_fetch_save(&mut self, img_url: &str) -> Result<String, String> {
        let server = self.web.net_server.clone();
        let bytes = net::fetch_vpr(&server, img_url, 240, 180)?;
        let img = vpr::decode(&bytes).map_err(|_| String::from("vpr decode error"))?;
        let mut saved_path = String::from("\\net-image.vpr");
        for n in 1..100 {
            let cand = format!("\\net-{}.vpr", n);
            if !fs_exists(&cand) {
                saved_path = cand;
                break;
            }
        }
        if !fs_write(&saved_path, &bytes) {
            return Err(String::from("write failed"));
        }
        self.web.net_img = Some(Rc::new(img));
        self.web.net_img_path = saved_path.clone();
        self.web.net_status = format!("Saved {}", saved_path);
        self.studio_refresh_tree();
        if self.wins.iter().any(|w| w.app == App::Files) {
            self.refresh_files();
        }
        Ok(saved_path)
    }

    fn net_search_run(&mut self) {
        let q = self.web.net_query.trim().to_string();
        if q.is_empty() {
            self.web.net_status = String::from("Enter keyword or URL");
            return;
        }
        if q.starts_with("http://") || q.starts_with("https://") {
            match self.net_fetch_save(&q) {
                Ok(p) => self.web.net_status = format!("Fetched -> {}", p),
                Err(e) => self.web.net_status = e,
            }
            return;
        }
        let server = self.web.net_server.clone();
        match net::search_images(&server, &q) {
            Ok(list) => {
                self.web.net_status = format!("Found {} images", list.len());
                self.web.net_results = list;
            }
            Err(e) => self.web.net_status = e,
        }
    }

    fn studio_fetch_image(&mut self, q: &str) {
        let server = self.web.net_server.clone();
        let target = if q.starts_with("http://") || q.starts_with("https://") {
            Ok(q.to_string())
        } else {
            net::search_images(&server, q).and_then(|list| {
                list.into_iter()
                    .next()
                    .map(|(_, u)| u)
                    .ok_or_else(|| String::from("no image found"))
            })
        };
        match target {
            Ok(url) => match self.net_fetch_save(&url) {
                Ok(p) => {
                    self.studio.log_push(format!("saved: {} (use '@ {}' in .gpxv)", p, gpxv::from_fs(&p)));
                }
                Err(e) => self.studio.log_push(format!("fetch err: {}", e)),
            },
            Err(e) => self.studio.log_push(format!("search err: {}", e)),
        }
    }

    /// ツールバーのボタン群: (x_offset_from_ed_x, width, id, label)
    fn studio_toolbar_btns() -> [(&'static str, &'static str, i32, i32); 7] {
        [
            ("save", "Save", 6, 46),
            ("run", "Run", 56, 38),
            ("find", "Find", 98, 44),
            ("copy", "Copy", 146, 44),
            ("paste", "Paste", 194, 52),
            ("term", "Term", 250, 44),
            ("ime", "IME", 298, 38),
        ]
    }

    fn studio_click(&mut self, lx: i32, ly: i32) {
        let (w, h) = self.win_size(App::Studio);
        let ch = h - TITLE_H;
        let lay = self.studio.layout(w, ch);

        // 左サイドバー (ファイルツリー)
        if lx < lay.side_w {
            if ly < 24 {
                if lx >= lay.side_w - 24 {
                    self.studio_refresh_tree();
                } else if lx >= lay.side_w - 56 {
                    self.studio_new_file();
                } else if lx >= lay.side_w - 84 {
                    self.studio.dir = fs_parent(&self.studio.dir);
                    self.studio_refresh_tree();
                }
                return;
            }
            let row = ((ly - 26) / 18) as usize + self.studio.tree_scroll;
            if let Some((name, is_dir, _)) = self.studio.entries.get(row).cloned() {
                let p = fs_join(&self.studio.dir, &name);
                if is_dir {
                    self.studio_exec_action(studio::Action::OpenDir(p));
                } else {
                    self.studio_exec_action(studio::Action::OpenFile(p));
                }
            }
            return;
        }

        // タブバー
        if ly < studio::TAB_H {
            let tab_w = ((lay.ed_w - 8) / studio::MAX_TABS as i32).clamp(76, 132);
            let idx = ((lx - lay.ed_x) / tab_w) as usize;
            if idx < self.studio.tabs.len() {
                let tx = lay.ed_x + idx as i32 * tab_w;
                if lx >= tx + tab_w - 18 {
                    self.studio.close_tab(idx);
                } else {
                    self.studio.cur_tab = idx;
                    self.studio.focus = studio::Focus::Editor;
                }
            }
            return;
        }

        // ツールバー
        if ly < studio::TAB_H + studio::TOOL_H {
            let rx = lx - lay.ed_x;
            for (id, _, bx, bw) in Self::studio_toolbar_btns() {
                if rx >= bx && rx < bx + bw {
                    match id {
                        "save" => self.studio_exec_action(studio::Action::SaveActive),
                        "run" => self.studio_exec_action(studio::Action::PreviewActive),
                        "find" => {
                            self.studio.find_open = !self.studio.find_open;
                            self.studio.focus = if self.studio.find_open {
                                studio::Focus::Find
                            } else {
                                studio::Focus::Editor
                            };
                        }
                        "copy" => self.studio.copy_line(),
                        "paste" => self.studio.paste(),
                        "term" => {
                            self.studio.term_open = !self.studio.term_open;
                            self.studio.focus = if self.studio.term_open {
                                studio::Focus::Term
                            } else {
                                studio::Focus::Editor
                            };
                        }
                        "ime" => {
                            let e = self.studio.ime.toggle();
                            if let Some(t) = self.studio.active_mut() {
                                t.apply_ime(e);
                            }
                        }
                        _ => {}
                    }
                    return;
                }
            }
            return;
        }

        // 検索バー
        if self.studio.find_open && ly < lay.ed_y {
            if lx >= lay.ed_x + lay.ed_w - 60 {
                self.studio.find_next();
            } else {
                self.studio.focus = studio::Focus::Find;
            }
            return;
        }

        // 下部ターミナル
        if self.studio.term_open && ly >= lay.term_y && ly < lay.status_y {
            self.studio.focus = studio::Focus::Term;
            return;
        }

        // エディタ本体クリックでカーソル位置移動
        if ly >= lay.ed_y && ly < lay.ed_y + lay.ed_h {
            self.studio.focus = studio::Focus::Editor;
            if let Some(tab) = self.studio.active_mut() {
                let row = ((ly - lay.ed_y - 4).max(0) / studio::LINE_H) as usize + tab.scroll_y;
                if row < tab.lines.len() {
                    tab.cur_line = row;
                    let col_px = (lx - lay.ed_x - studio::GUTTER_W - 6).max(0);
                    let col = (col_px / studio::CHAR_W) as usize + tab.scroll_x;
                    tab.cur_col = col.min(tab.lines[row].chars().count());
                }
            }
        }
    }

    fn studio_key(&mut self, k: Key) {
        let (w, h) = self.win_size(App::Studio);
        let lay = self.studio.layout(w, h - TITLE_H);

        match k {
            Key::Special(ScanCode::FUNCTION_1) => {
                match self.studio.focus {
                    studio::Focus::Editor => {
                        let e = self.studio.ime.toggle();
                        if let Some(t) = self.studio.active_mut() {
                            t.apply_ime(e);
                        }
                    }
                    studio::Focus::Find => {
                        let e = self.studio.find_ime.toggle();
                        Self::edit_string(&mut self.studio.find_query, e, 120);
                    }
                    studio::Focus::Term => {
                        let e = self.studio.term_ime.toggle();
                        Self::edit_string(&mut self.studio.term_input, e, 200);
                    }
                }
                return;
            }
            Key::Special(ScanCode::FUNCTION_2) => {
                self.studio_exec_action(studio::Action::SaveActive);
                return;
            }
            Key::Special(ScanCode::FUNCTION_5) => {
                self.studio_exec_action(studio::Action::PreviewActive);
                return;
            }
            _ => {}
        }

        match self.studio.focus {
            studio::Focus::Find => match k {
                Key::Special(ScanCode::ESCAPE) => {
                    self.studio.find_open = false;
                    self.studio.focus = studio::Focus::Editor;
                }
                Key::Printable(c) => {
                    let ch = char::from(c);
                    match ch {
                        '\r' | '\n' => {
                            let e = self.studio.find_ime.key(' ');
                            Self::edit_string(&mut self.studio.find_query, e, 120);
                            self.studio.find_next();
                        }
                        '\u{8}' => {
                            let e = self.studio.find_ime.backspace();
                            Self::edit_string(&mut self.studio.find_query, e, 120);
                        }
                        _ if ch.is_ascii() && !ch.is_control() => {
                            let e = self.studio.find_ime.key(ch);
                            Self::edit_string(&mut self.studio.find_query, e, 120);
                        }
                        _ => {}
                    }
                }
                _ => {}
            },
            studio::Focus::Term => match k {
                Key::Special(ScanCode::ESCAPE) => {
                    self.studio.focus = studio::Focus::Editor;
                }
                Key::Printable(c) => {
                    let ch = char::from(c);
                    match ch {
                        '\r' | '\n' => {
                            let e = self.studio.term_ime.key(' ');
                            Self::edit_string(&mut self.studio.term_input, e, 200);
                            let cmd = core::mem::take(&mut self.studio.term_input);
                            let enow = self.east_now();
                            let act = self.studio.run_command(
                                &cmd,
                                &enow,
                                fs_read,
                                fs_write,
                                fs_list,
                                fs_join,
                                fs_parent,
                            );
                            self.studio_exec_action(act);
                        }
                        '\u{8}' => {
                            let e = self.studio.term_ime.backspace();
                            Self::edit_string(&mut self.studio.term_input, e, 200);
                        }
                        _ if ch.is_ascii() && !ch.is_control() => {
                            let e = self.studio.term_ime.key(ch);
                            Self::edit_string(&mut self.studio.term_input, e, 200);
                        }
                        _ => {}
                    }
                }
                _ => {}
            },
            studio::Focus::Editor => {
                match k {
                    Key::Special(ScanCode::UP) => {
                        if let Some(t) = self.studio.active_mut() {
                            t.move_up();
                            t.ensure_visible(lay.vis_rows, lay.vis_cols);
                        }
                    }
                    Key::Special(ScanCode::DOWN) => {
                        if let Some(t) = self.studio.active_mut() {
                            t.move_down();
                            t.ensure_visible(lay.vis_rows, lay.vis_cols);
                        }
                    }
                    Key::Special(ScanCode::LEFT) => {
                        if let Some(t) = self.studio.active_mut() {
                            t.move_left();
                            t.ensure_visible(lay.vis_rows, lay.vis_cols);
                        }
                    }
                    Key::Special(ScanCode::RIGHT) => {
                        if let Some(t) = self.studio.active_mut() {
                            t.move_right();
                            t.ensure_visible(lay.vis_rows, lay.vis_cols);
                        }
                    }
                    Key::Special(ScanCode::HOME) => {
                        if let Some(t) = self.studio.active_mut() {
                            t.cur_col = 0;
                            t.ensure_visible(lay.vis_rows, lay.vis_cols);
                        }
                    }
                    Key::Special(ScanCode::END) => {
                        if let Some(t) = self.studio.active_mut() {
                            t.cur_col = t.lines[t.cur_line].chars().count();
                            t.ensure_visible(lay.vis_rows, lay.vis_cols);
                        }
                    }
                    Key::Special(ScanCode::PAGE_UP) => {
                        if let Some(t) = self.studio.active_mut() {
                            t.cur_line = t.cur_line.saturating_sub(lay.vis_rows);
                            t.ensure_visible(lay.vis_rows, lay.vis_cols);
                        }
                    }
                    Key::Special(ScanCode::PAGE_DOWN) => {
                        if let Some(t) = self.studio.active_mut() {
                            t.cur_line = (t.cur_line + lay.vis_rows).min(t.lines.len().saturating_sub(1));
                            t.ensure_visible(lay.vis_rows, lay.vis_cols);
                        }
                    }
                    Key::Special(ScanCode::DELETE) => {
                        if let Some(t) = self.studio.active_mut() {
                            t.delete();
                            t.ensure_visible(lay.vis_rows, lay.vis_cols);
                        }
                    }
                    Key::Printable(c) => {
                        let ch = char::from(c);
                        match ch {
                            '\u{13}' => self.studio_exec_action(studio::Action::SaveActive), // Ctrl+S
                            '\u{06}' => {
                                self.studio.find_open = true;
                                self.studio.focus = studio::Focus::Find;
                            }
                            '\u{03}' => self.studio.copy_line(),
                            '\u{01}' => self.studio.copy_all(),
                            '\u{16}' => {
                                self.studio.paste();
                                if let Some(t) = self.studio.active_mut() {
                                    t.ensure_visible(lay.vis_rows, lay.vis_cols);
                                }
                            }
                            '\t' => {
                                if let Some(t) = self.studio.active_mut() {
                                    t.insert_str("  ");
                                    t.ensure_visible(lay.vis_rows, lay.vis_cols);
                                }
                            }
                            '\u{8}' => {
                                let e = self.studio.ime.backspace();
                                if let Some(t) = self.studio.active_mut() {
                                    t.apply_ime(e);
                                    t.ensure_visible(lay.vis_rows, lay.vis_cols);
                                }
                            }
                            '\r' | '\n' => {
                                let e = self.studio.ime.key('\n');
                                if let Some(t) = self.studio.active_mut() {
                                    t.apply_ime(e);
                                    t.ensure_visible(lay.vis_rows, lay.vis_cols);
                                }
                            }
                            _ if ch.is_ascii() && !ch.is_control() => {
                                let e = self.studio.ime.key(ch);
                                if let Some(t) = self.studio.active_mut() {
                                    t.apply_ime(e);
                                    t.ensure_visible(lay.vis_rows, lay.vis_cols);
                                }
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    fn draw_studio(&self, cv: &mut Canvas, ox: i32, oy: i32, w: i32, h: i32, focused: bool, tick: u32) {
        let ch = h - TITLE_H;
        let lay = self.studio.layout(w, ch);
        let bg_ed = rgb(24, 27, 36);
        let bg_side = rgb(30, 34, 46);
        let bg_bar = rgb(38, 42, 56);
        let fg = rgb(220, 226, 240);
        let dim = rgb(130, 140, 165);

        cv.rect(ox, oy, w, ch, bg_ed);
        // サイドバー
        cv.rect(ox, oy, lay.side_w, ch - studio::STATUS_H, bg_side);
        cv.rect(ox, oy, lay.side_w, 24, bg_bar);
        let dlabel: String = self.studio.dir.chars().take(((lay.side_w - 88) / 8).max(1) as usize).collect();
        cv.text(ox + 6, oy + 8, &dlabel, 1, fg);
        cv.rect(ox + lay.side_w - 84, oy + 4, 24, 16, rgb(54, 62, 82));
        cv.text(ox + lay.side_w - 80, oy + 8, "..", 1, fg);
        cv.rect(ox + lay.side_w - 56, oy + 4, 28, 16, rgb(54, 62, 82));
        cv.text(ox + lay.side_w - 54, oy + 8, "+N", 1, fg);
        cv.rect(ox + lay.side_w - 24, oy + 4, 18, 16, rgb(54, 62, 82));
        cv.text(ox + lay.side_w - 19, oy + 8, "R", 1, fg);

        let tree_vis = ((ch - studio::STATUS_H - 28) / 18).max(1) as usize;
        let active_path = self.studio.active().map(|t| t.path.as_str()).unwrap_or("");
        for (i, (name, is_dir, _)) in self.studio.entries.iter().enumerate().skip(self.studio.tree_scroll).take(tree_vis) {
            let ry = oy + 26 + (i - self.studio.tree_scroll) as i32 * 18;
            let full = fs_join(&self.studio.dir, name);
            if full == active_path {
                cv.rect(ox + 2, ry, lay.side_w - 4, 17, rgb(52, 76, 128));
            }
            let max_c = ((lay.side_w - 14) / 8).max(1) as usize;
            let label = if *is_dir { format!("[{}]", name) } else { name.clone() };
            let shown: String = label.chars().take(max_c).collect();
            let col = if *is_dir { rgb(140, 200, 255) } else { fg };
            cv.text(ox + 8, ry + 5, &shown, 1, col);
        }

        // タブバー
        cv.rect(ox + lay.ed_x, oy, lay.ed_w, studio::TAB_H, bg_side);
        let tab_w = ((lay.ed_w - 8) / studio::MAX_TABS as i32).clamp(76, 132);
        for (i, tab) in self.studio.tabs.iter().enumerate() {
            let tx = ox + lay.ed_x + i as i32 * tab_w;
            let act = i == self.studio.cur_tab;
            cv.rect(tx, oy + 2, tab_w - 2, studio::TAB_H - 2, if act { bg_ed } else { bg_bar });
            if act {
                cv.rect(tx, oy + 2, tab_w - 2, 2, rgb(86, 156, 214));
            }
            let max_tc = ((tab_w - 24) / 8).max(1) as usize;
            let ttitle = if tab.dirty { format!("*{}", tab.name) } else { tab.name.clone() };
            let shown: String = ttitle.chars().take(max_tc).collect();
            cv.text(tx + 6, oy + 9, &shown, 1, if act { fg } else { dim });
            cv.text(tx + tab_w - 14, oy + 9, "x", 1, rgb(200, 110, 110));
        }

        // ツールバー
        let ty = oy + studio::TAB_H;
        cv.rect(ox + lay.ed_x, ty, lay.ed_w, studio::TOOL_H, bg_bar);
        for (id, label, bx, bw) in Self::studio_toolbar_btns() {
            let active_btn = (id == "find" && self.studio.find_open)
                || (id == "term" && self.studio.term_open);
            let bcol = if id == "run" {
                rgb(46, 130, 86)
            } else if active_btn {
                rgb(64, 96, 160)
            } else {
                rgb(54, 60, 78)
            };
            cv.rect(ox + lay.ed_x + bx, ty + 4, bw, 18, bcol);
            cv.text_center(ox + lay.ed_x + bx + bw / 2, ty + 9, label, 1, fg);
        }

        // 検索バー
        if self.studio.find_open {
            let fy = ty + studio::TOOL_H;
            cv.rect(ox + lay.ed_x, fy, lay.ed_w, 24, rgb(42, 46, 62));
            cv.rect(ox + lay.ed_x + 6, fy + 3, lay.ed_w - 72, 18, rgb(24, 27, 36));
            let fq = format!("Find: {}", self.studio.find_query);
            cv.text(ox + lay.ed_x + 12, fy + 8, &fq, 1, fg);
            cv.rect(ox + lay.ed_x + lay.ed_w - 60, fy + 3, 54, 18, rgb(56, 108, 198));
            cv.text_center(ox + lay.ed_x + lay.ed_w - 33, fy + 8, "Next", 1, rgb(255, 255, 255));
        }

        // エディタ本体
        let ed_ox = ox + lay.ed_x;
        let ed_oy = oy + lay.ed_y;
        cv.rect(ed_ox, ed_oy, studio::GUTTER_W, lay.ed_h, rgb(20, 23, 31));
        if let Some(tab) = self.studio.active() {
            for r in 0..lay.vis_rows {
                let li = tab.scroll_y + r;
                if li >= tab.lines.len() {
                    break;
                }
                let ry = ed_oy + 4 + r as i32 * studio::LINE_H;
                if li == tab.cur_line {
                    cv.rect(ed_ox + studio::GUTTER_W, ry - 1, lay.ed_w - studio::GUTTER_W, studio::LINE_H, rgb(34, 39, 54));
                }
                let lnum = format!("{:>4}", li + 1);
                cv.text(ed_ox + 4, ry + 2, &lnum, 1, if li == tab.cur_line { fg } else { dim });

                let line = &tab.lines[li];
                let spans = studio::highlight_line(&tab.path, line);
                for (ci, (bidx, ch)) in line.char_indices().enumerate().skip(tab.scroll_x).take(lay.vis_cols) {
                    let cx = ed_ox + studio::GUTTER_W + 6 + (ci - tab.scroll_x) as i32 * studio::CHAR_W;
                    let kind = spans
                        .iter()
                        .find(|(s, e, _)| bidx >= *s && bidx < *e)
                        .map(|(_, _, k)| *k)
                        .unwrap_or(studio::TokenKind::Normal);
                    let col = match kind {
                        studio::TokenKind::Normal => fg,
                        studio::TokenKind::Comment => rgb(106, 153, 85),
                        studio::TokenKind::Keyword => rgb(86, 156, 214),
                        studio::TokenKind::StringLit => rgb(206, 145, 120),
                        studio::TokenKind::Link => rgb(197, 134, 192),
                        studio::TokenKind::Var => rgb(220, 220, 170),
                        studio::TokenKind::Number => rgb(181, 206, 168),
                    };
                    cv.glyph(cx, ry + 2, ch, 1, col);
                }
            }
            // エディタカーソル
            if focused && self.studio.focus == studio::Focus::Editor && (tick / 15) % 2 == 0 {
                if tab.cur_line >= tab.scroll_y && tab.cur_line < tab.scroll_y + lay.vis_rows
                    && tab.cur_col >= tab.scroll_x && tab.cur_col <= tab.scroll_x + lay.vis_cols
                {
                    let cx = ed_ox + studio::GUTTER_W + 6 + (tab.cur_col - tab.scroll_x) as i32 * studio::CHAR_W;
                    let cy = ed_oy + 4 + (tab.cur_line - tab.scroll_y) as i32 * studio::LINE_H;
                    cv.rect(cx, cy, 2, studio::LINE_H - 2, rgb(120, 190, 255));
                }
            }
        } else {
            cv.text(ed_ox + studio::GUTTER_W + 12, ed_oy + 16, "Open a file from the left tree or +N", 1, dim);
        }

        // 下部ターミナル
        if lay.term_h > 0 {
            let term_oy = oy + lay.term_y;
            cv.rect(ed_ox, term_oy, lay.ed_w, lay.term_h, rgb(16, 18, 26));
            cv.rect(ed_ox, term_oy, lay.ed_w, 2, rgb(56, 108, 198));
            let tvis = ((lay.term_h - 24) / 12).max(1) as usize;
            let skip = self.studio.term_logs.len().saturating_sub(tvis);
            let max_tc = ((lay.ed_w - 16) / 8).max(1) as usize;
            for (i, line) in self.studio.term_logs.iter().skip(skip).enumerate() {
                let shown: String = line.chars().take(max_tc).collect();
                cv.text(ed_ox + 8, term_oy + 6 + i as i32 * 12, &shown, 1, rgb(180, 210, 190));
            }
            let py = term_oy + lay.term_h - 16;
            let cur = if focused && self.studio.focus == studio::Focus::Term && (tick / 15) % 2 == 0 { "_" } else { "" };
            let prompt = format!("lunade$ {}{}{}", self.studio.term_input, self.studio.term_ime.pending(), cur);
            let shown: String = prompt.chars().rev().take(max_tc).collect::<Vec<_>>().into_iter().rev().collect();
            cv.text(ed_ox + 8, py, &shown, 1, rgb(140, 220, 255));
        }

        // ステータスバー
        let sy = oy + lay.status_y;
        cv.rect(ox, sy, w, studio::STATUS_H, rgb(28, 74, 146));
        let ime_str = if self.studio.ime.jp { "JP" } else { "EN" };
        let pos_str = self
            .studio
            .active()
            .map(|t| format!("Ln {}, Col {}  [{}]", t.cur_line + 1, t.cur_col + 1, ime_str))
            .unwrap_or_else(|| format!("[{}]", ime_str));
        cv.text(ox + 8, sy + 6, &self.studio.status_msg, 1, rgb(255, 255, 255));
        cv.text(ox + w - 8 - Canvas::text_width(&pos_str, 1), sy + 6, &pos_str, 1, rgb(255, 255, 255));
    }

    // --- Clock ---
    fn clock_click(&mut self, lx: i32, ly: i32) {
        if (6..28).contains(&ly) {
            if (250..272).contains(&lx) {
                self.cal.1 -= 1;
                if self.cal.1 < 1 {
                    self.cal = (self.cal.0 - 1, 15);
                }
            } else if (468..490).contains(&lx) {
                self.cal.1 += 1;
                if self.cal.1 > 15 {
                    self.cal = (self.cal.0 + 1, 1);
                }
            }
        } else if (30..48).contains(&ly) && (250..322).contains(&lx) {
            let e = self.east_now();
            self.cal = (e.year, e.month);
        } else if (284..304).contains(&ly) && (8..250).contains(&lx) {
            self.tz = if self.tz >= 5 { -4 } else { self.tz + 1 };
            self.save_cfg();
        }
    }

    // --- Diijang (ブラウザ) ---
    /// 本文 (WEB_TS 倍) の 1 行の文字数
    fn web_cols(&self) -> usize {
        let (w, _) = self.win_size(App::Web);
        ((w - 24) / (8 * WEB_TS)).max(10) as usize
    }

    fn web_ctx(&self) -> web::Ctx {
        let e = self.east_now();
        web::Ctx {
            time: Self::east_time_text(&e),
            date: Self::east_date_text(&e),
            seed: (self.now_ms as u32) ^ self.hb.wrapping_mul(2_654_435_761),
        }
    }

    fn web_perms(&self) -> gpxv::Perms {
        gpxv::Perms { scripts: self.cfg.scripts, images: self.cfg.images }
    }

    fn web_sync(&mut self, force: bool) {
        let perms = self.web_perms();
        let ctx = self.web_ctx();
        let mut bridge = OsBridge {
            server: self.web.net_server.clone(),
            world: self.web.world.clone(),
            need_sync: false,
        };
        self.web.sync_page_with(&perms, &ctx, fs_read, force, Some(&mut bridge));
        if bridge.need_sync {
            self.sync_world();
        }
    }

    fn sync_world(&mut self) {
        let server = self.web.net_server.clone();
        self.last_world_sync_ms = self.now_ms;
        match net::fetch_world_feed(&server) {
            Ok(w) => {
                self.web.world_status = format!("Synced #{} ({})", w.tick_count, w.last_updated);
                self.web.world = Some(w);
                self.world_auto_ok = true;
            }
            Err(e) => {
                self.web.world_status = format!("Err: {}", e);
            }
        }
    }

    fn trigger_world_tick(&mut self) {
        let server = self.web.net_server.clone();
        match net::trigger_world_tick(&server) {
            Ok(_) => self.sync_world(),
            Err(e) => self.web.world_status = format!("Tick err: {}", e),
        }
    }

    fn post_board_from_web(&mut self) {
        let server = self.web.net_server.clone();
        let author = self.web.board_author.clone();
        let msg = self.web.board_msg.clone();
        match net::post_board(&server, &author, &msg) {
            Ok(()) => {
                self.web.board_msg.clear();
                self.sync_world();
            }
            Err(e) => {
                self.web.world_status = format!("Post err: {}", e);
            }
        }
    }

    fn web_rows(&self) -> (Vec<web::Row>, (u8, u8, u8)) {
        let ctx = self.web_ctx();
        web::build_rows(self.web.url(), &self.web, &ctx, self.web_cols())
    }

    fn row_h(row: &web::Row) -> i32 {
        match row.kind {
            web::RowKind::Heading => 8 * WEB_HS + 12,
            web::RowKind::Gap => 8,
            web::RowKind::Button | web::RowKind::Input => 8 * WEB_TS + 14,
            web::RowKind::Image => row.size.1 + 8,
            _ => 8 * WEB_TS + 6,
        }
    }

    fn web_go(&mut self, url: &str) {
        if let Some(idx_s) = url.strip_prefix("diijang://netpick/") {
            if let Ok(idx) = idx_s.parse::<usize>() {
                if let Some((_, img_url)) = self.web.net_results.get(idx).cloned() {
                    if let Err(e) = self.net_fetch_save(&img_url) {
                        self.web.net_status = e;
                    }
                }
            }
            return;
        }
        let target = if url == web::HOME && !self.cfg.home.is_empty() {
            self.cfg.home.clone()
        } else {
            url.to_string()
        };
        self.web.navigate(&target);
        self.web_scroll = 0;
        self.addr_focus = false;
        self.web_input = None;
        self.web_sync(false);
        if target == "diijang://set/light" || target == "diijang://set/dark" {
            self.cfg.web_dark = self.web.dark;
            self.save_cfg();
        }
    }

    fn web_scroll_by(&mut self, d: i32) {
        let (rows, _) = self.web_rows();
        let max = rows.len().saturating_sub(1) as i32;
        self.web_scroll = (self.web_scroll as i32 + d).clamp(0, max) as usize;
    }

    fn web_status_links() -> [(&'static str, &'static str, i32); 3] {
        let items = [(web::tr(K::WHistory), web::HISTORY), (web::tr(K::WBookmarks), web::BOOKMARKS), (web::tr(K::WSettings), web::SETTINGS)];
        let mut x = 8;
        let mut out = [("", "", 0); 3];
        for (i, (label, url)) in items.iter().enumerate() {
            out[i] = (*label, *url, x);
            x += Canvas::text_width(label, WEB_TS) + 24;
        }
        out
    }

    fn web_click(&mut self, lx: i32, ly: i32) {
        let (ww, wh) = self.win_size(App::Web);
        let ch = wh - TITLE_H;
        let n = self.web.tabs.len() as i32;
        // タブ
        if ly < WEB_TAB_H {
            let i = (lx - 4) / WEB_TAB_W;
            if lx >= 4 && i < n {
                if lx >= 4 + i * WEB_TAB_W + WEB_TAB_W - 24 {
                    self.web.close_tab(i as usize);
                } else {
                    self.web.cur = i as usize;
                }
                self.web_scroll = 0;
            } else if lx >= 4 + n * WEB_TAB_W && lx < 4 + n * WEB_TAB_W + WEB_BTN {
                self.web.new_tab();
                if !self.cfg.home.is_empty() {
                    let h = self.cfg.home.clone();
                    self.web.navigate(&h);
                }
                self.web_scroll = 0;
            }
            self.addr_focus = false;
            self.web_input = None;
            self.web_sync(false);
            return;
        }
        // ツールバー (戻る / 進む / 再読み込み / ホーム / アドレスらん / ブックマーク)
        if ly < WEB_TAB_H + WEB_TOOL_H {
            let b = |i: i32| (6 + i * (WEB_BTN + 6))..(6 + i * (WEB_BTN + 6) + WEB_BTN);
            if b(0).contains(&lx) {
                self.web.step(-1);
                self.web_scroll = 0;
                self.web_input = None;
                self.web_sync(false);
            } else if b(1).contains(&lx) {
                self.web.step(1);
                self.web_scroll = 0;
                self.web_input = None;
                self.web_sync(false);
            } else if b(2).contains(&lx) {
                self.web_scroll = 0;
                self.web_input = None;
                self.web_sync(true);
            } else if b(3).contains(&lx) {
                self.web_go(web::HOME);
                return;
            } else if lx >= 6 + 4 * (WEB_BTN + 6) && lx < ww - WEB_BTN - 12 {
                let u = self.web.url();
                self.addr = if u.starts_with("diijang://") { String::new() } else { u.to_string() };
                self.addr_ime.reset();
                self.addr_focus = true;
                self.web_input = None;
                return;
            } else if lx >= ww - WEB_BTN - 8 {
                self.web.toggle_mark();
                self.save_cfg();
            }
            self.addr_focus = false;
            return;
        }
        self.addr_focus = false;
        // 下の帯 (れきし / Bukkumaaku / せってい と スクロール)
        if ly >= ch - WEB_BAR_H {
            let step = self.cfg.scroll as i32;
            if lx >= ww - 2 * WEB_BTN - 8 && lx < ww - WEB_BTN - 4 {
                self.web_scroll_by(-step);
            } else if lx >= ww - WEB_BTN - 4 {
                self.web_scroll_by(step);
            } else {
                for (label, url, x) in Self::web_status_links() {
                    if lx >= x && lx < x + Canvas::text_width(label, WEB_TS) {
                        self.web_go(url);
                        return;
                    }
                }
            }
            return;
        }
        // ページ内のリンク / ボタン / 入力らん
        let (rows, _) = self.web_rows();
        let mut y = WEB_PAGE_Y;
        for row in rows.iter().skip(self.web_scroll) {
            let h = Self::row_h(row);
            if ly >= y && ly < y + h {
                match row.kind {
                    web::RowKind::Link
                        if lx >= 12 && lx < 12 + Canvas::text_width(&row.text, WEB_TS) =>
                    {
                        let url = row.url.clone();
                        self.web_go(&url);
                    }
                    web::RowKind::Button => {
                        let bw = (Canvas::text_width(&row.text, WEB_TS) + 24).min(ww - 24);
                        if lx >= 12 && lx < 12 + bw {
                            if row.url == "net:search" {
                                self.net_search_run();
                            } else if row.url == "net:fetch" {
                                let u = self.web.net_query.trim().to_string();
                                match self.net_fetch_save(&u) {
                                    Ok(_) => {}
                                    Err(e) => self.web.net_status = e,
                                }
                            } else if row.url == "world:sync" {
                                self.sync_world();
                            } else if row.url == "world:tick" {
                                self.trigger_world_tick();
                            } else if row.url == "world:post" {
                                self.post_board_from_web();
                            } else if let Some(func) = row.url.strip_prefix("xv:") {
                                let ctx = self.web_ctx();
                                let mut bridge = OsBridge {
                                    server: self.web.net_server.clone(),
                                    world: self.web.world.clone(),
                                    need_sync: false,
                                };
                                let goto = self
                                    .web
                                    .page
                                    .as_mut()
                                    .and_then(|pg| pg.press_with(func, &ctx, Some(&mut bridge)));
                                if bridge.need_sync {
                                    self.sync_world();
                                }
                                if let Some(u) = goto {
                                    self.web_go(&u);
                                }
                            }
                        }
                    }
                    web::RowKind::Input => {
                        if let Some(var) = row.url.strip_prefix("in:") {
                            self.web_input = Some(var.to_string());
                            self.web_input_ime.reset();
                            return;
                        }
                    }
                    _ => {}
                }
                if row.kind != web::RowKind::Input {
                    self.web_input = None;
                }
                return;
            }
            y += h;
        }
        self.web_input = None;
    }

    fn drag_to(&mut self, mx: i32, my: i32) {
        if let (Some((ox, oy)), Some(w)) = (self.drag, self.wins.last_mut()) {
            if !w.maximized {
                w.x = mx - ox;
                w.y = (my - oy).max(28);
            }
        }
    }

    /// IME が返した「末尾への編集」を文字列に適用する (文字数上限つき)
    fn edit_string(target: &mut String, e: ime::Edit, max: usize) {
        for _ in 0..e.del {
            target.pop();
        }
        let mut n = target.chars().count();
        for ch in e.ins.chars() {
            if n >= max {
                break;
            }
            target.push(ch);
            n += 1;
        }
    }

    fn apply_web_input_edit(&mut self, var: &str, e: ime::Edit) {
        if var == "net_server" {
            Self::edit_string(&mut self.web.net_server, e, 200);
            self.save_cfg();
        } else if var == "net_query" {
            Self::edit_string(&mut self.web.net_query, e, 240);
        } else if var == "board_author" {
            Self::edit_string(&mut self.web.board_author, e, 32);
        } else if var == "board_msg" {
            Self::edit_string(&mut self.web.board_msg, e, 180);
        } else if let Some(pg) = self.web.page.as_mut() {
            let mut val = pg.input_value(var);
            Self::edit_string(&mut val, e, 200);
            pg.set_input(var, val);
        }
    }

    fn apply_edit(&mut self, e: ime::Edit) {
        self.doc_msg.clear();
        Self::edit_string(&mut self.doc, e, DOC_MAX);
    }

    /// キー入力を文字として受け取る窓がいま前面にあるか (Docs / アドレスらん / ページ入力)
    fn wants_text(&self) -> bool {
        match self.top_app() {
            Some(App::Docs) | Some(App::Studio) => true,
            Some(App::Web) => self.addr_focus || self.web_input.is_some(),
            _ => false,
        }
    }

    fn key(&mut self, k: Key) {
        let top = self.top_app();
        if top == Some(App::Studio)
            && !matches!(k, Key::Special(ScanCode::FUNCTION_11) | Key::Special(ScanCode::FUNCTION_12))
        {
            self.studio_key(k);
            return;
        }
        match k {
            Key::Special(ScanCode::ESCAPE) => {
                self.ring = false;
                self.addr_focus = false;
                self.web_input = None;
            }
            // F1: 東暦日本語 <-> 英語
            Key::Special(ScanCode::FUNCTION_1) if top == Some(App::Docs) => {
                let e = self.ime.toggle();
                self.apply_edit(e);
            }
            Key::Special(ScanCode::FUNCTION_1) if top == Some(App::Web) && self.addr_focus => {
                let e = self.addr_ime.toggle();
                Self::edit_string(&mut self.addr, e, 200);
            }
            Key::Special(ScanCode::FUNCTION_1) if top == Some(App::Web) && self.web_input.is_some() => {
                let e = self.web_input_ime.toggle();
                if let Some(var) = self.web_input.clone() {
                    self.apply_web_input_edit(&var, e);
                }
            }
            // F11: 最前面ウィンドウのフルスクリーン / 最大化切替
            Key::Special(ScanCode::FUNCTION_11) if top.is_some() => {
                self.toggle_maximize_top();
            }
            // F2: 保存
            Key::Special(ScanCode::FUNCTION_2) if top == Some(App::Docs) => self.save_doc(),
            Key::Special(ScanCode::PAGE_UP) if top == Some(App::Web) => self.web_scroll_by(-8),
            Key::Special(ScanCode::PAGE_DOWN) if top == Some(App::Web) => self.web_scroll_by(8),
            Key::Special(ScanCode::PAGE_UP) if top == Some(App::Files) => {
                self.fs_scroll = self.fs_scroll.saturating_sub(self.files_visible());
            }
            Key::Special(ScanCode::PAGE_DOWN) if top == Some(App::Files) => {
                let max = self.fs_entries.len().saturating_sub(self.files_visible());
                self.fs_scroll = (self.fs_scroll + self.files_visible()).min(max);
            }
            Key::Special(ScanCode::PAGE_UP) if top == Some(App::Settings) => {
                self.set_scroll = self.set_scroll.saturating_sub(self.settings_vis());
            }
            Key::Special(ScanCode::PAGE_DOWN) if top == Some(App::Settings) => {
                let max = Self::SET_COUNT.saturating_sub(self.settings_vis());
                self.set_scroll = (self.set_scroll + self.settings_vis()).min(max);
            }
            Key::Printable(c) => {
                let ch = char::from(c);
                match top {
                    Some(App::Docs) => {
                        let e = match ch {
                            '\u{8}' => self.ime.backspace(),
                            '\r' | '\n' => self.ime.key('\n'),
                            _ if ch.is_ascii() && !ch.is_control() => self.ime.key(ch),
                            _ => return,
                        };
                        self.apply_edit(e);
                    }
                    Some(App::Web) if self.addr_focus => match ch {
                        '\r' | '\n' => {
                            // 未確定のローマ字を確定してから開く
                            let e = self.addr_ime.key(' ');
                            Self::edit_string(&mut self.addr, e, 200);
                            let url = web::input_address(&self.addr);
                            self.web_go(&url);
                        }
                        '\u{8}' => {
                            let e = self.addr_ime.backspace();
                            Self::edit_string(&mut self.addr, e, 200);
                        }
                        _ if ch.is_ascii() && !ch.is_control() => {
                            let e = self.addr_ime.key(ch);
                            Self::edit_string(&mut self.addr, e, 200);
                        }
                        _ => {}
                    },
                    Some(App::Web) if self.web_input.is_some() => {
                        let Some(var) = self.web_input.clone() else { return };
                        match ch {
                            '\r' | '\n' => {
                                let e = self.web_input_ime.key(' ');
                                self.apply_web_input_edit(&var, e);
                                self.web_input = None;
                                if var == "net_query" {
                                    self.net_search_run();
                                } else if var == "board_msg" {
                                    self.post_board_from_web();
                                }
                            }
                            '\u{8}' => {
                                let e = self.web_input_ime.backspace();
                                self.apply_web_input_edit(&var, e);
                            }
                            _ if ch.is_ascii() && !ch.is_control() => {
                                let e = self.web_input_ime.key(ch);
                                self.apply_web_input_edit(&var, e);
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    // --- 描画 ---
    fn draw(&self, cv: &mut Canvas, mx: i32, my: i32, tick: u32) {
        let (sw, sh) = (cv.w as i32, cv.h as i32);
        let white = rgb(255, 255, 255);

        if let Some(st) = &self.setup {
            self.draw_setup(cv, mx, my, st);
            return;
        }
        // 日本語のときはかな・漢字を 16x16 フォントで描く (英語は 8x8 のドット文字のまま)
        cv.hi = self.lang != Lang::EcEn;

        if self.ring {
            self.draw_ring(cv, tick);
            draw_cursor(cv, mx, my, self.cfg.cursor);
            return;
        }

        if self.night {
            cv.gradient((10, 16, 40), (30, 44, 100));
        } else {
            cv.gradient((34, 76, 155), (96, 150, 225));
        }

        // トップバー
        cv.rect(0, 0, sw, 28, rgb(16, 34, 80));
        cv.text(12, 10, "Lunade OS", 1, white);
        let e = self.east_now();
        cv.text_center(sw / 2, 10, &Self::east_date_text(&e), 1, rgb(160, 200, 255));
        let live_badge = if let Some(w) = &self.web.world {
            format!("[Live {} {}C]", w.weather_cond, w.weather_temp)
        } else {
            String::from("[Sync]")
        };
        let t = format!("{:02}:{:03}", e.hour, e.minute);
        let tw = Canvas::text_width(&t, 1);
        let lw = Canvas::text_width(&live_badge, 1);
        let live_col = if self.web.world.is_some() { rgb(130, 230, 180) } else { rgb(160, 190, 240) };
        cv.text(sw - 24 - tw - lw, 10, &live_badge, 1, live_col);
        cv.text(sw - 12 - tw, 10, &t, 1, white);

        // ホーム
        cv.text_center(sw / 2, sh / 4, "Lunade.", 8, white);
        cv.text_center(sw / 2, sh / 4 + 90, tr(K::Tagline), 2, rgb(210, 225, 250));
        let tiles = [(tr(K::TileDocs), 'D'), (tr(K::TileWorks), 'F'), (tr(K::TileComms), '@')];
        for (i, (name, ic)) in tiles.iter().enumerate() {
            let (x, y, w, h) = Self::tile_rect(i, sw, sh);
            cv.rect(x, y, w, h, rgb(240, 244, 252));
            cv.glyph(x + 16, y + 20, *ic, 4, rgb(34, 76, 155));
            cv.text(x + 64, y + 28, name, 2, rgb(30, 40, 70));
        }

        // デスクトップ Toreki World Hub カード
        let hub_w = 500.min(sw - 40);
        let hub_x = (sw - hub_w) / 2;
        let hub_y = sh / 2 + 78;
        cv.rect(hub_x, hub_y, hub_w, 52, rgb(18, 38, 90));
        cv.rect(hub_x + 1, hub_y + 1, hub_w - 2, 50, rgb(24, 48, 108));
        if let Some(w) = &self.web.world {
            let line1 = format!("[Hub #{}] {} {}C | {}", w.tick_count, w.weather_cond, w.weather_temp, w.field("news"));
            let line2 = format!("ferry: {} ({}) | board: {}", w.ferry_status, w.ferry_next, w.board.len());
            cv.text(hub_x + 12, hub_y + 10, &line1.chars().take(42).collect::<String>(), 1, rgb(225, 240, 255));
            cv.text(hub_x + 12, hub_y + 28, &line2.chars().take(42).collect::<String>(), 1, rgb(160, 200, 245));
        } else {
            cv.text(hub_x + 12, hub_y + 10, "Toreki World Hub (Offline)", 1, rgb(220, 232, 252));
            cv.text(hub_x + 12, hub_y + 28, &self.web.world_status.chars().take(40).collect::<String>(), 1, rgb(160, 190, 235));
        }
        cv.rect(hub_x + hub_w - 134, hub_y + 14, 62, 24, rgb(54, 122, 186));
        cv.text_center(hub_x + hub_w - 103, hub_y + 22, "Board", 1, white);
        cv.rect(hub_x + hub_w - 64, hub_y + 14, 54, 24, rgb(46, 158, 120));
        cv.text_center(hub_x + hub_w - 37, hub_y + 22, "Sync", 1, white);

        // ドック
        let (dx, dy, _, _) = Self::dock_rect(0, sw, sh);
        let dn = DOCK.len() as i32;
        cv.rect(dx - 20, dy - 14, dn * 64 + (dn - 1) * 16 + 40, 64 + 38, rgb(14, 30, 72));
        for (i, (app, ic)) in DOCK.iter().enumerate() {
            let (x, y, w, h) = Self::dock_rect(i, sw, sh);
            let active = self.wins.iter().any(|win| win.app == *app);
            cv.rect(x, y, w, h, rgb(236, 240, 250));
            cv.glyph(x + 16, y + 16, *ic, 4, rgb(34, 76, 155));
            cv.text_center(x + w / 2, y + h + 4, app.title(), 1, white);
            if active {
                cv.rect(x + w / 2 - 4, y - 8, 8, 3, rgb(130, 190, 255));
            }
        }

        // ウィンドウ
        let n = self.wins.len();
        for (i, win) in self.wins.iter().enumerate() {
            self.draw_win(cv, win, i + 1 == n, tick);
        }

        draw_cursor(cv, mx, my, self.cfg.cursor);
    }

    fn draw_win(&self, cv: &mut Canvas, win: &Win, focused: bool, tick: u32) {
        let (x, y, w, h) = (win.x, win.y, win.w, win.h);
        let ink = rgb(30, 34, 48);
        cv.rect(x + 6, y + 6, w, h, rgb(12, 24, 60)); // 影
        cv.rect(x, y, w, h, rgb(245, 245, 241));
        let bar = if focused { rgb(34, 76, 155) } else { rgb(110, 120, 145) };
        cv.rect(x, y, w, TITLE_H, bar);
        cv.text(x + 10, y + 8, win.app.title(), 1, rgb(255, 255, 255));
        // 最大化 / 元に戻す ボタン
        cv.rect(x + w - 40, y + 4, 16, 16, rgb(56, 108, 198));
        if win.maximized {
            cv.rect(x + w - 37, y + 9, 10, 8, rgb(255, 255, 255));
            cv.rect(x + w - 35, y + 11, 6, 4, rgb(56, 108, 198));
        } else {
            cv.rect(x + w - 37, y + 7, 10, 10, rgb(255, 255, 255));
            cv.rect(x + w - 35, y + 9, 6, 6, rgb(56, 108, 198));
        }
        cv.rect(x + w - 20, y + 4, 16, 16, rgb(214, 80, 80));
        cv.glyph(x + w - 16, y + 8, 'x', 1, rgb(255, 255, 255));

        let (ox, oy) = (x, y + TITLE_H);
        match win.app {
            App::Files => {
                let ch = h - TITLE_H;
                cv.text(ox + 12, oy + 10, &self.fs_dir, 1, ink);
                cv.rect(ox + w - 56, oy + 4, 48, 20, rgb(220, 224, 234));
                cv.text(ox + w - 52, oy + 10, tr(K::FUp), 1, ink);
                let vis = self.files_visible();
                for (n, (name, is_dir, size)) in self.fs_entries.iter().enumerate().skip(self.fs_scroll).take(vis) {
                    let ry = oy + 30 + (n - self.fs_scroll) as i32 * 20;
                    if n == self.file_sel {
                        cv.rect(ox + 8, ry, w - 16, 18, rgb(200, 216, 246));
                    }
                    let label = if *is_dir { format!("[{}]", name) } else { name.clone() };
                    cv.text(ox + 16, ry + 5, &label, 1, ink);
                    if !*is_dir {
                        let sz = if *size >= 1024 { format!("{} KB", (*size + 1023) / 1024) } else { format!("{} B", size) };
                        cv.text(ox + w - 16 - Canvas::text_width(&sz, 1), ry + 5, &sz, 1, rgb(110, 116, 132));
                    }
                }
                if self.fs_entries.is_empty() {
                    cv.text(ox + 16, oy + 36, tr(K::FEmpty), 1, rgb(150, 154, 168));
                }
                let by = oy + ch - 26;
                cv.rect(ox + 8, by, 60, 20, rgb(34, 76, 155));
                cv.text_center(ox + 38, by + 6, tr(K::FOpen), 1, rgb(255, 255, 255));
                cv.rect(ox + 74, by, 60, 20, rgb(220, 224, 234));
                cv.text_center(ox + 104, by + 6, tr(K::FEdit), 1, ink);
                cv.rect(ox + 140, by, 64, 20, rgb(220, 224, 234));
                cv.text_center(ox + 172, by + 6, tr(K::FNew), 1, ink);
                cv.rect(ox + w - 60, by, 26, 20, rgb(220, 224, 234));
                cv.text(ox + w - 51, by + 6, "^", 1, ink);
                cv.rect(ox + w - 32, by, 24, 20, rgb(220, 224, 234));
                cv.text(ox + w - 24, by + 6, "v", 1, ink);
                cv.text(ox + 212, by + 6, tr(K::FHint), 1, rgb(150, 154, 168));
            }
            App::Studio => self.draw_studio(cv, ox, oy, w, h, focused, tick),
            App::Docs => {
                let cols = ((w - 24) / 8) as usize;
                let rows = ((h - TITLE_H - 52) / 10) as usize;
                if self.doc.is_empty() && self.ime.pending().is_empty() {
                    cv.text(ox + 12, oy + 12, tr(K::DHint), 1, rgb(150, 154, 168));
                }
                let gray = rgb(150, 154, 168);
                let (mut cx, mut cy) = (0usize, 0usize);
                // 確定済みの文書 + まだ確定していないローマ字 (灰色)
                let chars = self
                    .doc
                    .chars()
                    .map(|c| (c, false))
                    .chain(self.ime.pending().chars().map(|c| (c, true)));
                for (ch, pending) in chars {
                    if ch == '\n' {
                        cx = 0;
                        cy += 1;
                        continue;
                    }
                    if ch == ime::COMB {
                        // 結合斜線は直前のセルに重ねる (幅を取らない)
                        if cx > 0 && cy < rows {
                            cv.slash(ox + 12 + (cx as i32 - 1) * 8, oy + 12 + cy as i32 * 10, 1, ink);
                        }
                        continue;
                    }
                    if cx >= cols {
                        cx = 0;
                        cy += 1;
                    }
                    if cy >= rows {
                        break;
                    }
                    let col = if pending { gray } else { ink };
                    cv.glyph(ox + 12 + cx as i32 * 8, oy + 12 + cy as i32 * 10, ch, 1, col);
                    cx += 1;
                }
                if focused && (tick / 15) % 2 == 0 && cy < rows {
                    cv.glyph(ox + 12 + cx as i32 * 8, oy + 12 + cy as i32 * 10, '_', 1, rgb(34, 76, 155));
                }
                let mode = if self.ime.jp { tr(K::DModeJp) } else { tr(K::DModeEn) };
                let by = oy + h - TITLE_H - 22;
                cv.rect(ox, by - 4, w, 26, rgb(228, 232, 242));
                cv.text(ox + 12, by + 4, mode, 1, rgb(34, 76, 155));
                let name = match &self.doc_path {
                    Some(p) => p.as_str(),
                    None => tr(K::DUnsaved),
                };
                cv.text(ox + 150, by + 4, name, 1, ink);
                if !self.doc_msg.is_empty() {
                    cv.text(ox + 150, by - 12, &self.doc_msg, 1, rgb(30, 120, 70));
                }
                cv.rect(ox + w - 72, by - 2, 64, 20, rgb(34, 76, 155));
                cv.text(ox + w - 68, by + 4, tr(K::DSave), 1, rgb(255, 255, 255));
            }
            App::Clock => {
                let white = rgb(255, 255, 255);
                let e = self.east_now();
                // 29 時間の文字盤
                let (cx, cy, r) = (ox + 125, oy + 120, 100);
                cv.disc(cx, cy, r + 4, rgb(34, 76, 155));
                cv.disc(cx, cy, r, rgb(16, 22, 44));
                for i in 0..29i64 {
                    let ang = i * 36000 / 29;
                    let major = i % 5 == 0;
                    let (x0, y0) = polar(cx, cy, ang, r - if major { 12 } else { 7 });
                    let (x1, y1) = polar(cx, cy, ang, r - 2);
                    let col = if major { rgb(200, 220, 255) } else { rgb(110, 130, 180) };
                    cv.line(x0, y0, x1, y1, if major { 2 } else { 1 }, col);
                    if major {
                        let (tx, ty) = polar(cx, cy, ang, r - 24);
                        cv.text_center(tx, ty - 4, &format!("{}", i), 1, rgb(160, 200, 255));
                    }
                }
                let (ha, ma, sa) = east::hand_angles_centi(&e);
                let (hx, hy) = polar(cx, cy, ha, 52);
                cv.line(cx, cy, hx, hy, 4, white);
                let (mx2, my2) = polar(cx, cy, ma, 74);
                cv.line(cx, cy, mx2, my2, 3, rgb(200, 220, 255));
                let (sx, sy) = polar(cx, cy, sa, 88);
                cv.line(cx, cy, sx, sy, 1, rgb(255, 120, 120));
                cv.disc(cx, cy, 4, rgb(255, 120, 120));
                // デジタル + 日付
                cv.text_center(cx, oy + 232, &Self::east_time_text(&e), 2, ink);
                cv.text_center(cx, oy + 256, &lang::year_text(e.year), 1, ink);
                cv.text_center(cx, oy + 268, &lang::month_day_text(&e), 1, ink);
                cv.rect(ox + 8, oy + 284, 234, 20, rgb(228, 232, 242));
                cv.text(ox + 16, oy + 290, &format!("WST{:+}  ({} {:+})", self.tz, tr(K::CJapan), self.tz + 2), 1, rgb(34, 76, 155));
                // カレンダー
                let (cyear, cmon) = self.cal;
                cv.rect(ox + 250, oy + 6, 22, 22, rgb(220, 224, 234));
                cv.text(ox + 257, oy + 13, "<", 1, ink);
                cv.rect(ox + 468, oy + 6, 22, 22, rgb(220, 224, 234));
                cv.text(ox + 475, oy + 13, ">", 1, ink);
                cv.text_center(ox + 370, oy + 13, &lang::year_month_text(cyear, cmon), 1, ink);
                cv.rect(ox + 250, oy + 30, 72, 18, rgb(34, 76, 155));
                cv.text_center(ox + 286, oy + 35, tr(K::CToday), 1, white);
                for i in 0..7usize {
                    let name = lang::weekday(i);
                    cv.text_center(ox + 250 + i as i32 * 34 + 16, oy + 56, name, 1, rgb(110, 116, 132));
                }
                let first = east::weekday(cyear, cmon, 1) as i32;
                for d in 1..=east::days_in_month(cmon) as i32 {
                    let idx = first + d - 1;
                    let (col, row) = (idx % 7, idx / 7);
                    let (bx, by) = (ox + 250 + col * 34, oy + 68 + row * 26);
                    let today = e.year == cyear && e.month == cmon && e.day as i32 == d;
                    cv.rect(bx, by, 32, 24, if today { rgb(34, 76, 155) } else { rgb(232, 236, 246) });
                    cv.text_center(bx + 16, by + 8, &format!("{}", d), 1, if today { white } else { ink });
                }
            }
            App::Web => self.draw_web(cv, ox, oy, w, h, focused, tick),
            App::Calc => {
                cv.rect(ox + 8, oy + 8, w - 16, 36, rgb(26, 34, 58));
                let s = format!("{}", self.calc.cur);
                let tw = Canvas::text_width(&s, 2);
                cv.text(ox + w - 16 - tw, oy + 20, &s, 2, rgb(255, 255, 255));
                for (i, k) in CALC_KEYS.iter().enumerate() {
                    let (col, row) = ((i % 4) as i32, (i / 4) as i32);
                    let bx = ox + 8 + col * 64;
                    let by = oy + 52 + row * 48;
                    let accent = col == 3;
                    let bg = if accent { rgb(34, 76, 155) } else { rgb(220, 224, 234) };
                    let fg = if accent { rgb(255, 255, 255) } else { ink };
                    cv.rect(bx, by, 56, 40, bg);
                    cv.glyph(bx + 20, by + 12, *k, 2, fg);
                }
            }
            App::Settings => {
                let ch = h - TITLE_H;
                let vis = self.settings_vis();
                for n in 0..vis {
                    let idx = n + self.set_scroll;
                    if idx >= Self::SET_COUNT {
                        break;
                    }
                    let ry = oy + 8 + n as i32 * Self::SET_ROW_H;
                    let (label, val, accent) = self.settings_row(idx);
                    cv.rect(ox + 8, ry, w - 16, Self::SET_ROW_H - 4, rgb(228, 232, 242));
                    cv.text(ox + 16, ry + 9, label, 1, ink);
                    let max_val_c = 24usize;
                    let vtext: String = if val.chars().count() > max_val_c {
                        let mut s: String = val.chars().take(max_val_c - 2).collect();
                        s.push_str("..");
                        s
                    } else {
                        val
                    };
                    let vc = if accent { rgb(34, 76, 155) } else { rgb(170, 55, 55) };
                    cv.text(ox + w - 16 - Canvas::text_width(&vtext, 1), ry + 9, &vtext, 1, vc);
                }
                let by = oy + ch - 26;
                if !self.cfg_msg.is_empty() {
                    cv.text(ox + 12, by + 6, &self.cfg_msg, 1, rgb(190, 50, 50));
                } else {
                    cv.text(ox + 12, by + 6, tr(K::SRingEsc), 1, rgb(110, 116, 132));
                }
                cv.rect(ox + w - 60, by, 26, 20, rgb(220, 224, 234));
                cv.text(ox + w - 51, by + 6, "^", 1, ink);
                cv.rect(ox + w - 32, by, 24, 20, rgb(220, 224, 234));
                cv.text(ox + w - 24, by + 6, "v", 1, ink);
            }
            App::Sat => {
                cv.text(ox + 16, oy + 14, tr(K::SatLink), 1, rgb(30, 120, 70));
                for i in 0..6u32 {
                    let bh = 16 + ((tick / 8 + i * 5) % 6) as i32 * 10;
                    cv.rect(ox + 20 + i as i32 * 34, oy + 140 - bh, 24, bh, rgb(34, 76, 155));
                }
                cv.text(ox + 16, oy + 152, tr(K::SatRelay), 1, ink);
                cv.text(ox + 16, oy + 168, tr(K::SatAuth), 1, ink);
            }
        }
    }

    fn draw_web(&self, cv: &mut Canvas, ox: i32, oy: i32, w: i32, h: i32, focused: bool, tick: u32) {
        let ink = rgb(30, 34, 48);
        let dark = self.web.page.as_ref().and_then(|p| p.doc.dark).unwrap_or(self.web.dark);
        let (bg, fg, dim, link) = if dark {
            (rgb(24, 28, 40), rgb(225, 230, 245), rgb(140, 148, 170), rgb(130, 180, 255))
        } else {
            (rgb(255, 255, 255), ink, rgb(96, 102, 120), rgb(34, 76, 155))
        };
        let chrome = rgb(228, 232, 242);
        let ts = WEB_TS;
        let cell = 8 * ts; // 1 文字の幅 (= 高さ)
        // タブ
        cv.rect(ox, oy, w, WEB_TAB_H, rgb(206, 212, 228));
        let n = self.web.tabs.len();
        for (i, _) in self.web.tabs.iter().enumerate() {
            let tx = ox + 4 + i as i32 * WEB_TAB_W;
            let active = i == self.web.cur;
            cv.rect(tx, oy + 2, WEB_TAB_W - 4, WEB_TAB_H - 2, if active { chrome } else { rgb(190, 196, 214) });
            let title: String = self.web.tab_title(i).chars().filter(|c| *c != ime::COMB).take(((WEB_TAB_W - 36) / cell) as usize).collect();
            cv.text(tx + 6, oy + 7, &title, ts, ink);
            cv.text(tx + WEB_TAB_W - 4 - cell - 4, oy + 7, "x", ts, rgb(150, 70, 70));
        }
        if n < web::MAX_TABS {
            let px = ox + 4 + n as i32 * WEB_TAB_W;
            cv.rect(px, oy + 2, WEB_BTN, WEB_TAB_H - 2, chrome);
            cv.text(px + (WEB_BTN - cell) / 2, oy + 7, "+", ts, ink);
        }
        // ツールバー
        let ty = oy + WEB_TAB_H;
        cv.rect(ox, ty, w, WEB_TOOL_H, chrome);
        for (i, label) in ["<", ">", "R", "H"].iter().enumerate() {
            let bx = ox + 6 + i as i32 * (WEB_BTN + 6);
            cv.rect(bx, ty + 4, WEB_BTN, WEB_BTN, rgb(244, 246, 252));
            cv.text(bx + (WEB_BTN - cell) / 2, ty + 4 + (WEB_BTN - cell) / 2, label, ts, ink);
        }
        let ax = ox + 6 + 4 * (WEB_BTN + 6);
        let aw = w - (ax - ox) - WEB_BTN - 12;
        let text_y = ty + 4 + (WEB_BTN - cell) / 2;
        if self.addr_focus {
            cv.rect(ax - 2, ty + 2, aw + 4, WEB_BTN + 4, rgb(34, 76, 155));
        }
        cv.rect(ax, ty + 4, aw, WEB_BTN, rgb(255, 255, 255));
        let mode = if self.addr_ime.jp { "F1:[\u{3042}]" } else { "F1:[A]" };
        let mode_w = if self.addr_focus { Canvas::text_width(mode, 1) + 10 } else { 0 };
        let max_chars = ((aw - 16 - mode_w) / cell).max(1) as usize;
        if self.addr_focus {
            let shown: String = self.addr.chars().rev().take(max_chars).collect::<Vec<_>>().into_iter().rev().collect();
            cv.text(ax + 8, text_y, &shown, ts, ink);
            let tw = Canvas::text_width(&shown, ts);
            cv.text(ax + 8 + tw, text_y, self.addr_ime.pending(), ts, rgb(150, 154, 168));
            let pw = Canvas::text_width(self.addr_ime.pending(), ts);
            if focused && (tick / 15) % 2 == 0 {
                cv.text(ax + 8 + tw + pw, text_y, "_", ts, rgb(34, 76, 155));
            }
        } else {
            let url = self.web.url();
            if url == web::HOME {
                cv.text(ax + 8, text_y, web::tr(K::WPlaceholder), ts, rgb(150, 154, 168));
            } else {
                let shown: String = url.chars().take(max_chars).collect();
                cv.text(ax + 8, text_y, &shown, ts, ink);
            }
        }
        if self.addr_focus {
            cv.text(ax + aw - 6 - Canvas::text_width(mode, 1), ty + 4 + (WEB_BTN - 8) / 2, mode, 1, rgb(34, 76, 155));
        }
        let sx = ox + w - WEB_BTN - 8;
        cv.rect(sx, ty + 4, WEB_BTN, WEB_BTN, rgb(244, 246, 252));
        let star = if self.web.is_marked() { rgb(230, 170, 30) } else { rgb(170, 176, 190) };
        cv.text(sx + (WEB_BTN - cell) / 2, ty + 4 + (WEB_BTN - cell) / 2 + 2, "*", ts, star);

        // ページ
        let (rows, accent) = self.web_rows();
        let bottom = oy + (h - TITLE_H) - WEB_BAR_H;
        let page_top = oy + WEB_TAB_H + WEB_TOOL_H;
        cv.rect(ox, page_top, w, bottom - page_top, bg);
        cv.rect(ox, page_top, w, 4, rgb(accent.0, accent.1, accent.2));
        let mut y = oy + WEB_PAGE_Y;
        for row in rows.iter().skip(self.web_scroll) {
            let h = Self::row_h(row);
            if y + h > bottom {
                if row.kind == web::RowKind::Image {
                    if let Some(img) = &row.img {
                        if y < bottom {
                            cv.image(ox + 12, y + 2, img, row.size.0, row.size.1, bottom);
                        }
                    }
                }
                break;
            }
            match row.kind {
                web::RowKind::Heading => cv.text(ox + 12, y, &row.text, WEB_HS, fg),
                web::RowKind::Text => cv.text(ox + 12, y + 2, &row.text, ts, fg),
                web::RowKind::Dim => cv.text(ox + 12, y + 2, &row.text, ts, dim),
                web::RowKind::Link => {
                    cv.text(ox + 12, y + 2, &row.text, ts, link);
                    cv.rect(ox + 12, y + cell + 3, Canvas::text_width(&row.text, ts), 2, link);
                }
                web::RowKind::Button => {
                    let bw = (Canvas::text_width(&row.text, ts) + 24).min(w - 24);
                    let bh = cell + 10;
                    cv.rect(ox + 12, y + 2, bw, bh, rgb(accent.0, accent.1, accent.2));
                    cv.text(ox + 24, y + 7, &row.text, ts, rgb(255, 255, 255));
                }
                web::RowKind::Input => {
                    let var = row.url.strip_prefix("in:").unwrap_or("");
                    let act = self.web_input.as_deref() == Some(var);
                    let bh = cell + 10;
                    let mut bx = ox + 12;
                    if !row.text.is_empty() {
                        cv.text(ox + 12, y + 7, &row.text, ts, fg);
                        bx += Canvas::text_width(&row.text, ts) + 12;
                    }
                    let bw = (ox + w - 12 - bx).max(100);
                    let border = if act { rgb(34, 76, 155) } else { dim };
                    cv.rect(bx, y + 2, bw, bh, border);
                    cv.rect(bx + 2, y + 4, bw - 4, bh - 4, rgb(255, 255, 255));
                    let max_c = ((bw - 12) / cell).max(1) as usize;
                    let val = if act {
                        format!("{}{}", row.aux, self.web_input_ime.pending())
                    } else {
                        row.aux.clone()
                    };
                    let shown: String = val.chars().rev().take(max_c).collect::<Vec<_>>().into_iter().rev().collect();
                    cv.text(bx + 6, y + 7, &shown, ts, ink);
                    if act && focused && (tick / 15) % 2 == 0 {
                        let tw = Canvas::text_width(&shown, ts);
                        if tw + cell <= bw - 8 {
                            cv.text(bx + 6 + tw, y + 7, "_", ts, rgb(34, 76, 155));
                        }
                    }
                }
                web::RowKind::Image => {
                    if let Some(img) = &row.img {
                        cv.image(ox + 12, y + 2, img, row.size.0, row.size.1, bottom);
                    }
                }
                web::RowKind::Gap => {}
            }
            y += h;
        }
        // 下の帯
        cv.rect(ox, bottom, w, WEB_BAR_H, chrome);
        for (label, _, x) in Self::web_status_links() {
            cv.text(ox + x, bottom + (WEB_BAR_H - cell) / 2, label, ts, rgb(34, 76, 155));
        }
        cv.rect(ox + w - 2 * WEB_BTN - 8, bottom + 2, WEB_BTN - 2, WEB_BAR_H - 4, rgb(244, 246, 252));
        cv.text(ox + w - 2 * WEB_BTN - 8 + (WEB_BTN - 2 - cell) / 2, bottom + (WEB_BAR_H - cell) / 2, "^", ts, ink);
        cv.rect(ox + w - WEB_BTN - 4, bottom + 2, WEB_BTN - 2, WEB_BAR_H - 4, rgb(244, 246, 252));
        cv.text(ox + w - WEB_BTN - 4 + (WEB_BTN - 2 - cell) / 2, bottom + (WEB_BAR_H - cell) / 2, "v", ts, ink);
    }

    fn draw_ring(&self, cv: &mut Canvas, tick: u32) {
        let (sw, sh) = (cv.w as i32, cv.h as i32);
        cv.rect(0, 0, sw, sh, rgb(6, 8, 18));
        let r = (sh / 2 - 30).min(170);
        let (cx, cy) = (sw / 2, sh / 2);
        cv.disc(cx, cy, r + 5, rgb(80, 120, 220));
        cv.disc(cx, cy, r, rgb(16, 34, 84));
        let e = self.east_now();
        let t = Self::east_time_text(&e);
        cv.text_center(cx, cy - r / 2, "LUNADE", 2, rgb(160, 200, 255));
        cv.text_center(cx, cy - 12, &t, 3, rgb(255, 255, 255));
        cv.text_center(cx, cy + 20, &Self::east_date_text(&e), 1, rgb(160, 200, 255));
        let dots = (tick / 15) % 4;
        let status = format!("{}{}", tr(K::RingConnected), ".".repeat(dots as usize));
        cv.text_center(cx, cy + r / 2, &status, 1, rgb(130, 220, 170));
        cv.text_center(cx, sh - 24, tr(K::RingBack), 1, rgb(140, 150, 180));
    }
}

fn draw_cursor(cv: &mut Canvas, mx: i32, my: i32, cursor_scale: u8) {
    // 物理解像度で描く (論理 1px = s px)。矢印の斜めが s 倍の階段にならない
    let s = cv.s as i32 * (cursor_scale.clamp(1, 3) as i32);
    let (px, py) = (mx * cv.s as i32, my * cv.s as i32);
    for i in 0..14 * s {
        cv.rect_px(px, py + i, i / 2 + 3 * s, 1, rgb(0, 0, 0));
    }
    for i in s..13 * s {
        cv.rect_px(px + s, py + i, i / 2 + s, 1, rgb(255, 255, 255));
    }
}

/// 解像度から UI の拡大率を決める (縦 720 を基準に四捨五入、1..=4)
fn ui_scale(h: usize) -> usize {
    ((h + 360) / 720).clamp(1, 4)
}

// ---------------------------------------------------------------- main

/// 全デバイスにドライバを接続する (シェルの `connect -r` 相当)。
/// 起動時はコンソールに必要なものしか接続されず、USBマウスが未接続のため必要。
fn connect_all() {
    if let Ok(handles) = boot::locate_handle_buffer(SearchType::AllHandles) {
        for h in handles.iter() {
            let _ = boot::connect_controller(*h, None, None, true);
        }
    }
}

/// 開ける Pointer を全部開く。戻り値は (開けたもの, 見つかったハンドル数)
fn open_pointers() -> (Vec<ScopedProtocol<Pointer>>, usize) {
    let mut v = Vec::new();
    let mut found = 0;
    if let Ok(handles) = boot::find_handles::<Pointer>() {
        found = handles.len();
        for hd in handles {
            let opened = match boot::open_protocol_exclusive::<Pointer>(hd) {
                Ok(p) => Some(p),
                // 排他で開けない時は、他のドライバと共有する形で開く
                Err(_) => unsafe {
                    boot::open_protocol::<Pointer>(
                        OpenProtocolParams {
                            handle: hd,
                            agent: boot::image_handle(),
                            controller: None,
                        },
                        OpenProtocolAttributes::GetProtocol,
                    )
                    .ok()
                },
            };
            if let Some(mut p) = opened {
                let _ = p.reset(false);
                v.push(p);
            }
        }
    }
    (v, found)
}

fn open_absolute_pointers() -> (Vec<ScopedProtocol<AbsolutePointer>>, usize) {
    let mut v = Vec::new();
    let mut found = 0;
    if let Ok(handles) = boot::find_handles::<AbsolutePointer>() {
        found = handles.len();
        for hd in handles {
            let opened = match boot::open_protocol_exclusive::<AbsolutePointer>(hd) {
                Ok(p) => Some(p),
                Err(_) => unsafe {
                    boot::open_protocol::<AbsolutePointer>(
                        OpenProtocolParams { handle: hd, agent: boot::image_handle(), controller: None },
                        OpenProtocolAttributes::GetProtocol,
                    ).ok()
                },
            };
            if let Some(mut p) = opened {
                p.reset();
                v.push(p);
            }
        }
    }
    (v, found)
}

fn scale_absolute(value: u64, min: u64, max: u64, pixels: i32) -> i32 {
    if max <= min || pixels <= 1 { return 0; }
    let value = value.clamp(min, max) - min;
    ((value as u128 * (pixels - 1) as u128) / (max - min) as u128) as i32
}

/// MAX_W x MAX_H 以内で最大の解像度のモードを選ぶ
fn pick_mode(gop: &mut GraphicsOutput) {
    let mut best = None;
    let mut best_area = 0usize;
    for m in gop.modes() {
        let (mw, mh) = m.info().resolution();
        if mw <= MAX_W && mh <= MAX_H && mw * mh > best_area {
            best_area = mw * mh;
            best = Some(m);
        }
    }
    if let Some(m) = best {
        let _ = gop.set_mode(&m);
    }
}

fn splash(cv: &mut Canvas, gop: &mut GraphicsOutput) {
    let (sw, sh) = (cv.w as i32, cv.h as i32);
    let bg = rgb(10, 16, 40);
    cv.rect(0, 0, sw, sh, bg);
    let (cx, cy) = (sw / 2, sh / 2 - 30);
    cv.disc(cx, cy, 48, rgb(230, 235, 250));
    cv.disc(cx + 18, cy - 10, 42, bg); // 三日月
    cv.text_center(cx, cy + 80, "Lunade", 4, rgb(255, 255, 255));
    cv.text_center(cx, cy + 124, "MONSANPAS", 1, rgb(140, 160, 210));
    cv.flush(gop);
    wait_ms(1500);
}

/// 初回起動時に ESP の直下へ readme.txt や .gpxv 見本ファイルを置く
fn seed_files() {
    if !fs_exists("\\readme.txt") {
        let _ = fs_write("\\readme.txt", tr(K::Readme).as_bytes());
    }
    if !fs_exists("\\start.gpxv") {
        let _ = fs_write("\\start.gpxv", gpxv::SAMPLE_GPXV.as_bytes());
    }
    if !fs_exists("\\start.xal") {
        let _ = fs_write("\\start.xal", gpxv::SAMPLE_XAL.as_bytes());
    }
    if !fs_exists("\\start.xv") {
        let _ = fs_write("\\start.xv", gpxv::SAMPLE_XV.as_bytes());
    }
    if !fs_exists("\\moon.vpr") {
        let _ = fs_write("\\moon.vpr", &vpr::sample_moon());
    }
    if !fs_exists("\\world.gpxv") {
        let _ = fs_write("\\world.gpxv", LIVE_WORLD_GPXV.as_bytes());
    }
    if !fs_exists("\\world.xv") {
        let _ = fs_write("\\world.xv", LIVE_WORLD_XV.as_bytes());
    }
}

struct OsBridge {
    server: String,
    world: Option<net::WorldFeed>,
    need_sync: bool,
}

impl xv::Bridge for OsBridge {
    fn world_field(&mut self, key: &str) -> String {
        if self.world.is_none() {
            if let Ok(w) = net::fetch_world_feed(&self.server) {
                self.world = Some(w);
                self.need_sync = true;
            }
        }
        self.world.as_ref().map(|w| w.field(key)).unwrap_or_default()
    }

    fn kv_get(&mut self, key: &str) -> Result<String, String> {
        net::kv_get(&self.server, key)
    }

    fn kv_set(&mut self, key: &str, val: &str) -> Result<String, String> {
        let r = net::kv_set(&self.server, key, val)?;
        self.need_sync = true;
        Ok(r)
    }

    fn net_get(&mut self, path_or_url: &str) -> Result<String, String> {
        net::fetch_text(&self.server, path_or_url)
    }

    fn board_post(&mut self, author: &str, msg: &str) -> Result<(), String> {
        net::post_board(&self.server, author, msg)?;
        self.need_sync = true;
        Ok(())
    }
}

const LIVE_WORLD_GPXV: &str = "\
~gpxv 1
~title Toreki Live (.xv)
~accent 54 122 186
~xv world.xv
= Toreki World Hub (.gpxv + .xv)
.. server: lunade-net-bridge.mjs
いま の てんき: {w_cond} ({w_temp}C)
さいしん Nyuusu: {w_news}
きょお の ひとこと (motd): {w_motd}

= けいじばん & KV テスト
?? b_author | なまえ
?? b_msg | めっせえじ
[] とうこう (board_post) | do_post
[] motd を ほぞん (kv_set) | do_kv
[] さいよみこみ | do_reload
-> けいじばん を ひらく | diijang://board
~out
";

const LIVE_WORLD_XV: &str = "\
let w_cond = world(\"weather\");
let w_temp = world(\"temp\");
let w_news = world(\"news\");
let w_motd = world(\"motd\");
let b_author = \"GpxvUser\";
let b_msg = \"\";

fn do_reload() {
    w_cond = world(\"weather\");
    w_temp = world(\"temp\");
    w_news = world(\"news\");
    w_motd = kv_get(\"motd\");
    say(\"Reloaded:\", w_cond, w_temp, \"C / motd =\", w_motd);
}

fn do_post() {
    if (b_msg == \"\") {
        say(\"めっせえじ を いれて ね\");
        return;
    }
    board_post(b_author, b_msg);
    say(\"とうこう しました:\", b_msg);
    b_msg = \"\";
}

fn do_kv() {
    if (b_msg == \"\") {
        say(\"めっせえじ らん に いれた もじ を motd に ほぞん します\");
        return;
    }
    w_motd = kv_set(\"motd\", b_msg);
    say(\"KV motd saved:\", w_motd);
}
";

#[entry]
fn main() -> Status {
    // UEFI の既定 watchdog は一定時間後にリセットする。
    // このアプリは常駐ループで動くため、起動時に無効化する。
    let _ = boot::set_watchdog_timer(0, 0, None);
    uefi::helpers::init().unwrap();

    let gop_h = boot::get_handle_for_protocol::<GraphicsOutput>().unwrap();
    let mut gop = boot::open_protocol_exclusive::<GraphicsOutput>(gop_h).unwrap();
    pick_mode(&mut gop);
    let (pw, ph) = gop.current_mode_info().resolution();
    let saved_cfg = fs_read(cfg::PATH)
        .map(|b| cfg::Settings::parse(&String::from_utf8_lossy(&b)))
        .unwrap_or_default();
    let s = if (1..=4).contains(&saved_cfg.ui_scale) {
        saved_cfg.ui_scale as usize
    } else {
        ui_scale(ph)
    };
    // 以降の w, h は論理座標 (UI の座標系)。マウスやカーソルもこの座標で扱う
    let (w, h) = (pw / s, ph / s);

    // USBマウスのドライバを接続してから Pointer を開く
    connect_all();
    wait_ms(500); // USB列挙の完了待ち
    let (mut ptrs, mut found) = open_pointers();
    let (mut abs_ptrs, mut abs_found) = open_absolute_pointers();
    let (mut hid_ptrs, mut hid_found, mut hid_log) = open_hid_pointers();

    let mut cv = Canvas::new(pw, ph, s);
    splash(&mut cv, &mut gop);
    let mut last_unix = now_unix_s();
    let mut sub_ms: i64 = 0;

    let mut st = State::new(w as i32, h as i32);
    st.cfg = saved_cfg;
    // 保存してある設定を読む。言語がまだ無ければ (初回起動) セットアップ画面から始める
    match st.cfg.lang {
        Some(l) => {
            st.apply_lang(l);
            st.lang_saved = true;
            st.apply_cfg();
            seed_files();
            st.now_ms = now_unix_s() * 1000;
            st.sync_world();
            if !st.cfg.home.is_empty() {
                let home = st.cfg.home.clone();
                st.web_go(&home);
            }
            match st.cfg.autostart {
                1 => st.open(App::Web),
                2 => st.open(App::Docs),
                3 => st.open(App::Files),
                _ => {}
            }
        }
        None => {
            st.apply_lang(Lang::EcJa);
            st.apply_cfg();
            st.begin_setup();
        }
    }
    let (mut mx, mut my) = (w as i32 / 2, h as i32 / 2);
    let mut left = false;
    let mut prev_left = false;
    let mut tick: u32 = 0;
    let mut dirty = true;

    loop {
        if ptrs.is_empty() && abs_ptrs.is_empty() && hid_ptrs.is_empty() && tick % 120 == 0 {
            connect_all();
            (ptrs, found) = open_pointers();
            (abs_ptrs, abs_found) = open_absolute_pointers();
            (hid_ptrs, hid_found, hid_log) = open_hid_pointers();
            dirty = true;
        }
        st.ptr_count = ptrs.len();
        st.ptr_found = found;
        st.abs_count = abs_ptrs.len();
        st.abs_found = abs_found;
        st.hid_count = hid_ptrs.len();
        st.hid_found = hid_found;
        if st.hid_log != hid_log {
            st.hid_log = hid_log.clone();
            dirty = true;
        }

        // 現在時刻 (RTC は秒単位なので、秒の間はループ回数で端数を補う)
        let cur = now_unix_s();
        if cur != last_unix {
            last_unix = cur;
            sub_ms = 0;
        } else {
            sub_ms = (sub_ms + 16).min(999);
        }
        st.now_ms = cur * 1000 + sub_ms;

        let (mut dx, mut dy) = (0i32, 0i32);
        for ptr in ptrs.iter_mut() {
            match ptr.read_state() {
                Ok(Some(s)) => {
                    st.ev += 1;
                    st.last = (s.relative_movement[0], s.relative_movement[1], s.button[0]);
                    dirty = true;
                    dx += s.relative_movement[0] * MOUSE_SPEED;
                    dy += s.relative_movement[1] * MOUSE_SPEED;
                    left = s.button[0]; // 状態が変わった時だけ届くので保持する
                }
                Ok(None) => {}
                Err(e) => {
                    let message = format!("{:?}", e.status());
                    if st.ptr_error != message {
                        st.ptr_error = message;
                        dirty = true;
                    }
                }
            }
        }
        for ptr in abs_ptrs.iter_mut() {
            match ptr.read_state() {
                Ok(Some(s)) => {
                    let (min_x, max_x, min_y, max_y) = ptr.bounds();
                    mx = scale_absolute(s.current_x, min_x, max_x, w as i32);
                    my = scale_absolute(s.current_y, min_y, max_y, h as i32);
                    left = s.active_buttons & 1 != 0;
                    st.abs_ev += 1;
                    dirty = true;
                }
                Ok(None) => {}
                Err(e) => {
                    let message = format!("abs:{:?}", e.status());
                    if st.ptr_error != message {
                        st.ptr_error = message;
                        dirty = true;
                    }
                }
            }
        }
        // UsbIo 直読みの HID ポインタ (タブレットは絶対座標、マウスは相対移動)
        for dev in hid_ptrs.iter_mut() {
            while let Some((buf, n)) = dev.q.pop() {
                if let Some(s) = dev.layout.decode(&buf[..n]) {
                    st.hid_ev += 1;
                    dirty = true;
                    if s.abs {
                        mx = scale_absolute((s.x.clamp(s.xr.0, s.xr.1) - s.xr.0) as u64, 0, (s.xr.1 - s.xr.0) as u64, w as i32);
                        my = scale_absolute((s.y.clamp(s.yr.0, s.yr.1) - s.yr.0) as u64, 0, (s.yr.1 - s.yr.0) as u64, h as i32);
                    } else {
                        dx += s.x * MOUSE_SPEED;
                        dy += s.y * MOUSE_SPEED;
                    }
                    left = s.left;
                }
            }
            let cb = dev.q.calls.load(Ordering::Relaxed);
            if cb != st.hid_cb {
                st.hid_cb = cb;
                dirty = true;
            }
            if dev.q.err.swap(0, Ordering::Relaxed) != 0 {
                st.hid_err += 1;
                dirty = true;
                dev.rearm();
            }
        }
        if dx != 0 || dy != 0 {
            mx = (mx + dx).clamp(0, w as i32 - 1);
            my = (my + dy).clamp(0, h as i32 - 1);
            dirty = true;
        }
        if left && !prev_left {
            st.click(mx, my, w as i32, h as i32);
            dirty = true;
        } else if left {
            st.drag_to(mx, my);
        } else {
            st.drag = None;
        }
        prev_left = left;

        st.hb = tick / 30;
        while let Ok(Some(k)) = uefi::system::with_stdin(|i| i.read_key()) {
            st.keys += 1;
            st.lastk = match &k {
                Key::Printable(c) => u16::from(*c) as u32,
                Key::Special(sc) => 0x10000 + sc.0 as u32,
            };
            // F12: いつでも古文風の日本語 (2026年) に切り替えられる
            if matches!(k, Key::Special(ScanCode::FUNCTION_12)) {
                st.rescue_lang();
                dirty = true;
                continue;
            }
            // セットアップ画面ではキーを画面の操作に使う
            if st.setup.is_some() && st.setup_key(&k) {
                dirty = true;
                continue;
            }
            match k {
                // キーボードだけでも画面を操作できるようにする。
                // 矢印に加え WASD / HJKL もカーソル移動に使える。Studio が最前面の時は矢印をエディタに回す。
                Key::Special(ScanCode::UP) if st.top_app() != Some(App::Studio) => {
                    my = (my - KEY_STEP).max(0)
                }
                Key::Special(ScanCode::DOWN) if st.top_app() != Some(App::Studio) => {
                    my = (my + KEY_STEP).min(h as i32 - 1)
                }
                Key::Special(ScanCode::LEFT) if st.top_app() != Some(App::Studio) => {
                    mx = (mx - KEY_STEP).max(0)
                }
                Key::Special(ScanCode::RIGHT) if st.top_app() != Some(App::Studio) => {
                    mx = (mx + KEY_STEP).min(w as i32 - 1)
                }
                Key::Printable(c) if !st.wants_text() => match char::from(c) {
                    'w' | 'W' | 'k' | 'K' => my = (my - KEY_STEP).max(0),
                    's' | 'S' | 'j' | 'J' => my = (my + KEY_STEP).min(h as i32 - 1),
                    'a' | 'A' | 'h' | 'H' => mx = (mx - KEY_STEP).max(0),
                    'd' | 'D' | 'l' | 'L' => mx = (mx + KEY_STEP).min(w as i32 - 1),
                    '\t' | '\r' | '\n' | ' ' => st.click(mx, my, w as i32, h as i32),
                    _ => {}
                },
                Key::Printable(c) if char::from(c) == '\t' => {
                    st.click(mx, my, w as i32, h as i32)
                }
                other => st.key(other),
            }
            dirty = true;
        }

        tick = tick.wrapping_add(1);
        // サーバー接続済みのときだけ約 60 秒ごとにバックグラウンド同期
        if st.world_auto_ok && st.now_ms - st.last_world_sync_ms >= 60_000 {
            st.sync_world();
            dirty = true;
        }
        // 時計・アニメーション更新 (東暦の 1 秒は現実の約 0.14 秒なので、時計が見えている間は速く)
        let fast = st.ring || st.wins.iter().any(|w| w.app == App::Clock);
        let period = if fast { 6 } else if st.wants_text() { 15 } else { 30 };
        if tick % period == 0 {
            dirty = true;
        }

        if dirty {
            st.draw(&mut cv, mx, my, tick);
            cv.flush(&mut gop);
            dirty = false;
        }
        wait_ms(16);
    }
}