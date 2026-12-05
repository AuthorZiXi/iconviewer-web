//! IconViewer Web — the WebAssembly core.
//!
//! Parses PE resources / .ico / .cur files and returns metadata plus RGBA
//! bitmaps to the JavaScript frontend. The ABI is deliberately plain C:
//! `iv_*` functions, a shared output buffer, and raw pointers into wasm
//! linear memory. This keeps the build to just `cargo build` (no wasm-pack,
//! no JS glue code, no npm dependencies).

mod export;
mod ico;
mod imageops;
mod json;
mod model;
mod pe;

pub use imageops::Bitmap;
pub use model::{DeviceImage, FileKind, IconItem, LoadError, LoadedFile};

use std::cell::RefCell;
use std::collections::HashSet;

use export::{build_ico, build_zip, icon_base_name, sanitize_file_name, unique_name};
use imageops::{decode_image, encode_bmp, encode_png, scale};

#[derive(Default)]
pub struct Viewer {
    pub files: Vec<LoadedFile>,
    pub out: Vec<u8>,
}

impl Viewer {
    pub fn clear(&mut self) {
        self.files.clear();
        self.out.clear();
    }

    pub fn add_file(&mut self, name: &str, data: &[u8]) -> usize {
        let file = load_file(name, data);
        self.files.push(file);
        self.files.len() - 1
    }

    /// Build square RGBA thumbnails for every icon of one file.
    pub fn thumbnails(&self, file_index: usize, size: u32) -> Vec<u8> {
        let size = size.clamp(8, 256);
        let Some(file) = self.files.get(file_index) else {
            return Vec::new();
        };
        let px = (size * size * 4) as usize;
        let mut out = vec![0u8; file.icons.len() * px];
        for (i, icon) in file.icons.iter().enumerate() {
            if let Some(bitmap) = thumbnail_bitmap(icon, size) {
                let scaled = scale(&bitmap, size, size);
                out[i * px..(i + 1) * px].copy_from_slice(&scaled.rgba);
            }
        }
        out
    }

    /// Decode one device image for the preview: 8-byte header (w, h) + RGBA.
    pub fn preview(&self, file: usize, icon: usize, image: usize) -> Vec<u8> {
        let Some(img) = self
            .files
            .get(file)
            .and_then(|f| f.icons.get(icon))
            .and_then(|i| i.images.get(image))
        else {
            return Vec::new();
        };
        let Some(bitmap) = decode_image(&img.data) else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(8 + bitmap.rgba.len());
        out.extend_from_slice(&bitmap.width.to_le_bytes());
        out.extend_from_slice(&bitmap.height.to_le_bytes());
        out.extend_from_slice(&bitmap.rgba);
        out
    }

    pub fn export_icon(&self, file: usize, icon: usize) -> Vec<u8> {
        self.files
            .get(file)
            .and_then(|f| f.icons.get(icon))
            .map(build_ico)
            .unwrap_or_default()
    }

    pub fn export_image(&self, file: usize, icon: usize, image: usize, format: u32, bg: u32) -> Vec<u8> {
        let Some(img) = self
            .files
            .get(file)
            .and_then(|f| f.icons.get(icon))
            .and_then(|i| i.images.get(image))
        else {
            return Vec::new();
        };
        let Some(bitmap) = decode_image(&img.data) else {
            return Vec::new();
        };
        if format == 0 {
            encode_png(&bitmap)
        } else {
            encode_bmp(&bitmap, bg & 0xFFFFFF)
        }
    }

    /// Bundle one file's icons, or every icon, into a ZIP.
    pub fn export_zip(&self, only_file: Option<usize>, prefix: bool) -> Vec<u8> {
        let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
        let mut used = HashSet::new();
        let files: Vec<&LoadedFile> = match only_file {
            Some(i) => self.files.get(i).into_iter().collect(),
            None => self.files.iter().collect(),
        };
        for file in files {
            for icon in &file.icons {
                let bytes = build_ico(icon);
                if bytes.is_empty() {
                    continue;
                }
                let base = if prefix {
                    format!(
                        "{}_{}",
                        sanitize_file_name(&file.stem),
                        icon_base_name(icon)
                    )
                } else {
                    icon_base_name(icon)
                };
                let name = unique_name(&mut used, &base, "ico");
                entries.push((name, bytes));
            }
        }
        build_zip(&entries)
    }
}

/// Pick the frame that will look sharpest at `target` pixels. Prefer a frame
/// at least as large as the target (the smallest such frame, to avoid decoding
/// a 256px PNG when 128px is enough), then PNG over DIB, then deeper colour.
/// If every frame is smaller than the target, use the largest one.
fn thumbnail_bitmap(icon: &IconItem, target: u32) -> Option<Bitmap> {
    let mut candidates: Vec<usize> = (0..icon.images.len()).collect();
    candidates.sort_by_key(|&i| {
        let img = &icon.images[i];
        let (w, h) = img.display_size();
        let area = w.saturating_mul(h);
        let big = w >= target && h >= target;
        (
            !big,
            if big { area } else { u32::MAX - area },
            !img.is_png,
            std::cmp::Reverse(img.bits()),
        )
    });
    for i in candidates {
        if let Some(bitmap) = decode_image(&icon.images[i].data) {
            return Some(bitmap);
        }
    }
    None
}

fn has_icon_extension(name: &str) -> bool {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    ext == "ico" || ext == "cur"
}

pub fn load_file(name: &str, data: &[u8]) -> LoadedFile {
    let stem = model::path_stem(name);
    let make = |kind: FileKind, icons: Vec<IconItem>| LoadedFile {
        name: name.to_string(),
        stem: stem.clone(),
        kind,
        icons,
        error: None,
        bytes: data.len(),
    };

    if ico::looks_like_icon(data) {
        return match ico::parse_ico(data) {
            Ok((kind, images)) => make(kind, vec![IconItem::new(None, Some(stem.clone()), images)]),
            Err(e) => LoadedFile::failed(name.to_string(), stem, e, data.len()),
        };
    }
    if has_icon_extension(name) {
        return LoadedFile::failed(
            name.to_string(),
            stem,
            LoadError::InvalidIco,
            data.len(),
        );
    }
    if data.len() < 2 || &data[..2] != b"MZ" {
        return LoadedFile::failed(name.to_string(), stem, LoadError::NotPe, data.len());
    }
    match pe::parse_pe(data) {
        Ok(icons) => make(FileKind::Pe, icons),
        Err(e) => LoadedFile::failed(name.to_string(), stem, e, data.len()),
    }
}

// ---------------------------------------------------------------------------
// wasm ABI

thread_local! {
    static VIEWER: RefCell<Viewer> = RefCell::new(Viewer::default());
}

fn set_out(bytes: Vec<u8>) -> u32 {
    VIEWER.with(|v| {
        let mut v = v.borrow_mut();
        v.out = bytes;
        v.out.len() as u32
    })
}

fn bytes_from(ptr: *const u8, len: u32) -> Vec<u8> {
    if ptr.is_null() || len == 0 {
        return Vec::new();
    }
    unsafe { std::slice::from_raw_parts(ptr, len as usize).to_vec() }
}

#[no_mangle]
pub extern "C" fn iv_alloc(len: u32) -> *mut u8 {
    if len == 0 {
        return std::ptr::NonNull::<u8>::dangling().as_ptr();
    }
    let mut v: Vec<u8> = Vec::with_capacity(len as usize);
    let ptr = v.as_mut_ptr();
    std::mem::forget(v);
    ptr
}

#[no_mangle]
pub extern "C" fn iv_free(ptr: *mut u8, len: u32) {
    if ptr.is_null() || len == 0 {
        return;
    }
    unsafe {
        drop(Vec::from_raw_parts(ptr, len as usize, len as usize));
    }
}

#[no_mangle]
pub extern "C" fn iv_clear() {
    VIEWER.with(|v| v.borrow_mut().clear());
}

#[no_mangle]
pub extern "C" fn iv_add_file(
    name_ptr: *const u8,
    name_len: u32,
    data_ptr: *const u8,
    data_len: u32,
) -> u32 {
    let name = String::from_utf8_lossy(&bytes_from(name_ptr, name_len)).to_string();
    let data = bytes_from(data_ptr, data_len);
    VIEWER.with(|v| v.borrow_mut().add_file(&name, &data) as u32)
}

#[no_mangle]
pub extern "C" fn iv_remove_file(index: u32) -> u32 {
    VIEWER.with(|v| {
        let mut v = v.borrow_mut();
        if (index as usize) < v.files.len() {
            v.files.remove(index as usize);
            v.out.clear();
            1
        } else {
            0
        }
    })
}

#[no_mangle]
pub extern "C" fn iv_files_json() -> u32 {
    VIEWER.with(|v| {
        let json = json::files_json(&v.borrow());
        set_out(json.into_bytes())
    })
}

#[no_mangle]
pub extern "C" fn iv_out_ptr() -> *const u8 {
    VIEWER.with(|v| v.borrow().out.as_ptr())
}

#[no_mangle]
pub extern "C" fn iv_out_len() -> u32 {
    VIEWER.with(|v| v.borrow().out.len() as u32)
}

#[no_mangle]
pub extern "C" fn iv_thumbnails(file: u32, size: u32) -> u32 {
    let bytes = VIEWER.with(|v| v.borrow().thumbnails(file as usize, size));
    set_out(bytes)
}

#[no_mangle]
pub extern "C" fn iv_preview(file: u32, icon: u32, image: u32) -> u32 {
    let bytes = VIEWER.with(|v| v.borrow().preview(file as usize, icon as usize, image as usize));
    set_out(bytes)
}

#[no_mangle]
pub extern "C" fn iv_export_icon(file: u32, icon: u32) -> u32 {
    let bytes = VIEWER.with(|v| v.borrow().export_icon(file as usize, icon as usize));
    set_out(bytes)
}

#[no_mangle]
pub extern "C" fn iv_export_image(
    file: u32,
    icon: u32,
    image: u32,
    format: u32,
    background: u32,
) -> u32 {
    let bytes = VIEWER.with(|v| {
        v.borrow()
            .export_image(file as usize, icon as usize, image as usize, format, background)
    });
    set_out(bytes)
}

#[no_mangle]
pub extern "C" fn iv_export_zip(file: i32, prefix: u32) -> u32 {
    let only = if file < 0 { None } else { Some(file as usize) };
    let bytes = VIEWER.with(|v| v.borrow().export_zip(only, prefix != 0));
    set_out(bytes)
}
