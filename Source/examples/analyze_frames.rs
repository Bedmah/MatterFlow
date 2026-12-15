//! Compare consecutive captures of the synthetic 1180 × 750 hover and scroll probes.
fn main() {
    for arg in std::env::args().skip(1) {
        let dir = std::path::Path::new(&arg);
        let frame = |index: usize| {
            image::open(dir.join(format!("frame-{index:04}.png")))
                .unwrap()
                .to_rgb8()
        };
        let initial = frame(8);
        let mut previous = initial.clone();
        let mut diffs = Vec::new();
        let mut drift = 0;
        for i in 9..40 {
            let current = frame(i);
            assert_eq!(current.dimensions(), initial.dimensions());
            let pixels = previous
                .pixels()
                .zip(current.pixels())
                .filter(|(a, b)| a != b)
                .count();
            diffs.push(pixels);
            if i % 2 == 0 && current != initial {
                drift += 1
            }
            previous = current;
        }
        diffs.sort_unstable();
        if std::env::var_os("FLOW_CHECK_HOVER").is_some() {
            assert!(
                drift == 0 && diffs[30] <= 4000 && diffs[15] > 0,
                "hover damaged pixels outside menu budget at 125%"
            );
        }
        let mut scroll = Vec::new();
        let mut outside = 0;
        previous = frame(90);
        for i in 91..106 {
            let current = frame(i);
            let mut changed = 0;
            for (x, y, px) in current.enumerate_pixels() {
                if px != previous.get_pixel(x, y) {
                    changed += 1;
                    if x < current.width() * 27 / 100 || y < current.height() / 8 {
                        outside += 1
                    }
                }
            }
            scroll.push(changed);
            previous = current;
        }
        let count = scroll.iter().filter(|x| **x > 0).count();
        println!(
            "{} {:?}, hover pixels min/median/max {}/{}/{}, returns changed {drift}/15, scroll distinct steps {count}/15, changes in fixed top/left {outside}",
            dir.file_name().unwrap().to_string_lossy(),
            initial.dimensions(),
            diffs[0],
            diffs[15],
            diffs[30]
        );
    }
}
