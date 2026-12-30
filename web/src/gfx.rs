//! The handful of Allegro drawing calls the game used.

pub type Color = [u8; 4];

#[derive(Clone)]
pub struct Bitmap {
    pub w: i32,
    pub h: i32,
    pub px: Vec<Color>,
}

impl Bitmap {
    pub fn new(w: i32, h: i32) -> Self {
        Bitmap { w, h, px: vec![[0; 4]; (w * h) as usize] }
    }

    /// Format written by tools/convert.py.
    pub fn load(data: &[u8]) -> Self {
        let w = u16::from_le_bytes([data[0], data[1]]) as i32;
        let h = u16::from_le_bytes([data[2], data[3]]) as i32;
        let px = data[4..].chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]]).collect();
        Bitmap { w, h, px }
    }

    pub fn get(&self, x: i32, y: i32) -> Option<Color> {
        (x >= 0 && y >= 0 && x < self.w && y < self.h).then(|| self.px[(y * self.w + x) as usize])
    }

    pub fn set(&mut self, x: i32, y: i32, c: Color) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            self.px[(y * self.w + x) as usize] = c;
        }
    }

    pub fn clear(&mut self, c: Color) {
        self.px.fill(c);
    }

    /// Allegro's masked_blit: clips against both bitmaps, skips masked pixels.
    #[allow(clippy::too_many_arguments)]
    pub fn blit(&mut self, src: &Bitmap, mut sx: i32, mut sy: i32, mut dx: i32, mut dy: i32, mut w: i32, mut h: i32) {
        if sx < 0 {
            w += sx;
            dx -= sx;
            sx = 0;
        }
        if sy < 0 {
            h += sy;
            dy -= sy;
            sy = 0;
        }
        w = w.min(src.w - sx);
        h = h.min(src.h - sy);
        let (x0, y0) = ((-dx).max(0), (-dy).max(0));
        let (x1, y1) = (w.min(self.w - dx), h.min(self.h - dy));
        for y in y0..y1 {
            for x in x0..x1 {
                let c = src.px[((sy + y) * src.w + sx + x) as usize];
                if c[3] != 0 {
                    self.px[((dy + y) * self.w + dx + x) as usize] = c;
                }
            }
        }
    }

    pub fn sprite(&mut self, src: &Bitmap, x: i32, y: i32) {
        self.blit(src, 0, 0, x, y, src.w, src.h);
    }

    pub fn rect_fill(&mut self, x1: i32, y1: i32, x2: i32, y2: i32, c: Color) {
        for y in y1..=y2 {
            for x in x1..=x2 {
                self.set(x, y, c);
            }
        }
    }
}
