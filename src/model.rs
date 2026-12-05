//! Shared data model: loaded files, icons and their device images.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Pe,
    Ico,
    Cur,
}

impl FileKind {
    pub fn as_str(self) -> &'static str {
        match self {
            FileKind::Pe => "pe",
            FileKind::Ico => "ico",
            FileKind::Cur => "cur",
        }
    }
}

/// A reason a file could not be shown. Kept as a stable key so the frontend
/// can localise the message without us shipping UI strings twice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadError {
    NotPe,
    InvalidIco,
    NoIcons,
    /// The PE file is an MUI stub: its icons live in a sibling .mui file.
    MuiStub,
    Truncated,
    TooLarge,
}

impl LoadError {
    pub fn as_str(self) -> &'static str {
        match self {
            LoadError::NotPe => "not_pe",
            LoadError::InvalidIco => "invalid_ico",
            LoadError::NoIcons => "no_icons",
            LoadError::MuiStub => "mui_stub",
            LoadError::Truncated => "truncated",
            LoadError::TooLarge => "too_large",
        }
    }
}

/// One frame of an icon (a "device image"): a size/colour-depth variant.
#[derive(Clone, Debug)]
pub struct DeviceImage {
    pub width: u32,
    pub height: u32,
    pub bit_count: u32,
    pub color_count: u32,
    /// Raw frame bytes as stored in the resource: a DIB or a PNG stream.
    pub data: Vec<u8>,
    pub is_png: bool,
}

impl DeviceImage {
    /// Effective colour depth. Resource entries that do not carry a bit count
    /// fall back to the palette size, matching the original IconViewer.
    pub fn bits(&self) -> u32 {
        if self.bit_count != 0 {
            return self.bit_count;
        }
        if self.color_count != 0 {
            return 31 - self.color_count.leading_zeros();
        }
        0
    }

    pub fn colors(&self) -> u32 {
        if self.color_count != 0 {
            self.color_count
        } else if self.bit_count != 0 && self.bit_count < 16 {
            1u32 << self.bit_count.min(8)
        } else {
            0
        }
    }

    /// Width/height as shown in the list. Width 0 in an ICO directory means
    /// 256; PE group entries store the real size already.
    pub fn display_size(&self) -> (u32, u32) {
        let w = if self.width == 0 { 256 } else { self.width };
        let h = if self.height == 0 { 256 } else { self.height };
        (w, h)
    }
}

#[derive(Clone, Debug)]
pub struct IconItem {
    /// Numeric resource id, when the icon came from an unnamed resource.
    pub id: Option<u32>,
    /// Named resource, or the file stem for standalone .ico/.cur files.
    pub name: Option<String>,
    pub images: Vec<DeviceImage>,
    /// Index of the frame that best represents the icon at list size.
    pub best: usize,
}

impl IconItem {
    pub fn new(id: Option<u32>, name: Option<String>, images: Vec<DeviceImage>) -> Self {
        let best = choose_best_image(&images);
        Self {
            id,
            name,
            images,
            best,
        }
    }
}

#[derive(Clone, Debug)]
pub struct LoadedFile {
    pub name: String,
    pub stem: String,
    pub kind: FileKind,
    pub icons: Vec<IconItem>,
    pub error: Option<LoadError>,
    pub bytes: usize,
}

impl LoadedFile {
    pub fn failed(name: String, stem: String, error: LoadError, bytes: usize) -> Self {
        Self {
            name,
            stem,
            kind: FileKind::Pe,
            icons: Vec::new(),
            error: Some(error),
            bytes,
        }
    }
}

/// Pick the frame closest to 32x32, preferring deeper colour, then bigger
/// images. This mirrors `ChooseBestImage` in the Win32 build.
pub fn choose_best_image(images: &[DeviceImage]) -> usize {
    let mut best = 0usize;
    let mut best_key: Option<(i64, i64, i64)> = None;
    for (i, img) in images.iter().enumerate() {
        let w = if img.width == 0 { 32 } else { img.width } as i64;
        let h = if img.height == 0 { 32 } else { img.height } as i64;
        let dist = (w - 32).abs() + (h - 32).abs();
        let bits = img.bits() as i64;
        // Lower is better: distance first, then colour depth, then size.
        let key = (dist, -bits, -(w * h));
        if best_key.map_or(true, |k| key < k) {
            best_key = Some(key);
            best = i;
        }
    }
    best
}

pub fn path_stem(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    match base.rfind('.') {
        Some(pos) if pos > 0 => base[..pos].to_string(),
        _ => base.to_string(),
    }
}
