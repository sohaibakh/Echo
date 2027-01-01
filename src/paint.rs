//! Simple antialiased drawing for the icons and the floating pill.

pub type Rgb = [u8; 3];

pub const CREAM: Rgb = [0xff, 0xff, 0xeb];
pub const INK: Rgb = [0x1a, 0x1a, 0x1a];
pub const LAVENDER: Rgb = [0xf0, 0xd7, 0xff];
pub const FOREST: Rgb = [0x03, 0x4f, 0x46];
pub const EMBER: Rgb = [0xff, 0xa9, 0x46];
pub const FOG: Rgb = [0x8a, 0x8a, 0x80];

/// From `a` (t = 0) to `b` (t = 1).
pub fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t.clamp(0.0, 1.0)).round() as u8)
}

/// RGBA pixels with premultiplied alpha.
pub struct Canvas {
    pub width: usize,
    pub height: usize,
    pub px: Vec<[f32; 4]>,
}

impl Canvas {
    pub fn new(width: usize, height: usize) -> Canvas {
        Canvas { width, height, px: vec![[0.0; 4]; width * height] }
    }

    /// A box with fully rounded ends (a circle if it is square), by its centre and size.
    pub fn pill(&mut self, cx: f32, cy: f32, w: f32, h: f32, color: Rgb) {
        self.rounded(cx, cy, w, h, w.min(h) / 2.0, color);
    }

    /// A box with corners of radius `r`.
    pub fn rounded(&mut self, cx: f32, cy: f32, w: f32, h: f32, r: f32, color: Rgb) {
        let (x0, x1) = ((cx - w / 2.0 - 1.0).max(0.0) as usize, ((cx + w / 2.0 + 2.0) as usize).min(self.width));
        let (y0, y1) = ((cy - h / 2.0 - 1.0).max(0.0) as usize, ((cy + h / 2.0 + 2.0) as usize).min(self.height));
        for y in y0..y1 {
            for x in x0..x1 {
                let dx = ((x as f32 + 0.5 - cx).abs() - (w / 2.0 - r)).max(0.0);
                let dy = ((y as f32 + 0.5 - cy).abs() - (h / 2.0 - r)).max(0.0);
                let a = (r - dx.hypot(dy) + 0.5).clamp(0.0, 1.0);
                let p = &mut self.px[y * self.width + x];
                for (c, v) in p.iter_mut().zip([color[0], color[1], color[2], 255]) {
                    *c = v as f32 / 255.0 * a + *c * (1.0 - a);
                }
            }
        }
    }
}

pub const BADGE: u32 = 32;

/// The tray icon: a dot in a cream disc, readable on light and dark taskbars. RGBA, not premultiplied.
pub fn badge(dot: Rgb) -> Vec<u8> {
    let n = BADGE as f32;
    let mut c = Canvas::new(BADGE as usize, BADGE as usize);
    c.pill(n / 2.0, n / 2.0, n - 1.0, n - 1.0, INK);
    c.pill(n / 2.0, n / 2.0, n - 5.0, n - 5.0, CREAM);
    c.pill(n / 2.0, n / 2.0, n * 0.5, n * 0.5, dot);
    c.px.iter().flat_map(|&[r, g, b, a]| [r / a.max(1e-3), g / a.max(1e-3), b / a.max(1e-3), a].map(|v| (v * 255.0).round() as u8)).collect()
}
