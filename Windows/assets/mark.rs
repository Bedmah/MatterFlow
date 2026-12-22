// Original two-stroke M. The same geometry is used in the title bar and in the UI.
pub fn rgba(size: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let mut sum = [0.; 4];
            for j in 0..4 {
                for i in 0..4 {
                    let px = ((x * 4 + i) as f32 + 0.5) * 16. / size as f32;
                    let py = ((y * 4 + j) as f32 + 0.5) * 16. / size as f32;
                    if ((px - 32.).abs() - 15.)
                        .max(0.)
                        .hypot(((py - 32.).abs() - 15.).max(0.))
                        > 17.
                    {
                        continue;
                    }
                    let mut c = [
                        60. + px * 0.25,
                        116. + (64. - py) * 0.95,
                        216. + (64. - py) * 0.51,
                    ];
                    let stroke = |a: f32, b: f32, dx: f32, dy: f32| {
                        let t =
                            (((px - a) * dx + (py - b) * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
                        (px - a - t * dx).hypot(py - b - t * dy) < 3.5
                    };
                    if stroke(32., 40., 12., -18.) || stroke(44., 22., 6., 20.) {
                        c = [165., 231., 255.]
                    }
                    if stroke(14., 42., 7., -20.) || stroke(21., 22., 11., 18.) {
                        c = [255., 255., 255.]
                    }
                    for k in 0..3 {
                        sum[k] += c[k]
                    }
                    sum[3] += 1.
                }
            }
            for v in sum.iter().take(3) {
                out.push((v / sum[3].max(1.)) as u8)
            }
            out.push((sum[3] * 255. / 16.) as u8)
        }
    }
    out
}
