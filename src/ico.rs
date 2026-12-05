//! Standalone .ico / .cur parsing (signature based, not extension based).

use crate::imageops;
use crate::model::{DeviceImage, FileKind, LoadError};

pub fn looks_like_icon(data: &[u8]) -> bool {
    if data.len() < 6 {
        return false;
    }
    let reserved = u16::from_le_bytes([data[0], data[1]]);
    let ty = u16::from_le_bytes([data[2], data[3]]);
    let count = u16::from_le_bytes([data[4], data[5]]);
    reserved == 0 && (ty == 1 || ty == 2) && count > 0
}

fn png_size(data: &[u8]) -> Option<(u32, u32, u32)> {
    if data.len() < 26 || !imageops::is_png(data) {
        return None;
    }
    let w = u32::from_be_bytes([data[16], data[17], data[18], data[19]]);
    let h = u32::from_be_bytes([data[20], data[21], data[22], data[23]]);
    let depth = data[24];
    let color_type = data[25];
    let channels = match color_type {
        0 => 1,
        2 => 3,
        3 => 1,
        4 => 2,
        6 => 4,
        _ => 1,
    };
    Some((w, h, u32::from(depth) * channels))
}

fn dib_size(data: &[u8]) -> Option<(u32, u32, u32)> {
    if data.len() < 40 {
        return None;
    }
    let bi_size = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
    if !(40..=data.len() as u32).contains(&bi_size) {
        return None;
    }
    let w = i32::from_le_bytes([data[4], data[5], data[6], data[7]]);
    let h = i32::from_le_bytes([data[8], data[9], data[10], data[11]]);
    let bpp = u32::from(u16::from_le_bytes([data[14], data[15]]));
    if w <= 0 || h == 0 {
        return None;
    }
    let full = h.unsigned_abs();
    let height = if full > 1 && full % 2 == 0 {
        full / 2
    } else {
        full
    };
    Some((w as u32, height, bpp))
}

pub fn parse_ico(data: &[u8]) -> Result<(FileKind, Vec<DeviceImage>), LoadError> {
    if data.len() < 6 {
        return Err(LoadError::Truncated);
    }
    if !looks_like_icon(data) {
        return Err(LoadError::InvalidIco);
    }
    let ty = u16::from_le_bytes([data[2], data[3]]);
    let kind = if ty == 2 { FileKind::Cur } else { FileKind::Ico };
    let count = u16::from_le_bytes([data[4], data[5]]) as usize;
    if count == 0 || count > 4096 {
        return Err(LoadError::InvalidIco);
    }
    let table_end = 6usize
        .checked_add(count.checked_mul(16).ok_or(LoadError::TooLarge)?)
        .ok_or(LoadError::TooLarge)?;
    if table_end > data.len() {
        return Err(LoadError::Truncated);
    }

    let mut images = Vec::with_capacity(count);
    for i in 0..count {
        let e = 6 + i * 16;
        let width = if data[e] == 0 { 256 } else { u32::from(data[e]) };
        let height = if data[e + 1] == 0 {
            256
        } else {
            u32::from(data[e + 1])
        };
        let color_count = u32::from(data[e + 2]);
        let bit_count = u32::from(u16::from_le_bytes([data[e + 6], data[e + 7]]));
        let bytes = u32::from_le_bytes([data[e + 8], data[e + 9], data[e + 10], data[e + 11]])
            as usize;
        let offset = u32::from_le_bytes([data[e + 12], data[e + 13], data[e + 14], data[e + 15]])
            as usize;
        if bytes == 0 || offset.checked_add(bytes).map_or(true, |end| end > data.len()) {
            continue;
        }
        let raw = &data[offset..offset + bytes];
        let mut img = DeviceImage {
            width,
            height,
            bit_count: if kind == FileKind::Cur { 0 } else { bit_count },
            color_count,
            data: raw.to_vec(),
            is_png: imageops::is_png(raw),
        };
        if img.is_png {
            if let Some((w, h, bpp)) = png_size(raw) {
                img.width = w;
                img.height = h;
                img.bit_count = bpp;
                img.color_count = 0;
            }
        } else if let Some((w, h, bpp)) = dib_size(raw) {
            img.width = w;
            img.height = h;
            img.bit_count = bpp;
        }
        images.push(img);
    }
    if images.is_empty() {
        return Err(LoadError::NoIcons);
    }
    Ok((kind, images))
}
