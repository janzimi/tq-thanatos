use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn should_skip_dir(name: &str, depth: usize) -> bool {
    let lower = name.to_ascii_lowercase();
    depth == 0 && lower.starts_with("backup")
}

fn should_skip_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".bak") || lower == "thumbs.db" || lower == "desktop.ini"
}

fn collect_files(root: &Path, dir: &Path, depth: usize, out: &mut Vec<(String, PathBuf)>) {
    println!("cargo:rerun-if-changed={}", dir.display());
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };

    for entry in entries.flatten() {
        let path = entry.path();
        let file_name = entry.file_name().to_string_lossy().to_string();
        if path.is_dir() {
            if should_skip_dir(&file_name, depth) {
                continue;
            }
            collect_files(root, &path, depth + 1, out);
        } else if path.is_file() {
            if should_skip_file(&file_name) {
                continue;
            }
            let Ok(rel) = path.strip_prefix(root) else {
                continue;
            };
            let rel_posix = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            println!("cargo:rerun-if-changed={}", path.display());
            out.push((rel_posix, path));
        }
    }
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let firewall_dir = manifest_dir.join("_Firewall");
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let dest_path = out_dir.join("firewall_assets.rs");

    println!("cargo:rerun-if-changed={}", firewall_dir.display());

    let mut items: Vec<(String, PathBuf)> = Vec::new();
    if firewall_dir.is_dir() {
        collect_files(&firewall_dir, &firewall_dir, 0, &mut items);
        items.sort_by(|a, b| a.0.cmp(&b.0));

        let has_player = items
            .iter()
            .any(|(rel, _)| rel.eq_ignore_ascii_case("Player.chr"));
        if !has_player {
            println!(
                "cargo:warning=В папке _Firewall не найден Player.chr — проверь структуру папки."
            );
        }
    } else {
        println!(
            "cargo:warning=Папка _Firewall не найдена — сборка без встроенного персонажа (при запуске можно положить _Firewall рядом с .exe)."
        );
    }

    let mut code = String::new();
    code.push_str("pub const EMBEDDED_FIREWALL_FILES: &[(&str, &[u8])] = &[\n");
    for (rel, abs) in &items {
        let abs_str = abs.to_string_lossy().to_string();
        code.push_str(&format!(
            "    ({:?}, include_bytes!({:?})),\n",
            rel, abs_str
        ));
    }
    code.push_str("];\n");

    fs::write(&dest_path, code).expect("Не удалось записать firewall_assets.rs");

    let assets_dir = manifest_dir.join("assets");
    println!("cargo:rerun-if-changed={}", assets_dir.display());

    let icon_rgba_path = assets_dir.join("icon_64.rgba");
    println!("cargo:rerun-if-changed={}", icon_rgba_path.display());
    let icon_code = if matches!(fs::metadata(&icon_rgba_path), Ok(m) if m.len() == 64 * 64 * 4) {
        let abs_str = icon_rgba_path.to_string_lossy().to_string();
        format!(
            "pub const APP_ICON_RGBA: &[u8] = include_bytes!({:?});\n",
            abs_str
        )
    } else {
        println!("cargo:warning=Файл assets/icon_64.rgba не найден — сборка без иконки окна.");
        "pub const APP_ICON_RGBA: &[u8] = &[];\n".to_string()
    };
    fs::write(out_dir.join("icon_assets.rs"), icon_code)
        .expect("Не удалось записать icon_assets.rs");

    #[cfg(windows)]
    {
        let icon_ico_path = assets_dir.join("icon.ico");
        println!("cargo:rerun-if-changed={}", icon_ico_path.display());
        if icon_ico_path.is_file() {
            let mut res = winresource::WindowsResource::new();
            res.set_icon(icon_ico_path.to_string_lossy().as_ref());
            if let Err(err) = res.compile() {
                println!("cargo:warning=Не удалось встроить иконку .exe: {}", err);
            }
        } else {
            println!("cargo:warning=Файл assets/icon.ico не найден — сборка без иконки .exe.");
        }
    }
}
