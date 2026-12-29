use std::{env, fs, path::PathBuf, process::Command};
include!("assets/mark.rs");
fn main() {
    println!("cargo:rerun-if-changed=assets/mark.rs");
    println!("cargo:rerun-if-changed=assets/app.rc");
    if env::var("CARGO_CFG_TARGET_OS").unwrap() != "windows" {
        return;
    }
    let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    wallpaper_masks(&dir);
    // MatterFlow meeting icon. Render locally without a network request.
    println!("cargo:rerun-if-changed=assets/ktalk.svg");
    let icon = resvg::usvg::Tree::from_data(include_bytes!("assets/ktalk.svg"), &Default::default()).unwrap();
    let mut pixels = resvg::tiny_skia::Pixmap::new(96, 96).unwrap();
    resvg::render(&icon, resvg::tiny_skia::Transform::from_scale(4.,4.), &mut pixels.as_mut());
    fs::write(dir.join("ktalk.rgba"), pixels.data()).unwrap();
    println!("cargo:rerun-if-changed=assets/spell");
    let lib = dir.join("libmfspell.a");
    let mut objects = vec![];
    for file in fs::read_dir("assets/spell/hunspell").unwrap().flatten() {
        let path = file.path();
        if path.extension().is_none_or(|x| x != "cxx") {
            continue;
        }
        let obj = dir.join(path.file_name().unwrap()).with_extension("o");
        if !obj.exists()
            || fs::metadata(&obj).unwrap().modified().unwrap()
                < fs::metadata(&path).unwrap().modified().unwrap()
            || fs::read_dir("assets/spell/hunspell")
                .unwrap()
                .flatten()
                .any(|f| {
                    f.path().extension().is_some_and(|x| x == "hxx" || x == "h")
                        && f.metadata().unwrap().modified().unwrap()
                            > fs::metadata(&obj).unwrap().modified().unwrap()
                })
        {
            assert!(
                Command::new("g++")
                    .args(["-std=c++17", "-DHUNSPELL_STATIC", "-O2", "-c"])
                    .arg(path)
                    .arg("-o")
                    .arg(&obj)
                    .status()
                    .unwrap()
                    .success()
            );
        }
        objects.push(obj);
    }
    objects.sort();
    assert!(
        Command::new("ar")
            .arg("rcs")
            .arg(lib)
            .args(objects)
            .status()
            .unwrap()
            .success()
    );
    println!("cargo:rustc-link-search=native={}", dir.display());
    println!("cargo:rustc-link-lib=static=mfspell");
    let stdcpp = Command::new("g++")
        .arg("-print-file-name=libstdc++.a")
        .output()
        .unwrap();
    let cpp = PathBuf::from(String::from_utf8(stdcpp.stdout).unwrap().trim());
    println!(
        "cargo:rustc-link-search=native={}",
        cpp.parent().unwrap().display()
    );
    println!("cargo:rustc-link-lib=static=stdc++");
    // The pinned sys crate already contains the SDK redistributable.
    use sha2::{Digest, Sha256};
    let cargo = env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env::var_os("USERPROFILE").unwrap()).join(".cargo"));
    let loader = fs::read_dir(cargo.join("registry/src"))
        .unwrap()
        .flatten()
        .filter_map(|e| {
            fs::read(
                e.path()
                    .join("webview2-com-sys-0.39.1/x64/WebView2Loader.dll"),
            )
            .ok()
        })
        .find(|b| {
            format!("{:X}", Sha256::digest(b))
                == "86545B66CDB0603BC26B626FB9AD610CB6E71F28D468F5EA66DF23B03DDA96D5"
        })
        .expect("Expected the pinned x64 WebView2 loader in the Cargo registry");
    fs::write(dir.join("WebView2Loader.dll"), loader).unwrap();
    let mut ico = vec![0, 0, 1, 0, 5, 0];
    let mut payload = Vec::new();
    for n in [16usize, 32, 48, 64, 128] {
        let mut bitmap = Vec::new();
        for v in [40, n as u32, 2 * n as u32, 0x200001, 0, 0, 0, 0, 0, 0] {
            bitmap.extend(v.to_le_bytes())
        }
        for row in rgba(n).chunks_exact(n * 4).rev() {
            for p in row.as_chunks::<4>().0 {
                bitmap.extend([p[2], p[1], p[0], p[3]])
            }
        }
        bitmap.resize(bitmap.len() + n.div_ceil(32) * 4 * n, 0);
        ico.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        ico.extend((bitmap.len() as u32).to_le_bytes());
        ico.extend((86 + payload.len() as u32).to_le_bytes());
        payload.extend(bitmap)
    }
    ico.extend(payload);
    fs::write(dir.join("app.ico"), ico).unwrap();
    let numeric = format!(
        "{},{},{},0",
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH")
    );
    let rc = fs::read_to_string("assets/app.rc")
        .unwrap()
        .replace("@VERSION_NUMBER@", &numeric)
        .replace("@VERSION_STRING@", env!("CARGO_PKG_VERSION"));
    fs::write(dir.join("app.rc"), rc).unwrap();
    let gnu = env::var("CARGO_CFG_TARGET_ENV").unwrap() == "gnu";
    let (exe, args, file) = if gnu {
        (
            "windres",
            vec!["app.rc", "-O", "coff", "-o", "icon.o"],
            "icon.o",
        )
    } else {
        ("rc.exe", vec!["/nologo", "/foapp.res", "app.rc"], "app.res")
    };
    match Command::new(exe).current_dir(&dir).args(args).status() {
        Ok(s) if s.success() => println!("cargo:rustc-link-arg-bins={}", dir.join(file).display()),
        _ => panic!("Resource compiler {exe} failed"),
    }
}

// Only packaged SVGs, all paths. No system fonts, remote resources or runtime SVG parser.
fn wallpaper_masks(out: &std::path::Path) {
    use resvg::{tiny_skia, usvg};
    for (i, name) in ["online", "space", "relief", "tech", "cats", "nature"]
        .iter()
        .enumerate()
    {
        let path = format!("assets/backgrounds/{name}.svg");
        println!("cargo:rerun-if-changed={path}");
        let svg =
            usvg::Tree::from_data(&fs::read(path).unwrap(), &usvg::Options::default()).unwrap();
        assert_eq!((svg.size().width(), svg.size().height()), (512., 512.));
        for size in [256u32, 640, 1280] {
            let mut pixels = tiny_skia::Pixmap::new(size, size).unwrap();
            let zoom = size as f32 / 512.;
            resvg::render(
                &svg,
                tiny_skia::Transform::from_scale(zoom, zoom),
                &mut pixels.as_mut(),
            );
            let alpha: Vec<_> = pixels.data().iter().skip(3).step_by(4).copied().collect();
            let mut enc = png::Encoder::new(
                fs::File::create(out.join(format!("mask-{i}-{size}.png"))).unwrap(),
                size,
                size,
            );
            enc.set_color(png::ColorType::Grayscale);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header()
                .unwrap()
                .write_image_data(&alpha)
                .unwrap();
        }
    }
}
