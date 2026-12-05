//! ICO assembly and a small store-only ZIP writer for batch export.

use crate::model::IconItem;

/// Rebuild a standalone .ico from a group icon: ICONDIR + all frames.
pub fn build_ico(icon: &IconItem) -> Vec<u8> {
    let count = icon.images.len();
    if count == 0 {
        return Vec::new();
    }
    let mut out = vec![0u8; 6 + count * 16];
    out[0] = 0;
    out[1] = 0;
    out[2] = 1;
    out[3] = 0;
    out[4] = (count & 0xFF) as u8;
    out[5] = ((count >> 8) & 0xFF) as u8;
    let mut offset = (6 + count * 16) as u32;
    for (i, img) in icon.images.iter().enumerate() {
        let (w, h) = img.display_size();
        let e = 6 + i * 16;
        out[e] = if w >= 256 { 0 } else { w as u8 };
        out[e + 1] = if h >= 256 { 0 } else { h as u8 };
        let colors = img.colors();
        out[e + 2] = if colors > 255 { 0 } else { colors as u8 };
        out[e + 3] = 0;
        out[e + 4] = 1;
        out[e + 5] = 0;
        let bits = img.bits() as u16;
        out[e + 6] = (bits & 0xFF) as u8;
        out[e + 7] = (bits >> 8) as u8;
        let size = img.data.len() as u32;
        out[e + 8..e + 12].copy_from_slice(&size.to_le_bytes());
        out[e + 12..e + 16].copy_from_slice(&offset.to_le_bytes());
        offset = offset.saturating_add(size);
    }
    for img in &icon.images {
        out.extend_from_slice(&img.data);
    }
    out
}

pub fn sanitize_file_name(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if ch.is_control() || matches!(ch, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
            out.push('_');
        } else {
            out.push(ch);
        }
    }
    let trimmed = out.trim_matches([' ', '.']).to_string();
    if trimmed.is_empty() {
        "icon".to_string()
    } else {
        trimmed
    }
}

pub fn icon_base_name(icon: &IconItem) -> String {
    if let Some(name) = &icon.name {
        sanitize_file_name(name)
    } else {
        sanitize_file_name(&format!("#{}", icon.id.unwrap_or(0)))
    }
}


// ---------------------------------------------------------------------------
// Store-only ZIP (no compression): enough for a batch of .ico files and it
// avoids pulling a deflate dependency into the wasm module.

fn crc32(data: &[u8]) -> u32 {
    const TABLE: [u32; 256] = make_crc_table();
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc = (crc >> 8) ^ TABLE[((crc ^ u32::from(b)) & 0xFF) as usize];
    }
    !crc
}

const fn make_crc_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
}

pub fn build_zip(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    let dos_time = 0u16;
    let dos_date = 0x21u16; // 1980-01-01

    for (name, data) in entries {
        let name_bytes = name.as_bytes();
        let crc = crc32(data);
        let offset = out.len() as u32;

        out.extend_from_slice(&0x0403_4B50u32.to_le_bytes()); // local header
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 names
        out.extend_from_slice(&0u16.to_le_bytes()); // store
        out.extend_from_slice(&dos_time.to_le_bytes());
        out.extend_from_slice(&dos_date.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        central.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central.extend_from_slice(&0x0800u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&dos_time.to_le_bytes());
        central.extend_from_slice(&dos_date.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra
        central.extend_from_slice(&0u16.to_le_bytes()); // comment
        central.extend_from_slice(&0u16.to_le_bytes()); // disk start
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }

    let central_offset = out.len() as u32;
    let central_size = central.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&central_size.to_le_bytes());
    out.extend_from_slice(&central_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

pub fn unique_name(used: &mut std::collections::HashSet<String>, base: &str, ext: &str) -> String {
    let mut name = format!("{base}.{ext}");
    let mut n = 2;
    while used.contains(&name) {
        name = format!("{base} ({n}).{ext}");
        n += 1;
    }
    used.insert(name.clone());
    name
}
