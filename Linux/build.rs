use std::{env, fs, path::PathBuf, process::Command};
include!("assets/mark.rs");
fn main() {
    println!("cargo:rerun-if-env-changed=CXX");
    let compiler=env::var_os("CXX").unwrap_or_else(||"g++".into());
    println!("cargo:rerun-if-changed=assets/mark.rs");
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
        {
            assert!(
                Command::new(&compiler)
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
    let stdcpp = Command::new(&compiler)
        .arg("-print-file-name=libstdc++.a")
        .output()
        .unwrap();
    let cpp = PathBuf::from(String::from_utf8(stdcpp.stdout).unwrap().trim());
    println!(
        "cargo:rustc-link-search=native={}",
        cpp.parent().unwrap().display()
    );
    println!("cargo:rustc-link-lib=static=stdc++");
}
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
