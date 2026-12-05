//! Bitmap decoding (DIB + PNG), scaling and export encoders.
//!
//! The DIB path is a direct port of the original Win32 implementation: icon
//! bitmaps store the XOR image followed by a 1bpp AND mask and their header
//! height is twice the real height.

use std::io::Cursor;

pub const MAX_DIM: u32 = 8192;
pub const MAX_PIXELS: u64 = 4096 * 4096;

#[derive(Clone, Debug)]
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    /// Straight (non-premultiplied) RGBA, top-down.
    pub rgba: Vec<u8>,
}

impl Bitmap {
    pub fn empty() -> Self {
        Self {
            width: 0,
            height: 0,
            rgba: Vec::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0 || self.rgba.is_empty()
    }

    fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            rgba: vec![0; width as usize * height as usize * 4],
        }
    }

    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = (y as usize * self.width as usize + x as usize) * 4;
        [
            self.rgba[i],
            self.rgba[i + 1],
            self.rgba[i + 2],
            self.rgba[i + 3],
        ]
    }
}

pub fn is_png(data: &[u8]) -> bool {
    data.len() >= 8 && data[..8] == [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]
}

fn rd16(d: &[u8], off: usize) -> u32 {
    u32::from(d[off]) | (u32::from(d[off + 1]) << 8)
}

fn rd32(d: &[u8], off: usize) -> u32 {
    u32::from(d[off])
        | (u32::from(d[off + 1]) << 8)
        | (u32::from(d[off + 2]) << 16)
        | (u32::from(d[off + 3]) << 24)
}

fn extract_channel(v: u32, mask: u32) -> u32 {
    if mask == 0 {
        return 0;
    }
    let shift = mask.trailing_zeros();
    let m = mask >> shift;
    let val = (v & mask) >> shift;
    if m == 0 {
        0
    } else {
        (val * 255 + m / 2) / m
    }
}

/// Decode either a PNG frame or an icon DIB.
pub fn decode_image(data: &[u8]) -> Option<Bitmap> {
    if data.is_empty() {
        return None;
    }
    if is_png(data) {
        decode_png(data)
    } else {
        decode_dib(data)
    }
}

pub fn decode_dib(d: &[u8]) -> Option<Bitmap> {
    if d.len() < 40 {
        return None;
    }
    let bi_size = rd32(d, 0) as usize;
    if !(40..=d.len()).contains(&bi_size) {
        return None;
    }
    let width_i = rd32(d, 4) as i32;
    let height_i = rd32(d, 8) as i32;
    let bpp = rd16(d, 14);
    let comp = rd32(d, 16);
    let clr_used = rd32(d, 32);

    if width_i <= 0 {
        return None;
    }
    let w = width_i as u32;
    let bottom_up = height_i > 0;
    let full_h = height_i.unsigned_abs();
    // Icon DIBs append the AND mask, so biHeight = 2 * real height.
    let h = if full_h > 1 && full_h % 2 == 0 {
        full_h / 2
    } else {
        full_h
    };
    if w == 0 || h == 0 || w > MAX_DIM || h > MAX_DIM || u64::from(w) * u64::from(h) > MAX_PIXELS {
        return None;
    }
    if !matches!(bpp, 1 | 4 | 8 | 16 | 24 | 32) {
        return None;
    }
    if !matches!(comp, 0 | 3 | 6) {
        return None;
    }

    let mut pos = bi_size;
    let mut rmask = 0u32;
    let mut gmask = 0u32;
    let mut bmask = 0u32;
    let mut amask = 0u32;
    if comp == 3 || comp == 6 {
        if bi_size >= 108 {
            rmask = rd32(d, 40);
            gmask = rd32(d, 44);
            bmask = rd32(d, 48);
            if bi_size >= 124 {
                amask = rd32(d, 52);
            }
        } else {
            if pos + 12 > d.len() {
                return None;
            }
            rmask = rd32(d, pos);
            gmask = rd32(d, pos + 4);
            bmask = rd32(d, pos + 8);
            pos += 12;
            if comp == 6 {
                if pos + 4 > d.len() {
                    return None;
                }
                amask = rd32(d, pos);
                pos += 4;
            }
        }
    } else if bpp == 16 {
        rmask = 0x7C00;
        gmask = 0x03E0;
        bmask = 0x001F;
    } else if bpp == 32 {
        rmask = 0x00FF0000;
        gmask = 0x0000FF00;
        bmask = 0x000000FF;
        amask = 0xFF000000;
    }

    let mut pal_count = 0u32;
    if bpp <= 8 {
        pal_count = if clr_used != 0 { clr_used } else { 1 << bpp };
        pal_count = pal_count.min(256);
        if pos + pal_count as usize * 4 > d.len() {
            return None;
        }
    }
    let pal = &d[pos..];
    let xor_off = pos + pal_count as usize * 4;
    let stride = ((w as u64 * u64::from(bpp) + 31) / 32 * 4) as usize;
    let xor_len = stride.checked_mul(h as usize)?;
    if xor_off + xor_len > d.len() {
        return None;
    }
    let mask_stride = ((w as u64 + 31) / 32 * 4) as usize;
    let mask_off = xor_off + xor_len;
    let has_mask = mask_off
        .checked_add(mask_stride.checked_mul(h as usize)?)
        .map_or(false, |end| end <= d.len());

    // 32-bit icons sometimes carry a zero alpha channel; in that case the AND
    // mask decides transparency (the classic "all-zero alpha" fallback).
    let mut alpha_used = false;
    if bpp == 32 && amask != 0 {
        'scan: for y in 0..h as usize {
            let row = xor_off + y * stride;
            for x in 0..w as usize {
                let v = rd32(d, row + x * 4);
                if ((v & amask) >> amask.trailing_zeros()) != 0 {
                    alpha_used = true;
                    break 'scan;
                }
            }
        }
    }

    let mut out = Bitmap::new(w, h);
    for y in 0..h as usize {
        let sy = if bottom_up { h as usize - 1 - y } else { y };
        let row = xor_off + sy * stride;
        let mrow = if has_mask {
            Some(mask_off + sy * mask_stride)
        } else {
            None
        };
        for x in 0..w as usize {
            let transparent_by_mask = match mrow {
                Some(mo) => {
                    let byte = d[mo + (x >> 3)];
                    (byte >> (7 - (x & 7))) & 1 != 0
                }
                None => false,
            };
            let (mut r, mut g, mut b) = (0u32, 0u32, 0u32);
            let a;
            match bpp {
                32 => {
                    let v = rd32(d, row + x * 4);
                    r = extract_channel(v, rmask);
                    g = extract_channel(v, gmask);
                    b = extract_channel(v, bmask);
                    a = if alpha_used {
                        extract_channel(v, amask)
                    } else if transparent_by_mask {
                        0
                    } else {
                        255
                    };
                }
                24 => {
                    let p = row + x * 3;
                    b = u32::from(d[p]);
                    g = u32::from(d[p + 1]);
                    r = u32::from(d[p + 2]);
                    a = if transparent_by_mask { 0 } else { 255 };
                }
                16 => {
                    let v = rd16(d, row + x * 2);
                    r = extract_channel(v, rmask);
                    g = extract_channel(v, gmask);
                    b = extract_channel(v, bmask);
                    a = if amask != 0 && alpha_used {
                        extract_channel(v, amask)
                    } else if transparent_by_mask {
                        0
                    } else {
                        255
                    };
                }
                _ => {
                    let idx = match bpp {
                        8 => u32::from(d[row + x]),
                        4 => {
                            let v = d[row + (x >> 1)];
                            if x & 1 != 0 {
                                u32::from(v & 0x0F)
                            } else {
                                u32::from(v >> 4)
                            }
                        }
                        _ => {
                            let v = d[row + (x >> 3)];
                            u32::from((v >> (7 - (x & 7))) & 1)
                        }
                    };
                    if idx < pal_count {
                        let p = idx as usize * 4;
                        b = u32::from(pal[p]);
                        g = u32::from(pal[p + 1]);
                        r = u32::from(pal[p + 2]);
                    }
                    a = if transparent_by_mask { 0 } else { 255 };
                }
            }
            let o = (y * w as usize + x) * 4;
            out.rgba[o] = r as u8;
            out.rgba[o + 1] = g as u8;
            out.rgba[o + 2] = b as u8;
            out.rgba[o + 3] = a as u8;
        }
    }
    Some(out)
}

pub fn decode_png(data: &[u8]) -> Option<Bitmap> {
    let mut decoder = png::Decoder::new(Cursor::new(data));
    decoder.set_transformations(
        png::Transformations::EXPAND
            | png::Transformations::STRIP_16
            | png::Transformations::ALPHA,
    );
    let mut reader = decoder.read_info().ok()?;
    let info = reader.info().clone();
    if info.width == 0 || info.height == 0 || info.width > MAX_DIM || info.height > MAX_DIM {
        return None;
    }
    if u64::from(info.width) * u64::from(info.height) > MAX_PIXELS {
        return None;
    }
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let frame = reader.next_frame(&mut buf).ok()?;
    let data = &buf[..frame.buffer_size()];
    let w = frame.width as usize;
    let h = frame.height as usize;
    let mut out = Bitmap::new(frame.width, frame.height);
    let px = w * h;
    match frame.color_type {
        png::ColorType::Rgba => {
            if data.len() >= px * 4 {
                out.rgba.copy_from_slice(&data[..px * 4]);
            }
        }
        png::ColorType::Rgb => {
            if data.len() >= px * 3 {
                for i in 0..px {
                    out.rgba[i * 4] = data[i * 3];
                    out.rgba[i * 4 + 1] = data[i * 3 + 1];
                    out.rgba[i * 4 + 2] = data[i * 3 + 2];
                    out.rgba[i * 4 + 3] = 255;
                }
            }
        }
        png::ColorType::Grayscale => {
            if data.len() >= px {
                for i in 0..px {
                    let v = data[i];
                    out.rgba[i * 4] = v;
                    out.rgba[i * 4 + 1] = v;
                    out.rgba[i * 4 + 2] = v;
                    out.rgba[i * 4 + 3] = 255;
                }
            }
        }
        png::ColorType::GrayscaleAlpha => {
            if data.len() >= px * 2 {
                for i in 0..px {
                    let v = data[i * 2];
                    out.rgba[i * 4] = v;
                    out.rgba[i * 4 + 1] = v;
                    out.rgba[i * 4 + 2] = v;
                    out.rgba[i * 4 + 3] = data[i * 2 + 1];
                }
            }
        }
        png::ColorType::Indexed => return None,
    }
    Some(out)
}

/// Premultiplied-alpha resample: box filter when shrinking, bilinear when
/// growing. Ported from the Win32 build so thumbnails look identical.
pub fn scale(src: &Bitmap, nw: u32, nh: u32) -> Bitmap {
    if src.is_empty() || nw == 0 || nh == 0 {
        return Bitmap::empty();
    }
    if src.width == nw && src.height == nh {
        return src.clone();
    }
    let mut dst = Bitmap::new(nw, nh);
    if nw <= src.width && nh <= src.height {
        for y in 0..nh as usize {
            let y0 = y * src.height as usize / nh as usize;
            let mut y1 = ((y + 1) * src.height as usize + nh as usize - 1) / nh as usize;
            y1 = y1.min(src.height as usize);
            if y1 <= y0 {
                y1 = y0 + 1;
            }
            for x in 0..nw as usize {
                let x0 = x * src.width as usize / nw as usize;
                let mut x1 = ((x + 1) * src.width as usize + nw as usize - 1) / nw as usize;
                x1 = x1.min(src.width as usize);
                if x1 <= x0 {
                    x1 = x0 + 1;
                }
                let (mut ar, mut ag, mut ab, mut aa, mut cnt) = (0u64, 0u64, 0u64, 0u64, 0u64);
                for sy in y0..y1 {
                    for sx in x0..x1 {
                        let o = (sy * src.width as usize + sx) * 4;
                        let a = u64::from(src.rgba[o + 3]);
                        ar += u64::from(src.rgba[o]) * a;
                        ag += u64::from(src.rgba[o + 1]) * a;
                        ab += u64::from(src.rgba[o + 2]) * a;
                        aa += a;
                        cnt += 1;
                    }
                }
                let a = if cnt > 0 { (aa / cnt) as u32 } else { 0 };
                let r = if aa > 0 { (ar / aa) as u32 } else { 0 };
                let g = if aa > 0 { (ag / aa) as u32 } else { 0 };
                let b = if aa > 0 { (ab / aa) as u32 } else { 0 };
                let o = (y * nw as usize + x) * 4;
                dst.rgba[o] = r.min(255) as u8;
                dst.rgba[o + 1] = g.min(255) as u8;
                dst.rgba[o + 2] = b.min(255) as u8;
                dst.rgba[o + 3] = a as u8;
            }
        }
    } else {
        for y in 0..nh as usize {
            let fy = (y as f64 + 0.5) * src.height as f64 / nh as f64 - 0.5;
            let mut y0 = fy.floor() as i64;
            let mut dy = fy - fy.floor();
            let mut y1 = y0 + 1;
            if y0 < 0 {
                y0 = 0;
                dy = 0.0;
            }
            if y1 >= src.height as i64 {
                y1 = src.height as i64 - 1;
            }
            if y0 >= src.height as i64 {
                y0 = src.height as i64 - 1;
            }
            for x in 0..nw as usize {
                let fx = (x as f64 + 0.5) * src.width as f64 / nw as f64 - 0.5;
                let mut x0 = fx.floor() as i64;
                let mut dx = fx - fx.floor();
                let mut x1 = x0 + 1;
                if x0 < 0 {
                    x0 = 0;
                    dx = 0.0;
                }
                if x1 >= src.width as i64 {
                    x1 = src.width as i64 - 1;
                }
                if x0 >= src.width as i64 {
                    x0 = src.width as i64 - 1;
                }
                let wts = [
                    (1.0 - dx) * (1.0 - dy),
                    dx * (1.0 - dy),
                    (1.0 - dx) * dy,
                    dx * dy,
                ];
                let pos = [
                    (y0 as usize * src.width as usize + x0 as usize) * 4,
                    (y0 as usize * src.width as usize + x1 as usize) * 4,
                    (y1 as usize * src.width as usize + x0 as usize) * 4,
                    (y1 as usize * src.width as usize + x1 as usize) * 4,
                ];
                let (mut ar, mut ag, mut ab, mut aa) = (0.0, 0.0, 0.0, 0.0);
                for k in 0..4 {
                    let p = pos[k];
                    let a = f64::from(src.rgba[p + 3]) / 255.0;
                    aa += a * wts[k];
                    ar += f64::from(src.rgba[p]) * a * wts[k];
                    ag += f64::from(src.rgba[p + 1]) * a * wts[k];
                    ab += f64::from(src.rgba[p + 2]) * a * wts[k];
                }
                let a = aa;
                let r = if a > 0.0 { ar / a } else { 0.0 };
                let g = if a > 0.0 { ag / a } else { 0.0 };
                let b = if a > 0.0 { ab / a } else { 0.0 };
                let o = (y * nw as usize + x) * 4;
                dst.rgba[o] = (r + 0.5).min(255.0) as u8;
                dst.rgba[o + 1] = (g + 0.5).min(255.0) as u8;
                dst.rgba[o + 2] = (b + 0.5).min(255.0) as u8;
                dst.rgba[o + 3] = (a * 255.0 + 0.5).min(255.0) as u8;
            }
        }
    }
    dst
}

/// Composite straight-alpha RGBA over an opaque background colour (0xRRGGBB).
pub fn blend_on(src: &Bitmap, color: u32) -> Bitmap {
    let br = ((color >> 16) & 0xFF) as u32;
    let bg = ((color >> 8) & 0xFF) as u32;
    let bb = (color & 0xFF) as u32;
    let mut out = src.clone();
    for px in out.rgba.chunks_exact_mut(4) {
        let a = u32::from(px[3]);
        if a == 255 {
            continue;
        }
        if a == 0 {
            px[0] = br as u8;
            px[1] = bg as u8;
            px[2] = bb as u8;
        } else {
            px[0] = ((u32::from(px[0]) * a + br * (255 - a)) / 255) as u8;
            px[1] = ((u32::from(px[1]) * a + bg * (255 - a)) / 255) as u8;
            px[2] = ((u32::from(px[2]) * a + bb * (255 - a)) / 255) as u8;
        }
        px[3] = 255;
    }
    out
}

pub fn encode_png(bm: &Bitmap) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, bm.width, bm.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        if let Ok(mut writer) = encoder.write_header() {
            let _ = writer.write_image_data(&bm.rgba);
        }
    }
    out
}

/// 24bpp BMP with the background colour blended in, bottom-up like GDI.
pub fn encode_bmp(bm: &Bitmap, background: u32) -> Vec<u8> {
    let blended = blend_on(bm, background);
    let w = blended.width as usize;
    let h = blended.height as usize;
    let stride = (w * 3 + 3) / 4 * 4;
    let image_size = stride * h;
    let mut out = Vec::with_capacity(54 + image_size);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&((54 + image_size) as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&(h as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(image_size as u32).to_le_bytes());
    out.extend_from_slice(&[0u8; 16]);
    let mut row = vec![0u8; stride];
    for y in (0..h).rev() {
        for x in 0..w {
            let o = (y * w + x) * 4;
            row[x * 3] = blended.rgba[o + 2];
            row[x * 3 + 1] = blended.rgba[o + 1];
            row[x * 3 + 2] = blended.rgba[o];
        }
        out.extend_from_slice(&row);
    }
    out
}
