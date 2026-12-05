//! Minimal PE resource reader: finds RT_GROUP_ICON and RT_ICON entries.
//!
//! We deliberately avoid a full PE library: only the headers, the section
//! table and the resource directory tree are needed, and keeping this small
//! keeps the wasm module tiny.

use crate::imageops;
use crate::model::{DeviceImage, IconItem, LoadError};
use std::collections::{HashMap, HashSet};

const RT_ICON: u32 = 3;
const RT_GROUP_ICON: u32 = 14;

struct Section {
    virtual_address: u32,
    virtual_size: u32,
    size_of_raw_data: u32,
    pointer_to_raw_data: u32,
}

struct Pe<'a> {
    data: &'a [u8],
    sections: Vec<Section>,
    resource_base: usize,
    size_of_headers: u32,
}

#[derive(Clone, Debug)]
struct Leaf {
    id: Option<u32>,
    name: Option<String>,
    data_offset: usize,
    size: usize,
}

fn rd16(d: &[u8], off: usize) -> Option<u32> {
    if off + 2 > d.len() {
        return None;
    }
    Some(u32::from(d[off]) | (u32::from(d[off + 1]) << 8))
}

fn rd32(d: &[u8], off: usize) -> Option<u32> {
    if off + 4 > d.len() {
        return None;
    }
    Some(
        u32::from(d[off])
            | (u32::from(d[off + 1]) << 8)
            | (u32::from(d[off + 2]) << 16)
            | (u32::from(d[off + 3]) << 24),
    )
}

impl<'a> Pe<'a> {
    fn parse(data: &'a [u8]) -> Result<Self, LoadError> {
        if data.len() < 0x40 || &data[..2] != b"MZ" {
            return Err(LoadError::NotPe);
        }
        let pe_off = rd32(data, 0x3C).ok_or(LoadError::Truncated)? as usize;
        if pe_off + 24 > data.len() || &data[pe_off..pe_off + 4] != b"PE\0\0" {
            return Err(LoadError::NotPe);
        }
        let coff = pe_off + 4;
        let num_sections = rd16(data, coff + 2).ok_or(LoadError::Truncated)? as usize;
        let opt_size = rd16(data, coff + 16).ok_or(LoadError::Truncated)? as usize;
        let opt = coff + 20;
        if opt + opt_size > data.len() {
            return Err(LoadError::Truncated);
        }
        let magic = rd16(data, opt).ok_or(LoadError::Truncated)?;
        let (dir_off, num_dirs_off) = match magic {
            0x10B => (opt + 96, opt + 92),
            0x20B => (opt + 112, opt + 108),
            _ => return Err(LoadError::NotPe),
        };
        let num_dirs = rd32(data, num_dirs_off).unwrap_or(0).min(16) as usize;
        if num_dirs < 3 {
            return Err(LoadError::NoIcons);
        }
        let resource_rva = rd32(data, dir_off + 16).ok_or(LoadError::Truncated)?;
        let resource_size = rd32(data, dir_off + 20).ok_or(LoadError::Truncated)?;
        if resource_rva == 0 || resource_size == 0 {
            return Err(LoadError::NoIcons);
        }
        let size_of_headers = rd32(data, opt + 60).unwrap_or(0x400);

        let sec_table = opt + opt_size;
        let mut sections = Vec::with_capacity(num_sections.min(96));
        for i in 0..num_sections {
            let off = sec_table + i * 40;
            if off + 40 > data.len() {
                return Err(LoadError::Truncated);
            }
            sections.push(Section {
                virtual_size: rd32(data, off + 8).unwrap_or(0),
                virtual_address: rd32(data, off + 12).unwrap_or(0),
                size_of_raw_data: rd32(data, off + 16).unwrap_or(0),
                pointer_to_raw_data: rd32(data, off + 20).unwrap_or(0),
            });
        }

        let mut pe = Self {
            data,
            sections,
            resource_base: 0,
            size_of_headers,
        };
        pe.resource_base = pe.rva_to_offset(resource_rva).ok_or(LoadError::NotPe)?;
        if pe.resource_base >= data.len() {
            return Err(LoadError::Truncated);
        }
        Ok(pe)
    }

    fn rva_to_offset(&self, rva: u32) -> Option<usize> {
        for sec in &self.sections {
            let va = sec.virtual_address;
            let size = sec.virtual_size.max(sec.size_of_raw_data);
            if rva >= va && (rva - va) < size {
                let delta = (rva - va) as usize;
                let off = sec.pointer_to_raw_data as usize + delta;
                if off < self.data.len() {
                    return Some(off);
                }
            }
        }
        if rva < self.size_of_headers {
            let off = rva as usize;
            if off < self.data.len() {
                return Some(off);
            }
        }
        None
    }

    fn read_name(&self, rel: usize) -> Option<String> {
        let off = self.resource_base.checked_add(rel)?;
        let len = rd16(self.data, off)? as usize;
        if len > 4096 {
            return None;
        }
        let start = off + 2;
        let end = start.checked_add(len * 2)?;
        if end > self.data.len() {
            return None;
        }
        let mut units = Vec::with_capacity(len);
        for i in 0..len {
            units.push(u16::from_le_bytes([
                self.data[start + i * 2],
                self.data[start + i * 2 + 1],
            ]));
        }
        Some(String::from_utf16_lossy(&units))
    }

    /// Read all leaves below the resource root whose type id is `ty`.
    fn leaves_of_type(&self, ty: u32) -> Vec<Leaf> {
        let mut out = Vec::new();
        let mut visited = HashSet::new();
        self.walk_dir(0, 0, ty, None, None, &mut out, &mut visited);
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn walk_dir(
        &self,
        rel: usize,
        depth: usize,
        ty: u32,
        name_id: Option<u32>,
        name_str: Option<String>,
        out: &mut Vec<Leaf>,
        visited: &mut HashSet<usize>,
    ) {
        if depth > 8 || !visited.insert(rel) {
            return;
        }
        let base = match self.resource_base.checked_add(rel) {
            Some(v) => v,
            None => return,
        };
        let header = match self.data.get(base..base + 16) {
            Some(h) => h,
            None => return,
        };
        let named = u32::from(header[12]) | (u32::from(header[13]) << 8);
        let ids = u32::from(header[14]) | (u32::from(header[15]) << 8);
        let total = named.saturating_add(ids);
        if total > 8192 {
            return;
        }
        for i in 0..total as usize {
            let eoff = base + 16 + i * 8;
            let name_field = match rd32(self.data, eoff) {
                Some(v) => v,
                None => return,
            };
            let off_field = match rd32(self.data, eoff + 4) {
                Some(v) => v,
                None => return,
            };
            let (id, sname) = if name_field & 0x8000_0000 != 0 {
                let s = self.read_name((name_field & 0x7FFF_FFFF) as usize);
                (None, s)
            } else {
                (Some(name_field & 0xFFFF), None)
            };
            let is_dir = off_field & 0x8000_0000 != 0;
            let child_rel = (off_field & 0x7FFF_FFFF) as usize;
            if depth == 0 {
                let t = id.unwrap_or(0);
                if t != ty {
                    continue;
                }
            }
            if depth > 0 {
            }
            if is_dir {
                if depth < 2 {
                    self.walk_dir(child_rel, depth + 1, ty, id, sname, out, visited);
                }
            } else if depth == 2 {
                // Language level: keep the first language of each name so we
                // behave like FindResource (one entry per resource name).
                let entry = match self.resource_base.checked_add(child_rel) {
                    Some(v) => v,
                    None => continue,
                };
                let (data_rva, size) = match (rd32(self.data, entry), rd32(self.data, entry + 4)) {
                    (Some(a), Some(b)) => (a, b),
                    _ => continue,
                };
                if size == 0 {
                    continue;
                }
                let data_off = match self.rva_to_offset(data_rva) {
                    Some(v) => v,
                    None => {
                        continue;
                    }
                };
                if data_off + size as usize > self.data.len() {
                    continue;
                }
                // Only take the first language for this name.
                let already = out
                    .iter()
                    .any(|l: &Leaf| l.id == name_id && l.name == name_str);
                if already {
                    continue;
                }
                out.push(Leaf {
                    id: name_id,
                    name: name_str.clone(),
                    data_offset: data_off,
                    size: size as usize,
                });
            }
        }
    }

    fn leaf_bytes(&self, leaf: &Leaf) -> &[u8] {
        &self.data[leaf.data_offset..leaf.data_offset + leaf.size]
    }

    /// True when the resource root has a named type called "MUI". Windows 11
    /// shell binaries use such a type to redirect resources to a .mui file.
    fn has_mui_type(&self) -> bool {
        let base = self.resource_base;
        let header = match self.data.get(base..base + 16) {
            Some(h) => h,
            None => return false,
        };
        let named = u32::from(header[12]) | (u32::from(header[13]) << 8);
        let ids = u32::from(header[14]) | (u32::from(header[15]) << 8);
        let total = named.saturating_add(ids).min(8192);
        for i in 0..total as usize {
            let eoff = base + 16 + i * 8;
            let name_field = match rd32(self.data, eoff) {
                Some(v) => v,
                None => return false,
            };
            if name_field & 0x8000_0000 == 0 {
                continue;
            }
            if let Some(name) = self.read_name((name_field & 0x7FFF_FFFF) as usize) {
                if name.eq_ignore_ascii_case("MUI") {
                    return true;
                }
            }
        }
        false
    }
}

fn png_dimensions(data: &[u8]) -> Option<(u32, u32, u32)> {
    // PNG signature + IHDR chunk. Returns (width, height, bits-per-pixel).
    if data.len() < 33 || !imageops::is_png(data) {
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

fn dib_dimensions(data: &[u8]) -> Option<(u32, u32, u32)> {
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

fn make_image(raw: &[u8], width: u32, height: u32, bit_count: u32, color_count: u32) -> DeviceImage {
    let mut img = DeviceImage {
        width,
        height,
        bit_count,
        color_count,
        data: raw.to_vec(),
        is_png: imageops::is_png(raw),
    };
    if img.is_png {
        if let Some((w, h, bpp)) = png_dimensions(raw) {
            img.width = w;
            img.height = h;
            img.bit_count = bpp;
            img.color_count = 0;
        }
    } else if let Some((w, h, bpp)) = dib_dimensions(raw) {
        img.width = w;
        img.height = h;
        img.bit_count = bpp;
    }
    img
}

pub fn parse_pe(data: &[u8]) -> Result<Vec<IconItem>, LoadError> {
    let pe = Pe::parse(data)?;
    let groups = pe.leaves_of_type(RT_GROUP_ICON);
    let icons = pe.leaves_of_type(RT_ICON);
    if groups.is_empty() && icons.is_empty() {
        if pe.has_mui_type() {
            return Err(LoadError::MuiStub);
        }
        return Err(LoadError::NoIcons);
    }

    let mut icon_by_id: HashMap<u32, &Leaf> = HashMap::new();
    for leaf in &icons {
        if let Some(id) = leaf.id {
            icon_by_id.entry(id).or_insert(leaf);
        }
    }

    let mut used: HashSet<u32> = HashSet::new();
    let mut result: Vec<IconItem> = Vec::new();

    for group in &groups {
        let bytes = pe.leaf_bytes(group);
        if bytes.len() < 6 {
            continue;
        }
        let count = u32::from(u16::from_le_bytes([bytes[4], bytes[5]])) as usize;
        if count == 0 || 6 + count * 14 > bytes.len() || count > 4096 {
            continue;
        }
        let mut images = Vec::with_capacity(count);
        for i in 0..count {
            let e = 6 + i * 14;
            let width = bytes[e] as u32; // 0 means 256
            let height = bytes[e + 1] as u32;
            let color_count = bytes[e + 2] as u32;
            let bit_count = u32::from(u16::from_le_bytes([bytes[e + 6], bytes[e + 7]]));
            let id = u32::from(u16::from_le_bytes([bytes[e + 12], bytes[e + 13]]));
            if id == 0 {
                continue;
            }
            let Some(leaf) = icon_by_id.get(&id) else {
                continue;
            };
            used.insert(id);
            let raw = pe.leaf_bytes(leaf);
            let (w, h) = if width == 0 { (256, 256) } else { (width, height) };
            images.push(make_image(raw, w, h, bit_count, color_count));
        }
        if images.is_empty() {
            continue;
        }
        result.push(IconItem::new(group.id, group.name.clone(), images));
    }

    // Stray RT_ICON resources that no group references are shown on their own,
    // exactly like the Win32 build does.
    for leaf in &icons {
        if let Some(id) = leaf.id {
            if used.contains(&id) {
                continue;
            }
        } else if leaf.id.is_none() && leaf.name.is_none() {
            continue;
        }
        let raw = pe.leaf_bytes(leaf);
        if raw.is_empty() {
            continue;
        }
        let (w, h, bits) = if imageops::is_png(raw) {
            png_dimensions(raw)
                .map(|(w, h, b)| (w, h, b))
                .unwrap_or((0, 0, 0))
        } else {
            dib_dimensions(raw).unwrap_or((0, 0, 0))
        };
        let img = make_image(raw, w, h, bits, 0);
        result.push(IconItem::new(leaf.id, leaf.name.clone(), vec![img]));
    }

    if result.is_empty() {
        if pe.has_mui_type() {
            return Err(LoadError::MuiStub);
        }
        return Err(LoadError::NoIcons);
    }
    Ok(result)
}
