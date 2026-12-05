use iconviewer_wasm::load_file;

fn main() {
    for path in std::env::args().skip(1) {
        let data = match std::fs::read(&path) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("{path}: {e}");
                continue;
            }
        };
        let name = std::path::Path::new(&path)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .to_string();
        let f = load_file(&name, &data);
        println!(
            "== {name} ({} bytes) kind={:?} error={:?} icons={}",
            data.len(),
            f.kind,
            f.error,
            f.icons.len()
        );
        for (i, icon) in f.icons.iter().take(8).enumerate() {
            let label = icon
                .name
                .clone()
                .unwrap_or_else(|| format!("#{}", icon.id.unwrap_or(0)));
            print!("  [{i}] {label}:");
            for img in &icon.images {
                let (w, h) = img.display_size();
                print!(
                    " {}x{}/{}b{}{}",
                    w,
                    h,
                    img.bits(),
                    if img.is_png { "p" } else { "" },
                    if img.data.is_empty() { "!" } else { "" }
                );
            }
            println!();
        }
        if f.icons.len() > 8 {
            println!("  ... {} more", f.icons.len() - 8);
        }
    }
}
