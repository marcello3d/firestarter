//! partypack's Sprite (.nws files) and SpriteAnimator.

use crate::gfx::Bitmap;

/// Animator ticks per second.
const FPRS: u32 = 100;

struct Frame {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    hot_x: i32,
    hot_y: i32,
}

struct Sequence {
    fps: u32,
    frames: Vec<Frame>,
}

pub struct Sprite {
    image: Bitmap,
    sequences: Vec<Sequence>,
}

struct Reader<'a>(&'a [u8], usize);

impl Reader<'_> {
    fn u8(&mut self) -> u8 {
        self.1 += 1;
        self.0[self.1 - 1]
    }
    fn i16(&mut self) -> i32 {
        let lo = self.u8();
        i16::from_le_bytes([lo, self.u8()]) as i32
    }
}

impl Sprite {
    pub fn load(data: &[u8]) -> Self {
        let mut r = Reader(data, 0);
        assert_eq!(r.i16(), 0x1339, "not a sprite file");
        assert_eq!(r.u8(), 2, "unknown sprite version");
        let flags = r.i16() | (r.i16() << 16);
        assert_eq!(flags & 3, 3, "only true colour sprites ship with the game");
        let (w, h) = (r.i16(), r.i16());
        let mut image = Bitmap::new(w, h);
        for p in image.px.iter_mut() {
            let (red, green, blue) = (r.u8() >> 3, r.u8() >> 2, r.u8() >> 3);
            let masked = (red, green, blue) == (31, 0, 31);
            *p = [
                (red << 3) | (red >> 2),
                (green << 2) | (green >> 4),
                (blue << 3) | (blue >> 2),
                if masked { 0 } else { 255 },
            ];
        }
        let sequences = (0..r.i16())
            .map(|_| {
                let fps = r.u8() as u32;
                let frames = (0..r.i16())
                    .map(|_| {
                        let (x, y, w, h) = (r.i16(), r.i16(), r.i16(), r.i16());
                        for _ in 0..4 {
                            r.i16(); // bounding box, unused by this game
                        }
                        Frame { x, y, w, h, hot_x: r.i16(), hot_y: r.i16() }
                    })
                    .collect();
                Sequence { fps, frames }
            })
            .collect();
        Sprite { image, sequences }
    }
}

#[derive(Clone)]
pub struct Animator {
    seq: usize,
    timer: u32,
    mirror: bool,
    playing: bool,
}

impl Animator {
    pub fn new() -> Self {
        Animator { seq: 0, timer: 0, mirror: false, playing: true }
    }

    pub fn set_mirror(&mut self, mirror: bool) {
        self.mirror = mirror;
    }

    pub fn stop(&mut self) {
        self.playing = false;
    }

    pub fn transition(&mut self, sprite: &Sprite, seq: usize) {
        if seq < sprite.sequences.len() {
            self.seq = seq;
            self.playing = true;
        }
    }

    pub fn update(&mut self, sprite: &Sprite) {
        if !self.playing {
            return;
        }
        let s = &sprite.sequences[self.seq];
        self.timer += 1;
        if self.timer * s.fps >= s.frames.len() as u32 * FPRS {
            self.timer = 0;
        }
    }

    pub fn draw(&self, sprite: &Sprite, target: &mut Bitmap, x: i32, y: i32) {
        let s = &sprite.sequences[self.seq];
        // Changing sequence keeps the timer, so it can point past the new one.
        let f = &s.frames[((self.timer * s.fps / FPRS) as usize).min(s.frames.len() - 1)];
        let left = if self.mirror { x - (f.w - f.hot_x) } else { x - f.hot_x };
        let top = y - f.hot_y;
        for yy in 0..f.h {
            for xx in 0..f.w {
                let sx = if self.mirror { f.w - 1 - xx } else { xx };
                match sprite.image.get(f.x + sx, f.y + yy) {
                    Some(c) if c[3] != 0 => target.set(left + xx, top + yy, c),
                    _ => {}
                }
            }
        }
    }
}
