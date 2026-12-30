use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    assert_eq!(env::var("CARGO_CFG_TARGET_OS").unwrap(), "macos");
    println!("cargo:rerun-if-changed=Info.plist");
    let out = Command::new("/usr/bin/plutil")
        .args([
            "-extract",
            "CFBundleShortVersionString",
            "raw",
            "Info.plist",
        ])
        .output()
        .expect("read macOS bundle version");
    assert!(out.status.success(), "missing bundle version");
    let version = String::from_utf8(out.stdout).unwrap();
    assert_eq!(
        version.trim(),
        env!("CARGO_PKG_VERSION"),
        "Cargo.toml and Info.plist must agree"
    );
    println!("cargo:rustc-env=MF_VERSION={}", version.trim());
    mac_build();
}
// The optional artwork ships only inside the application, outside the MIT sources.
fn mac_yadro(out: &std::path::Path) {
    use sha2::{Digest, Sha256};
    let path = "private/yadro.a8";
    println!("cargo:rerun-if-changed={path}");
    let dest = out.join("yadro.png");
    let alpha = match fs::read(path) {
        Ok(v) => v,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            fs::write(dest, []).unwrap();
            return;
        }
        Err(e) => panic!("YADRO mask: {e}"),
    };
    assert_eq!(alpha.len(), 1536 * 1024);
    assert_eq!(
        format!("{:x}", Sha256::digest(&alpha)),
        "97835ff5707198bacf04493692c65c3482e5355d8e88f4bca678f812939f9d0d"
    );
    let mut enc = png::Encoder::new(fs::File::create(dest).unwrap(), 1536, 1024);
    enc.set_color(png::ColorType::Grayscale);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()
        .unwrap()
        .write_image_data(&alpha)
        .unwrap();
}

fn mac_build() {
    let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    // MatterFlow meeting icon. Render locally without a network request.
    println!("cargo:rerun-if-changed=assets/ktalk.svg");
    let icon = resvg::usvg::Tree::from_data(include_bytes!("assets/ktalk.svg"), &Default::default()).unwrap();
    let mut pixels = resvg::tiny_skia::Pixmap::new(96, 96).unwrap();
    resvg::render(&icon, resvg::tiny_skia::Transform::from_scale(4.,4.), &mut pixels.as_mut());
    fs::write(dir.join("ktalk.rgba"), pixels.data()).unwrap();
    mac_yadro(&PathBuf::from(env::var_os("OUT_DIR").unwrap()));
    wallpaper_masks(&PathBuf::from(env::var_os("OUT_DIR").unwrap()));
    println!("cargo:rerun-if-changed=assets/spell");
    let mut cpp = cc::Build::new();
    cpp.cpp(true)
        .std("c++17")
        .define("HUNSPELL_STATIC", None)
        .warnings(false);
    for f in fs::read_dir("assets/spell/hunspell").unwrap().flatten() {
        if f.path().extension().is_some_and(|s| s == "cxx") {
            cpp.file(f.path());
        }
    }
    cpp.compile("mfspell");
    println!("cargo:rerun-if-changed=native.m");
    cc::Build::new()
        .file("native.m")
        .flag("-fobjc-arc")
        .flag("-Wno-deprecated-declarations")
        .compile("platform");
    for lib in [
        "Cocoa",
        "CoreImage",
        "CoreGraphics",
        "WebKit",
        "AVFoundation",
        "CoreMedia",
        "CoreVideo",
        "QuartzCore",
        "UserNotifications",
        "ApplicationServices",
        "ServiceManagement",
        "UniformTypeIdentifiers",
    ] {
        println!("cargo:rustc-link-lib=framework={lib}");
    }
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
