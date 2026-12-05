//! End-to-end checks against the sample Windows binaries that ship with the
//! original project. These exercise PE resource walking, DIB/PNG decoding,
//! scaling, ICO assembly and the image encoders.

use iconviewer_wasm::{load_file, LoadError, Viewer};
use std::path::PathBuf;

fn samples_dir() -> PathBuf {
    std::env::var_os("ICONVIEWER_SAMPLES")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../请看/需要测试的文件"))
}

fn sample(name: &str) -> Option<Vec<u8>> {
    std::fs::read(samples_dir().join(name)).ok()
}

#[test]
fn parses_sample_binaries() {
    let cases: &[(&str, usize)] = &[
        ("explorer.exe", 23),
        ("notepad.exe", 4),
        ("regedit.exe", 7),
    ];
    for (name, expected) in cases {
        let Some(data) = sample(name) else {
            eprintln!("skipping {name}: sample directory not present");
            continue;
        };
        let file = load_file(name, &data);
        assert!(file.error.is_none(), "{name}: error {:?}", file.error);
        assert_eq!(file.icons.len(), *expected, "{name}: icon count");
        for icon in &file.icons {
            assert!(!icon.images.is_empty(), "{name}: icon without images");
            for img in &icon.images {
                assert!(img.width > 0 && img.height > 0, "{name}: zero size frame");
                assert!(!img.data.is_empty(), "{name}: empty frame");
            }
        }
    }
}

#[test]
fn muistub_files_report_no_icons() {
    for name in ["shell32.dll", "imageres.dll"] {
        let Some(data) = sample(name) else {
            continue;
        };
        let file = load_file(name, &data);
        // These Windows 11 files are MUI stubs: the icons live in the
        // matching .mui language resource.
        assert!(file.icons.is_empty(), "{name}");
        assert_eq!(file.error, Some(LoadError::MuiStub), "{name}");
    }
}

#[test]
fn decodes_previews_and_exports() {
    let Some(data) = sample("regedit.exe") else {
        eprintln!("skipping: sample directory not present");
        return;
    };
    let mut viewer = Viewer::default();
    viewer.add_file("regedit.exe", &data);
    let file = &viewer.files[0];
    assert!(file.error.is_none());

    let thumbs = viewer.thumbnails(0, 128);
    assert_eq!(thumbs.len(), file.icons.len() * 128 * 128 * 4);
    assert!(thumbs.iter().any(|&b| b != 0), "thumbnail buffer is empty");

    for (icon_index, icon) in file.icons.iter().enumerate() {
        let preview = viewer.preview(0, icon_index, icon.best);
        assert!(preview.len() >= 8, "preview {}", icon_index);
        let w = u32::from_le_bytes(preview[0..4].try_into().unwrap());
        let h = u32::from_le_bytes(preview[4..8].try_into().unwrap());
        assert!(w > 0 && h > 0, "preview size {}", icon_index);
        assert_eq!(preview.len(), 8 + (w * h * 4) as usize, "preview bytes");

        let ico = viewer.export_icon(0, icon_index);
        assert_eq!(&ico[0..4], &[0, 0, 1, 0], "ICO header");
        let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
        assert_eq!(count, icon.images.len(), "ICO frame count");
    }

    let png = viewer.export_image(0, 0, file.icons[0].best, 0, 0);
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"), "PNG signature");
    let bmp = viewer.export_image(0, 0, file.icons[0].best, 1, 0xFFFFFF);
    assert!(bmp.starts_with(b"BM"), "BMP signature");
    assert_eq!(
        u32::from_le_bytes(bmp[2..6].try_into().unwrap()) as usize,
        bmp.len(),
        "BMP file size field"
    );

    let zip = viewer.export_zip(Some(0), false);
    assert!(zip.starts_with(b"PK\x03\x04"), "ZIP signature");
    assert!(zip.windows(4).any(|w| w == b"PK\x05\x06"), "ZIP EOCD");
}

#[test]
fn loads_standalone_ico_roundtrip() {
    // Build a tiny 1x1 32bpp icon by hand, then parse it again.
    let mut dib = Vec::new();
    dib.extend_from_slice(&40u32.to_le_bytes()); // biSize
    dib.extend_from_slice(&1i32.to_le_bytes()); // width
    dib.extend_from_slice(&2i32.to_le_bytes()); // height x2 (icon)
    dib.extend_from_slice(&1u16.to_le_bytes()); // planes
    dib.extend_from_slice(&32u16.to_le_bytes()); // bpp
    dib.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    dib.extend_from_slice(&4u32.to_le_bytes()); // size image
    dib.extend_from_slice(&[0u8; 16]);
    dib.extend_from_slice(&[0x33, 0x22, 0x11, 0xFF]); // one BGRA pixel -> RGBA 11 22 33
    dib.extend_from_slice(&[0u8; 4]); // AND mask row

    let mut ico = vec![0u8, 0, 1, 0, 1, 0];
    ico.extend_from_slice(&[1, 1, 0, 0]);
    ico.extend_from_slice(&1u16.to_le_bytes());
    ico.extend_from_slice(&32u16.to_le_bytes());
    ico.extend_from_slice(&(dib.len() as u32).to_le_bytes());
    ico.extend_from_slice(&22u32.to_le_bytes());
    ico.extend_from_slice(&dib);

    let file = load_file("pixel.ico", &ico);
    assert!(file.error.is_none(), "{:?}", file.error);
    assert_eq!(file.icons.len(), 1);
    assert_eq!(file.icons[0].images.len(), 1);
    let img = &file.icons[0].images[0];
    assert_eq!((img.width, img.height), (1, 1));

    let mut viewer = Viewer::default();
    viewer.add_file("pixel.ico", &ico);
    let preview = viewer.preview(0, 0, 0);
    assert_eq!(preview.len(), 8 + 4);
    assert_eq!(&preview[8..], &[0x11, 0x22, 0x33, 0xFF]);
}
