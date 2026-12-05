//! Tiny hand-rolled JSON writer for the metadata payload. Keeping this local
//! avoids a serde dependency (and ~100 KB of wasm).

use crate::Viewer;

fn esc(s: &str, out: &mut String) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

pub fn files_json(viewer: &Viewer) -> String {
    let mut s = String::with_capacity(8192);
    s.push_str("{\"files\":[");
    for (fi, f) in viewer.files.iter().enumerate() {
        if fi > 0 {
            s.push(',');
        }
        s.push_str("{\"name\":");
        esc(&f.name, &mut s);
        s.push_str(",\"stem\":");
        esc(&f.stem, &mut s);
        s.push_str(",\"kind\":\"");
        s.push_str(f.kind.as_str());
        s.push_str("\",\"size\":");
        s.push_str(&f.bytes.to_string());
        s.push_str(",\"error\":");
        match f.error {
            Some(e) => {
                s.push('"');
                s.push_str(e.as_str());
                s.push('"');
            }
            None => s.push_str("null"),
        }
        s.push_str(",\"icons\":[");
        for (ii, icon) in f.icons.iter().enumerate() {
            if ii > 0 {
                s.push(',');
            }
            s.push_str("{\"id\":");
            match icon.id {
                Some(id) => s.push_str(&id.to_string()),
                None => s.push_str("null"),
            }
            s.push_str(",\"name\":");
            match &icon.name {
                Some(n) => esc(n, &mut s),
                None => s.push_str("null"),
            }
            s.push_str(",\"best\":");
            s.push_str(&icon.best.to_string());
            s.push_str(",\"images\":[");
            for (mi, img) in icon.images.iter().enumerate() {
                if mi > 0 {
                    s.push(',');
                }
                let (w, h) = img.display_size();
                s.push_str(&format!(
                    "{{\"w\":{w},\"h\":{h},\"bits\":{},\"colors\":{},\"png\":{},\"size\":{}}}",
                    img.bits(),
                    img.colors(),
                    img.is_png,
                    img.data.len()
                ));
            }
            s.push_str("]}");
        }
        s.push_str("]}");
    }
    let total_icons: usize = viewer.files.iter().map(|f| f.icons.len()).sum();
    let total_images: usize = viewer
        .files
        .iter()
        .flat_map(|f| f.icons.iter())
        .map(|i| i.images.len())
        .sum();
    s.push_str("],\"totalIcons\":");
    s.push_str(&total_icons.to_string());
    s.push_str(",\"totalImages\":");
    s.push_str(&total_images.to_string());
    s.push('}');
    s
}
