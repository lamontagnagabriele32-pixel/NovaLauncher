use super::*;
use image::{Rgba, RgbaImage};
pub fn load(p: &Path) -> Result<RgbaImage> {
    ensure!(p.metadata()?.len() < 2 << 20, "PNG exceeds 2 MiB");
    let data = fs::read(p)?;
    ensure!(
        image::guess_format(&data)? == image::ImageFormat::Png,
        "Choose a PNG skin"
    );
    let decoder =
        image::ImageReader::with_format(std::io::Cursor::new(&data), image::ImageFormat::Png);
    ensure!(
        decoder.into_dimensions()? == (64, 64),
        "Choose a modern 64 × 64 PNG skin"
    );
    Ok(image::load_from_memory(&data)?.into_rgba8())
}
type Point = [f32; 3];
pub fn render(tex: &RgbaImage, yaw: f32, pitch: f32, zoom: f32, slim: bool) -> RgbaImage {
    let mut img = RgbaImage::new(360, 420);
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    let scale = 10.4 * zoom;
    let project = |[x, y, z]: Point| {
        let a = x * cy + z * sy;
        let b = z * cy - x * sy;
        [
            180. + scale * a,
            210. + scale * (y * cp - b * sp),
            y * sp + b * cp,
        ]
    };
    let arm = if slim { 3 } else { 4 };
    let ax = 4. + arm as f32 / 2.;
    let mut faces = Vec::new();
    for (x, y, w, h, d, u, v, uo, vo) in [
        (0., -12., 8, 8, 8, 0, 0, 32, 0),
        (0., -2., 8, 12, 4, 16, 16, 16, 32),
        (-ax, -2., arm, 12, 4, 40, 16, 40, 32),
        (ax, -2., arm, 12, 4, 32, 48, 48, 48),
        (-2., 10., 4, 12, 4, 0, 16, 0, 32),
        (2., 10., 4, 12, 4, 16, 48, 0, 48),
    ] {
        for outer in [false, true] {
            let (u, v) = if outer { (uo, vo) } else { (u, v) };
            let pad = if outer {
                if h == 8 { 0.5 } else { 0.25 }
            } else {
                0.
            };
            let a = w as f32 / 2. + pad;
            let b = h as f32 / 2. + pad;
            let c = d as f32 / 2. + pad;
            for (origin, right, down, tx, ty, tw, th, light) in [
                (
                    [-a, -b, c],
                    [2. * a, 0., 0.],
                    [0., 2. * b, 0.],
                    u + d,
                    v + d,
                    w,
                    h,
                    1.,
                ),
                (
                    [a, -b, -c],
                    [-2. * a, 0., 0.],
                    [0., 2. * b, 0.],
                    u + 2 * d + w,
                    v + d,
                    w,
                    h,
                    0.85,
                ),
                (
                    [-a, -b, -c],
                    [0., 0., 2. * c],
                    [0., 2. * b, 0.],
                    u,
                    v + d,
                    d,
                    h,
                    0.72,
                ),
                (
                    [a, -b, c],
                    [0., 0., -2. * c],
                    [0., 2. * b, 0.],
                    u + d + w,
                    v + d,
                    d,
                    h,
                    0.8,
                ),
                (
                    [-a, -b, -c],
                    [2. * a, 0., 0.],
                    [0., 0., 2. * c],
                    u + d,
                    v,
                    w,
                    d,
                    1.,
                ),
                (
                    [-a, b, c],
                    [2. * a, 0., 0.],
                    [0., 0., -2. * c],
                    u + d + w,
                    v,
                    w,
                    d,
                    0.6,
                ),
            ] {
                let p = |i: f32, j: f32| {
                    project(std::array::from_fn(|k| {
                        origin[k] + [x, y, 0.][k] + right[k] * i + down[k] * j
                    }))
                };
                let o = p(0., 0.);
                let r = p(1., 0.);
                let t = p(0., 1.);
                let (rx, ry, dx, dy) = (r[0] - o[0], r[1] - o[1], t[0] - o[0], t[1] - o[1]);
                let det = rx * dy - ry * dx;
                if det <= 0.01 {
                    continue;
                }
                faces.push((
                    p(0.5, 0.5)[2],
                    o,
                    rx,
                    ry,
                    dx,
                    dy,
                    det,
                    tx,
                    ty,
                    tw,
                    th,
                    light,
                ));
            }
        }
    }
    faces.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, o, rx, ry, dx, dy, det, tx, ty, tw, th, light) in faces {
        for j in ((o[1] + ry.min(0.) + dy.min(0.)) as u32)
            ..((o[1] + ry.max(0.) + dy.max(0.) + 1.) as u32).min(420)
        {
            for i in ((o[0] + rx.min(0.) + dx.min(0.)) as u32)
                ..((o[0] + rx.max(0.) + dx.max(0.) + 1.) as u32).min(360)
            {
                let x = i as f32 + 0.5 - o[0];
                let y = j as f32 + 0.5 - o[1];
                let a = (x * dy - y * dx) / det;
                let b = (y * rx - x * ry) / det;
                if (0.0..1.).contains(&a) && (0.0..1.).contains(&b) {
                    let [r, g, b, a] = tex
                        .get_pixel(tx + (a * tw as f32) as u32, ty + (b * th as f32) as u32)
                        .0;
                    use image::Pixel;
                    img.get_pixel_mut(i, j).blend(&Rgba([
                        (r as f32 * light) as u8,
                        (g as f32 * light) as u8,
                        (b as f32 * light) as u8,
                        a,
                    ]))
                }
            }
        }
    }
    img
}
#[test]
fn preview() -> Result<()> {
    let t = tempfile::tempdir()?;
    let p = t.path().join("skin.png");
    RgbaImage::new(64, 32).save(&p)?;
    assert!(load(&p).is_err());
    RgbaImage::from_pixel(64, 64, Rgba([255; 4])).save(&p)?;
    let tex = load(&p)?;
    assert_ne!(
        render(&tex, 0., 0., 1., false),
        render(&tex, 1., 0.2, 1., true)
    );
    Ok(())
}
