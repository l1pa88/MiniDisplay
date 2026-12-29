//! Offline collection builder. Run tools/Build-Collection01.ps1.
use super::*;
use image::{Rgb, RgbImage};
const CPU: &str = "cpu.load_percent";
const GPU: &str = "gpu.load_percent";
const RAM: &str = "ram.load_percent";
const CT: &str = "cpu.temperature_c";
const GT: &str = "gpu.temperature_c";
const DISK: &str = "system_volume.used_percent";
const B: &str = "bahnschrift.ttf";
const M: &str = "consolab.ttf";
const I: &str = "impact.ttf";
fn font(f: &str) -> PathBuf {
    default_font().with_file_name(f)
}
fn rgb8(c: u32) -> Rgb<u8> {
    Rgb([(c >> 16) as u8, (c >> 8) as u8, c as u8])
}
fn mix(a: u32, b: u32, t: f32) -> u32 {
    let mut v = 0;
    for i in [0, 8, 16] {
        let ch = |c: u32| ((c >> i) & 255u32) as f32;
        v |= ((ch(a) + (ch(b) - ch(a)) * t.clamp(0., 1.)) as u32) << i
    }
    v
}
fn noise(x: i32, y: i32) -> f32 {
    let mut z = (x as u32).wrapping_mul(2654435761) ^ (y as u32).wrapping_mul(1597334677);
    z = (z ^ (z >> 16)).wrapping_mul(0x7feb352d);
    (z ^ (z >> 15)) as f32 / u32::MAX as f32
}
struct Art(RgbImage);
impl Art {
    fn new(f: impl Fn(f32, f32) -> u32) -> Self {
        Self(RgbImage::from_fn(960, 640, |x, y| {
            rgb8(f(x as f32 / 2., y as f32 / 2.))
        }))
    }
    fn box_(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        for j in (2 * y).max(0)..(2 * (y + h)).min(640) {
            for i in (2 * x).max(0)..(2 * (x + w)).min(960) {
                self.0.put_pixel(i as u32, j as u32, rgb8(c))
            }
        }
    }
    fn line(&mut self, x: i32, y: i32, a: i32, b: i32, c: u32) {
        let n = 2 * (a - x).abs().max((b - y).abs()).max(1);
        for i in 0..=n {
            let u = 2 * x + 2 * i * (a - x) / n;
            let v = 2 * y + 2 * i * (b - y) / n;
            for j in 0..2 {
                for k in 0..2 {
                    if (0..960).contains(&(u + j)) && (0..640).contains(&(v + k)) {
                        self.0.put_pixel((u + j) as u32, (v + k) as u32, rgb8(c))
                    }
                }
            }
        }
    }
    fn circle(&mut self, x: i32, y: i32, r: i32, c: u32) {
        for v in -r * 2..=2 * r {
            let w = (((2 * r).pow(2) - v * v) as f32).sqrt() as i32;
            for u in -w..=w {
                let (a, b) = (2 * x + u, 2 * y + v);
                if (0..960).contains(&a) && (0..640).contains(&b) {
                    self.0.put_pixel(a as u32, b as u32, rgb8(c))
                }
            }
        }
    }
    fn ring(&mut self, x: i32, y: i32, r: i32, c: u32) {
        for i in 0..720 {
            let a = i as f32 * std::f32::consts::PI / 360.;
            let b = a + 0.009;
            self.line(
                x + (r as f32 * a.sin()).round() as i32,
                y - (r as f32 * a.cos()).round() as i32,
                x + (r as f32 * b.sin()).round() as i32,
                y - (r as f32 * b.cos()).round() as i32,
                c,
            )
        }
    }
    fn ticks(&mut self, x: i32, y: i32, r: i32, start: f32, span: f32, n: i32, c: u32, hot: u32) {
        for j in 0..=n {
            let a = (start + span * j as f32 / n as f32).to_radians();
            let point = |d: i32| {
                (
                    x + (d as f32 * a.sin()).round() as i32,
                    y - (d as f32 * a.cos()).round() as i32,
                )
            };
            let (u, v) = point(r);
            let (a, b) = point(r - if j % 5 == 0 { 12 } else { 5 });
            self.line(u, v, a, b, if j * 5 >= n * 4 { hot } else { c })
        }
    }
    fn stars(&mut self, c: u32, n: i32) {
        for j in 1..n {
            let x = (noise(j, 3) * 480.) as i32;
            let y = (noise(j, 4) * 320.) as i32;
            if x < 345 && y > 20 && y < 147 {
                continue;
            }
            self.box_(x, y, 1, 1, mix(0x162039, c, noise(j, 9)));
            if j % 23 == 0 {
                self.line(x - 2, y, x + 2, y, c);
                self.line(x, y - 2, x, y + 2, c)
            }
        }
    }
}
struct Page {
    e: Editor,
    paint: Art,
}
impl Page {
    fn new(paint: Art) -> Self {
        let mut e = Editor::blank().unwrap();
        e.view.naming = None;
        Self { e, paint }
    }
    fn place(&mut self, x: i32, y: i32, align: i32) {
        let r = self.e.row_mut();
        let [_, _, w, h] = rect(r);
        let l = x - w * align / 2;
        assert!(
            l >= 0 && l + w <= 480 && y >= 0 && y + h <= 320,
            "{x} {y} {w} {h}"
        );
        set_rect(r, [l, y, w, h]);
    }
    fn text(&mut self, x: i32, y: i32, s: &str, f: &str, px: u16, c: u32, align: i32) {
        self.e.new_row(0x93).unwrap();
        self.e.row_mut()[17] = 255;
        self.e.apply_color(c);
        self.e.label(s, &font(f), px).unwrap();
        self.place(x, y, align)
    }
    fn num(&mut self, key: &str, x: i32, y: i32, w: i32, f: &str, px: u16, c: u32, align: i32) {
        self.e.add_metric(false, key).unwrap();
        self.e.number_font(&font(f), px).unwrap();
        self.e.apply_color(c);
        let r = self.e.row_mut();
        r[11] = align as u8;
        let h = rect(r)[3];
        set_rect(r, [x, y, w, h]);
        self.place(x, y, align)
    }
    fn clock(&mut self, x: i32, y: i32, f: &str, px: u16, c: u32, align: i32, date: bool) {
        self.e.widget(Tool::More, if date { 7 } else { 6 }).unwrap();
        self.e.clock_font(&font(f), px).unwrap();
        self.e.apply_color(c);
        self.place(x, y, align)
    }
    fn bar(&mut self, key: &str, b: [i32; 4], c: u32, track: u32) {
        self.e.add_metric(true, key).unwrap();
        self.e.apply_color(c);
        let r = self.e.row_mut();
        r[11] = 0;
        r[12..14].copy_from_slice(&packed(track));
        set_rect(r, b)
    }
    fn needle(&mut self, key: &str, x: i32, y: i32, radius: i32, angle: u16, c: u32) {
        self.e.plot(1, key).unwrap();
        self.e.apply_color(c);
        let r = self.e.row_mut();
        r[11] = 0;
        r[61] = 1;
        r[43..45].copy_from_slice(&(360 - angle).to_be_bytes());
        r[45..47].copy_from_slice(&angle.to_be_bytes());
        set_rect(r, [x - radius, y - radius, radius * 2, radius * 2])
    }
}
fn packed(c: u32) -> [u8; 2] {
    ((((c >> 19) << 11) | (((c >> 10) & 63) << 5) | ((c >> 3) & 31)) as u16).to_be_bytes()
}
fn terminal(alt: bool) -> Page {
    let (a, b, bg) = if alt {
        (0xffad39, 0xffe6a1, 0x170e06)
    } else {
        (0x4eff9a, 0xc3ffda, 0x04150f)
    };
    let dim = mix(bg, a, 0.37);
    let mut art = Art::new(|x, y| {
        mix(
            bg,
            a,
            0.065 * (1. - ((x - 240.) / 310.).powi(2) - ((y - 160.) / 210.).powi(2))
                + if y as i32 % 3 == 0 { 0.018 } else { 0. },
        )
    });
    art.box_(13, 12, 454, 33, a);
    for i in 0..=8 {
        art.line(21 + 33 * i, 115, 21 + 33 * i, 223, mix(bg, a, 0.19))
    }
    for j in 0..=4 {
        art.line(21, 115 + 27 * j, 285, 115 + 27 * j, mix(bg, a, 0.19))
    }
    for y in [237, 285] {
        art.line(16, y, 464, y, dim)
    }
    art.line(302, 59, 302, 223, dim);
    for i in 0..9 {
        art.box_(20 + i * 9, 21, if i % 3 == 0 { 6 } else { 3 }, 15, bg)
    }
    art.box_(447, 296, 14, 13, a);
    let mut p = Page::new(art);
    p.text(113, 21, "SYS.MON   /   TTY-01", M, 20, bg, 0);
    p.clock(457, 20, M, 21, bg, 2, false);
    p.text(20, 73, "> CPU LOAD", M, 23, a, 0);
    p.text(285, 68, "%", M, 32, a, 2);
    for (i, key, label) in [(0, GPU, "GPU"), (1, RAM, "RAM"), (2, DISK, "SSD")] {
        let y = 66 + 57 * i;
        p.text(321, y, label, M, 23, a, 0);
        p.text(458, y, "%", M, 23, a, 2);
        p.bar(key, [321, y + 27, 137, 8], a, mix(bg, a, 0.15));
        p.num(key, 437, y - 2, 66, M, 26, b, 2)
    }
    for (x, s) in [(20, "CPU"), (247, "GPU")] {
        p.text(x, 253, s, M, 22, a, 0);
        p.text(x + 193, 253, "°C", M, 22, a, 2)
    }
    p.text(18, 296, "$ watch --interval 10s", M, 16, a, 0);
    p.num(CPU, 254, 57, 100, M, 51, b, 2);
    p.num(CT, 182, 248, 82, M, 31, b, 2);
    p.num(GT, 409, 248, 82, M, 31, b, 2);
    p.e.plot(0, CPU).unwrap();
    p.e.apply_color(a);
    let r = p.e.row_mut();
    r[42] = if alt { 5 } else { 6 };
    r[50] = if alt { 8 } else { 12 };
    r[11] = 0;
    r[61] = 1;
    set_rect(r, [21, 115, 264, 108]);
    p
}
fn motors(alt: bool) -> Page {
    let (a, b) = if alt {
        (0x38ceff, 0xd3f72c)
    } else {
        (0xff4227, 0xffbe38)
    };
    let white = 0xf5f7fb;
    let mut art = Art::new(|x, y| {
        if x > 265. {
            if ((x as i32 + y as i32) / 4) % 2 == 0 {
                0x151920
            } else {
                0x11151c
            }
        } else {
            0x070b12
        }
    });
    art.circle(137, 166, 135, 0x212731);
    art.circle(137, 166, 132, 0x080c13);
    art.ring(137, 166, 121, 0x394251);
    art.ticks(137, 166, 118, -130., 260., 50, white, a);
    for i in 0..=100 {
        let t = (78. + i as f32 * 0.52).to_radians();
        art.circle(
            137 + (126. * t.sin()) as i32,
            166 - (126. * t.cos()) as i32,
            3,
            a,
        )
    }
    for i in 0..3 {
        for j in 0..8 {
            art.line(
                284 + i * 15 + j,
                38,
                295 + i * 15 + j,
                16,
                if i == 2 { white } else { a },
            )
        }
    }
    for j in [63, 133, 203, 274] {
        art.line(286, j, 464, j, 0x424957)
    }
    art.circle(137, 166, 10, a);
    art.circle(137, 166, 5, white);
    let mut p = Page::new(art);
    for i in 0..=5 {
        let t = (-130. + i as f32 * 52.).to_radians();
        p.text(
            137 + (90. * t.sin()) as i32,
            159 - (90. * t.cos()) as i32,
            &(20 * i).to_string(),
            B,
            16,
            white,
            1,
        )
    }
    p.text(136, 213, "GPU  /  %", B, 17, b, 1);
    p.text(460, 17, "APEX  GT", "arialbi.ttf", 23, white, 2);
    for (j, key, label, suffix) in [
        (0, GT, "GPU", "°C"),
        (1, CT, "CPU", "°C"),
        (2, CPU, "CPU", "%"),
    ] {
        let y = 76 + 70 * j;
        p.text(286, y + 11, label, B, 22, white, 0);
        p.text(463, y + 9, suffix, B, 21, b, 2);
        p.num(key, 432, y, 76, I, 42, white, 2)
    }
    p.text(286, 288, "TRACK", B, 16, a, 0);
    p.clock(463, 285, B, 23, white, 2, false);
    p.needle(GPU, 137, 166, 73, 130, a);
    p.num(GPU, 137, 233, 107, I, 52, white, 1);
    p
}
fn orbital(alt: bool) -> Page {
    let (a, b, sea, land) = if alt {
        (0xff9d64, 0xffddb4, 0x411329, 0xee6c3e)
    } else {
        (0x54d9ff, 0xd3f7ff, 0x062b60, 0x45c0ce)
    };
    let white = 0xeaf4ff;
    let mut art = Art::new(|x, y| {
        let (u, v) = ((x - 103.) / 100., (y - 147.) / 100.);
        let d = u.hypot(v);
        if d > 1. {
            return mix(
                0x040917,
                a,
                0.65 * (-(d - 1.) * 28.).exp() + 0.13 * (-(d - 1.) * 4.).exp(),
            );
        }
        let z = (1. - d * d).sqrt();
        let s = u.atan2(z);
        let t = v.asin();
        let mut terrain = 0.;
        for k in 0..6 {
            let m = 3.0 * 2f32.powi(k);
            let offset = if alt { 7. } else { 0. };
            let (xx, yy) = (
                (s + offset + 0.14 * (t * 7.).sin()) * m,
                (t + 0.09 * (s * 5.).cos()) * m,
            );
            let (ix, iy) = (xx.floor() as i32, yy.floor() as i32);
            let smooth = |v: f32| v * v * (3. - 2. * v);
            let (dx, dy) = (smooth(xx - xx.floor()), smooth(yy - yy.floor()));
            let sample = |j| noise(ix, j) * (1. - dx) + noise(ix + 1, j) * dx;
            terrain += (sample(iy) * (1. - dy) + sample(iy + 1) * dy - 0.46) * 2. * 0.6f32.powi(k);
        }
        let light = (0.45 * z - 0.60 * u - 0.56 * v).max(0.);
        let surface = mix(sea, land, (terrain - 0.15) * 4.);
        let clouds = ((terrain * 3. + t * 17. + (s * 5.).cos() * 3.).sin()
            + noise(x as i32, y as i32) * 0.45
            - 0.85)
            .max(0.);
        mix(
            mix(0x030919, mix(surface, white, clouds), light + 0.07),
            b,
            (1. - z).powi(5) * 0.8,
        )
    });
    for j in 0..310 {
        let x = (noise(j, 1) * 480.) as i32;
        let y = (noise(j, 2) * 320.) as i32;
        if (x < 232 || y > 250 && y < 270) && (x - 103).pow(2) + (y - 147).pow(2) > 11000 {
            art.box_(x, y, 1, 1, mix(0x122338, b, noise(j, 7)))
        }
    }
    for i in 0..1800 {
        let t = i as f32 * 0.00349;
        let (x, y) = (148. * t.cos(), 29. * t.sin());
        let (u, v) = (0.887 * x + 0.46 * y, -0.46 * x + 0.887 * y);
        if y > 0. || x.hypot(y) > 101. {
            art.box_(103 + u as i32, 147 + v as i32, 1, 1, mix(a, white, 0.4))
        }
    }
    art.circle(204, 107, 5, white);
    art.circle(204, 107, 3, a);
    art.line(12, 265, 468, 265, 0x3c5064);
    art.box_(241, 49, 222, 2, a);
    let mut p = Page::new(art);
    p.text(16, 16, "ORBITAL", B, 22, white, 0);
    p.text(241, 19, "TELEMETRY", B, 17, a, 0);
    p.clock(463, 15, B, 25, white, 2, false);
    for (i, key, s) in [(0, CPU, "CPU"), (1, GPU, "GPU"), (2, RAM, "RAM")] {
        let y = 66 + i * 66;
        p.text(242, y + 8, s, B, 21, b, 0);
        p.text(461, y + 8, "%", B, 24, a, 2);
        p.bar(key, [242, y + 40, 219, 6], a, 0x263344);
        p.num(key, 431, y - 2, 85, B, 41, white, 2)
    }
    for (x, k, label) in [
        (17, CT, "CPU"),
        (178, GT, "GPU"),
        (339, "system_disk.temperature_c", "SSD"),
    ] {
        p.text(x, 285, label, B, 19, a, 0);
        p.text(x + 123, 284, "°C", B, 18, b, 2);
        p.num(k, x + 99, 279, 55, B, 27, white, 2)
    }
    p
}
fn tokyo(alt: bool) -> Page {
    let (a, b, sun, sky) = if alt {
        (0x44fff5, 0xb5ff64, 0x1afbbe, 0x055e79)
    } else {
        (0xff4495, 0x5cf2ff, 0xff774d, 0x7d1f6c)
    };
    let white = 0xfff1ff;
    let mut art = Art::new(|x, y| {
        let d = (x - 339.).hypot(y - 100.);
        let mut v = mix(0x0c092a, sky, y / 145.);
        v = mix(v, a, 0.42 * (-(d - 70.).max(0.) / 24.).exp());
        if d < 79. && (y < 75. || y % 10. > 1. + (y - 75.) / 23.) {
            v = mix(0xffed96, sun, y / 103.);
            if y > 99. {
                v = mix(sun, a, (y - 99.) / 50.)
            }
        }
        v
    });
    for i in 0..76 {
        let x = (noise(i, 10) * 480.) as i32;
        let y = (noise(i, 12) * 130.) as i32;
        if (x - 339).pow(2) + (y - 100).pow(2) > 6900 {
            art.box_(x, y, 1, 1, white)
        }
    }
    for pass in 0..2 {
        for j in 0..32 {
            let x = j * 16 - 4 + pass * 5;
            let y = 175 - (noise(j, pass + 4) * if j < 12 { 49. } else { 109. }) as i32 + pass * 36;
            let y = if x < 208 { y.max(140) } else { y };
            let c = if pass == 0 {
                mix(0x1d1245, sky, 0.32)
            } else {
                0x0b0b26
            };
            art.box_(x, y, 17, 210 - y, c);
            art.box_(x, y, 1, 210 - y, sky);
            if j % 4 == 0 {
                art.box_(x + 6, y - 15, 1, 15, c);
                art.box_(x + 6, y - 16, 2, 2, a)
            }
            for i in 0..3 {
                for k in 0..19 {
                    if noise(x + i, k + pass) > 0.62 {
                        art.box_(
                            x + 3 + i * 4,
                            y + 4 + k * 5,
                            2,
                            2,
                            if k % 4 == 0 { b } else { a },
                        )
                    }
                }
            }
        }
    }
    for i in 0..4 {
        art.line(252 + i * 2, 134, 268, 37, 0x130824);
        art.line(284 - i * 2, 134, 268, 37, 0x130824)
    }
    art.box_(267, 12, 2, 70, a);
    art.box_(258, 60, 21, 5, 0x190b32);
    art.box_(256, 61, 24, 2, b);
    art.box_(254, 89, 29, 4, a);
    art.box_(0, 198, 480, 122, 0x08091d);
    for i in -12..=12 {
        art.line(240 + i * 19, 199, 240 + i * 72, 319, 0x2a2049)
    }
    for j in [201, 207, 218, 237, 270, 315] {
        art.line(0, j, 479, j, 0x2a2049)
    }
    art.box_(0, 198, 480, 2, a);
    for i in 0..3 {
        art.box_(18 + 155 * i, 221, 135, 80, 0x110e28);
        art.box_(18 + 155 * i, 221, 3, 80, if i == 1 { a } else { b })
    }
    let mut p = Page::new(art);
    p.text(15, 18, "NEO TOKYO", "arialbi.ttf", 27, white, 0);
    p.text(16, 49, "東 京   /   2 0 7 7", "msgothic.ttc", 16, b, 0);
    p.clock(14, 79, I, 65, white, 0, false);
    for (i, key, s) in [(0, CPU, "CPU"), (1, GPU, "GPU"), (2, RAM, "RAM")] {
        let x = 32 + 155 * i;
        let ink = if i == 1 { a } else { b };
        p.text(x, 231, s, B, 18, ink, 0);
        p.text(x + 105, 259, "%", B, 24, ink, 2);
        p.num(key, x + 77, 251, 73, I, 41, white, 2);
        p.bar(key, [x, 290, 105, 4], ink, 0x33244b)
    }
    p
}
fn studio(alt: bool) -> Page {
    let (face, ink, needle, lamp) = if alt {
        (0x142536, 0xc0eaff, 0x4effe7, 0x3cefea)
    } else {
        (0xffdc93, 0x382415, 0xfb3019, 0xffb032)
    };
    let w = 0xe4e2dc;
    let mut art = Art::new(|x, y| {
        mix(
            0x101114,
            0x434448,
            0.13 * noise(x as i32, y as i32) + 0.4 * (1. - y / 275.),
        )
    });
    for x in [15, 465] {
        for y in [14, 306] {
            art.circle(x, y, 5, 0x080a0c);
            art.circle(x, y, 4, 0x656666);
            art.line(x - 2, y + 2, x + 2, y - 2, 0x151619)
        }
    }
    for x in [123, 357] {
        art.box_(x - 112, 41, 224, 145, 0x555459);
        art.box_(x - 112, 40, 224, 145, 0x030405);
        art.box_(x - 107, 46, 214, 133, face);
        for i in 0..=210 {
            let t = (-65. + i as f32 * 130. / 210.).to_radians();
            art.circle(
                x + (102. * t.sin()) as i32,
                168 - (102. * t.cos()) as i32,
                1,
                if i >= 165 { needle } else { ink },
            )
        }
        art.ticks(x, 168, 101, -65., 130., 40, ink, needle);
        art.circle(x, 168, 9, ink);
    }
    for z in [123, 357] {
        for j in 0..7 {
            for x in [z - 99, z + 38] {
                art.box_(x + 10 * j, 198, 6, 2, 0x838388)
            }
        }
    }
    art.circle(420, 285, 7, 0x07080a);
    art.circle(420, 285, 5, lamp);
    for x in 0..18 {
        art.box_(158 + x * 9, 281, 5, 12, 0x08090a)
    }
    let mut p = Page::new(art);
    p.text(240, 11, "S T U D I O     /     D U A L    V U", B, 20, w, 1);
    for (x, s, key, temp) in [(123, "CPU", CPU, CT), (357, "GPU", GPU, GT)] {
        for i in 0..=4 {
            let t = (-65. + 32.5 * i as f32).to_radians();
            p.text(
                x + (82. * t.sin()) as i32,
                162 - (82. * t.cos()) as i32,
                &(25 * i).to_string(),
                B,
                14,
                ink,
                1,
            )
        }
        p.text(x, 190, s, B, 18, w, 1);

        p.text(x - 38, 230, "%", B, 22, lamp, 0);
        p.text(x + 76, 230, "°C", B, 22, lamp, 0);
        p.num(key, x - 46, 218, 65, B, 38, w, 2);
        p.num(temp, x + 69, 218, 68, B, 38, w, 2)
    }
    p.needle(CPU, 123, 168, 71, 65, needle);
    p.needle(GPU, 357, 168, 71, 65, needle);
    p.text(34, 279, "VOL", B, 17, w, 0);
    p.text(330, 278, "MONITOR", B, 16, w, 0);
    p.num("audio.volume_percent", 135, 274, 58, M, 24, lamp, 2);
    // Compile the meter as a segmented sprite with an independent hardware tag.
    p.e.plot(3, "audio.volume_percent").unwrap();
    p.e.apply_color(lamp);
    let r = p.e.row_mut();
    r[11] = 0;
    r[12..14].copy_from_slice(&packed(mix(0x101214, lamp, 0.28)));
    r[47] = 20;
    set_rect(r, [158, 279, 158, 16]);
    p
}
fn midnight(alt: bool) -> Page {
    let (a, b, base) = if alt {
        (0xff987a, 0xf6d0be, 0x190e20)
    } else {
        (0xb9afff, 0xdadcff, 0x0c1026)
    };
    let mut art = Art::new(|_, y| mix(0x02030a, base, y / 170.));
    art.stars(b, 140);
    for j in 0..4 {
        for i in 0..480 {
            let x = i as f32;
            let y = (159.
                + 15. * j as f32
                + 21. * (x / 76. + j as f32 * 2.).sin()
                + 10. * (x / 31. + j as f32 * 3.).cos()
                + 4. * (x / 12.).sin()
                + noise(i / 3, j) * 2.) as i32;
            art.box_(
                i,
                y,
                1,
                320 - y,
                mix(base, a, [0.39, 0.22, 0.09, 0.][j as usize]),
            );
        }
    }
    art.box_(0, 240, 480, 80, 0x04050d);
    for x in [160, 320] {
        art.box_(x, 254, 1, 52, 0x343243)
    }
    art.circle(404, 64, 26, a);
    art.circle(415, 55, 26, mix(0x02030a, base, 0.32));
    let mut p = Page::new(art);
    p.clock(23, 32, "segoeuil.ttf", 109, b, 0, false);
    p.clock(29, 125, "segoeui.ttf", 19, a, 0, true);
    for (i, s, k) in [(0, "CPU", CT), (1, "GPU", GT), (2, "RAM", RAM)] {
        let x = 80 + 160 * i;
        p.text(x, 250, s, B, 16, a, 1);
        p.text(x + 27, 276, if i == 2 { "%" } else { "°C" }, B, 21, a, 0);
        p.num(k, x + 21, 271, 80, B, 39, b, 2)
    }
    p
}

#[test]
#[ignore = "Generates the complete collection on disk"]
fn collection_one() -> Result<()> {
    let out = std::env::var_os("MD_COLLECTION")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../build/Collection01"));
    fs::create_dir_all(out.join("Themes"))?;
    fs::create_dir_all(out.join("Projects"))?;
    build_set(
        &out,
        &[
            (terminal, "Terminal", ["Phosphor", "Amber"]),
            (motors, "Motorsport", ["Corsa", "Nitro"]),
            (orbital, "Orbital", ["Pacific", "Mars"]),
            (tokyo, "Neo Tokyo", ["Sakura", "Jade"]),
            (studio, "Studio", ["Vintage", "Ice"]),
            (midnight, "Midnight", ["Iris", "Ember"]),
        ],
    )
}
fn build_set(out: &Path, sets: &[(fn(bool) -> Page, &str, [&str; 2])]) -> Result<()> {
    let pages = sets.iter().flat_map(|(factory, title, variants)| {
        variants
            .iter()
            .enumerate()
            .map(move |(i, palette)| (format!("{title} - {palette}"), factory(i == 1)))
    });
    publish(out, 2, sets.len(), pages)
}

fn publish(
    out: &Path,
    cols: usize,
    rows: usize,
    pages: impl Iterator<Item = (String, Page)>,
) -> Result<()> {
    let mut boards = [0, 1, 2].map(|_| {
        RgbImage::from_pixel(
            16 + 496 * cols as u32,
            16 + 336 * rows as u32,
            rgb8(0x15181e),
        )
    });
    for (index, (name, Page { mut e, paint })) in pages.enumerate() {
        let (i, j) = (index % cols, index / cols);
        println!("Building {name}");
        let path = out.join(format!("art-{}.png", std::process::id()));
        image::imageops::resize(&paint.0, 480, 320, image::imageops::FilterType::Lanczos3)
            .save(&path)?;
        e.background(&path)?;
        fs::remove_file(path)?;
        e.name = name.clone();
        let b = e.build_device()?;
        ensure!(b.risk().is_none(), "{name} {}", b.available());
        let scene = render(&b.bytes, &b.mapping, None, &["sample", "max", "zero"])?;
        for msg in &scene.warnings {
            if msg.contains("clipped")
                || msg.contains("width ")
                || msg.contains("missing")
                || msg.contains("outside")
                || msg.contains("unknown")
            {
                anyhow::bail!("{name}: {msg}")
            }
        }
        for (board, s) in boards.iter_mut().zip(scene.screens) {
            image::imageops::replace(
                board,
                &RgbImage::from_raw(480, 320, s.0).unwrap(),
                16 + i as i64 * 496,
                16 + j as i64 * 336,
            );
        }
        let file = out.join("Projects").join(format!("{name}.mdtheme"));
        e.export_project(&file)?;
        ensure!(
            Editor::import_project(&file)?.build_device()?.bytes == b.bytes,
            "export {name}"
        );
        let staging = out.join(format!("stage-{}-{j}-{i}", std::process::id()));
        fs::create_dir_all(staging.join("Themes"))?;
        let saved = e.save_copy(&staging)?;
        let folder = out.join("Themes").join(&name);
        let stage = staging.join("Themes").join(&saved);
        fs::create_dir_all(&folder)?;
        for f in fs::read_dir(&stage)? {
            let f = f?;
            fs::copy(f.path(), folder.join(f.file_name()))?;
            fs::remove_file(f.path())?;
        }
        fs::remove_dir(&stage)?;
        fs::remove_dir(staging.join("Themes"))?;
        fs::remove_dir(staging)?;

        ensure!(
            Editor::open(&out, &name)?.build_device()?.bytes == b.bytes,
            "reopen {name}"
        );
        println!("{name}: {} rows", b.records);
    }
    for (img, name) in boards.iter().zip(["Collection", "Max", "Zero"]) {
        img.save(out.join(format!("{name}.png")))?
    }
    Ok(())
}
