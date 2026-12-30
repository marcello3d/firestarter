//! A line by line translation of MainGame.cpp and the parts of FireStarter.cpp
//! that drive it.

use crate::gfx::{Bitmap, Color};
use crate::sprite::{Animator, Sprite};

pub const UP: u32 = 1;
pub const DOWN: u32 = 2;
pub const LEFT: u32 = 4;
pub const RIGHT: u32 = 8;
pub const A: u32 = 16;
pub const START: u32 = 32;
pub const SELECT: u32 = 64;
pub const TITLE: u32 = 128; // F2
pub const ASSIST: u32 = 256; // steering by touch: slide along walls

pub const SOUND_SIREN: u32 = 1;
pub const SOUND_FIRE: u32 = 2;
pub const MUSIC_SWITCH: u32 = 4;

pub const WIDTH: i32 = 200;
pub const HEIGHT: i32 = 300;

const BUILDING_COUNT: i32 = 6;
const CITY_W: i32 = 50;
const CITY_H: i32 = 100;

const COLORS: [(u8, u8, u8); 6] = [
    (0, 0, 0),
    (0x34, 0x48, 0x2B),
    (0x41, 0x78, 0x49),
    (0x4C, 0x9D, 0x5C),
    (0x5B, 0xBD, 0x63),
    (0x66, 0xD5, 0x68),
];

/// makecol() in a 16 bit mode.
fn color(i: usize) -> Color {
    let (r, g, b) = COLORS[i];
    let (r, g, b) = (r >> 3, g >> 2, b >> 3);
    [(r << 3) | (r >> 2), (g << 2) | (g >> 4), (b << 3) | (b >> 2), 255]
}

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Rng((seed as u64) << 1 | 1)
    }
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as u32
    }
    fn below(&mut self, n: i32) -> i32 {
        (self.next() % n as u32) as i32
    }
    fn range(&mut self, min: f32, max: f32) -> f32 {
        min + (self.next() as f32 / u32::MAX as f32) * (max - min)
    }
}

struct Assets {
    console: Bitmap,
    tiles: Bitmap,
    mask: Bitmap,
    playerptr: Bitmap,
    police: Bitmap,
    policeptr: Bitmap,
    firetruck: Bitmap,
    fireptr: Bitmap,
    heart: Bitmap,
    credits: Bitmap,
    gameover: Bitmap,
    title: Bitmap,
    buildings: Vec<Bitmap>,
    overlays: Vec<Bitmap>,
    pausescreen: Bitmap,
    player_sprite: Sprite,
    fire_sprite: Sprite,
    digits: Vec<(i32, i32, Vec<u8>)>,
}

macro_rules! img {
    ($name:literal) => {
        Bitmap::load(include_bytes!(concat!("../assets/", $name, ".img")))
    };
}

/// Every other pixel replaced, checkerboard fashion.
fn dither(bitmap: &mut Bitmap, with: Color) {
    for y in 0..bitmap.h {
        for x in 0..bitmap.w {
            if (x & 1) ^ (y & 1) != 0 {
                bitmap.set(x, y, with);
            }
        }
    }
}

impl Assets {
    fn load() -> Self {
        let buildings = vec![
            img!("rubble"),
            img!("construction0"),
            img!("building0"),
            img!("building1"),
            img!("building2"),
            img!("building3"),
        ];
        let mut overlays = buildings.clone();
        overlays.iter_mut().for_each(|b| dither(b, [0; 4]));
        let mut pausescreen = Bitmap::new(WIDTH, HEIGHT);
        dither(&mut pausescreen, color(4));

        let mut font: &[u8] = include_bytes!("../assets/score.font");
        let mut digits = Vec::new();
        while !font.is_empty() {
            let (w, h) = (font[0] as i32, font[1] as i32);
            let n = (w * h) as usize;
            digits.push((w, h, font[2..2 + n].to_vec()));
            font = &font[2 + n..];
        }

        Assets {
            console: img!("interface"),
            tiles: img!("roads"),
            mask: img!("mask"),
            playerptr: img!("playerptr"),
            police: img!("police"),
            policeptr: img!("policeptr"),
            firetruck: img!("firetruck"),
            fireptr: img!("firetruckptr"),
            heart: img!("heart"),
            credits: img!("credits"),
            gameover: img!("gameover"),
            title: img!("title"),
            buildings,
            overlays,
            pausescreen,
            player_sprite: Sprite::load(include_bytes!("../assets/player.nws")),
            fire_sprite: Sprite::load(include_bytes!("../assets/fire.nws")),
            digits,
        }
    }

    /// Screen position to map cell, using the diamond shaped mask.
    fn cell_at(&self, x: f32, y: f32) -> (i32, i32) {
        let (x, y) = (x as i32, y as i32);
        let mut mx = x / 40;
        let mut my = (y / 20) * 2;
        // Allegro's getpixel returns -1 (white) off the bitmap.
        let c = self.mask.get(x % 40, y % 20).unwrap_or([255; 4]);
        if c[0] > 128 {
            my += 1;
        }
        if c[1] > 128 {
            my -= 1;
        }
        if c[2] > 128 {
            mx -= 1;
        }
        (mx, my)
    }
}

#[derive(Clone, Default)]
struct Cell {
    kind: i32,
    life: i32,
    target_life: i32,
    points: i32,
    fire: Option<Animator>,
}

struct City {
    cells: Vec<Cell>,
}

impl City {
    fn index(x: i32, y: i32) -> Option<usize> {
        (x >= 0 && y >= 0 && x < CITY_W && y < CITY_H).then(|| (x + y * CITY_W) as usize)
    }
    fn cell(&self, x: i32, y: i32) -> Option<&Cell> {
        Self::index(x, y).map(|i| &self.cells[i])
    }
    fn kind(&self, x: i32, y: i32) -> i32 {
        self.cell(x, y).map_or(0, |c| c.kind)
    }
    fn set_kind(&mut self, x: i32, y: i32, kind: i32) {
        if let Some(i) = Self::index(x, y) {
            self.cells[i].kind = kind;
        }
    }
    fn road(&self, x: i32, y: i32) -> bool {
        self.kind(x, y) == 1
    }

    fn new(rng: &mut Rng) -> Self {
        let mut city = City { cells: vec![Cell::default(); (CITY_W * CITY_H) as usize] };
        for y in 0..CITY_H {
            for x in 0..CITY_W {
                let kind = if rng.below(100) < 30 { 0 } else { 100 + rng.below(BUILDING_COUNT) };
                city.set_kind(x, y, kind);
            }
        }

        // Roads running down and to the right.
        let mut start = -CITY_W;
        while start < CITY_W {
            let (mut x, mut y) = (start, 0);
            while x < CITY_W && y < CITY_H {
                city.set_kind(x, y, 1);
                if y % 2 == 1 {
                    x += 1;
                }
                y += 1;
            }
            start += rng.below(5) + 2;
        }

        // Roads running down and to the left, with gaps after crossings.
        let mut start = rng.below(5);
        while start < CITY_W * 2 {
            let (mut x, mut y) = (start, 0);
            let mut make_road = true;
            while x < CITY_W * 2 && y < CITY_H {
                if city.road(x, y) {
                    make_road = rng.below(100) < 75;
                }
                if make_road {
                    city.set_kind(x, y, 1);
                }
                if y % 2 == 0 {
                    x -= 1;
                }
                y += 1;
            }
            start += rng.below(5) + 2;
        }
        city
    }

    fn make_center(&mut self, cx: i32, cy: i32) {
        self.set_kind(cx, cy, -1);
        self.set_kind(cx, cy + 3, -1);
        self.set_kind(cx, cy - 2, 1);
        self.set_kind(cx, cy + 2, 1);
        self.set_kind(cx - 1, cy, 1);
        self.set_kind(cx + 1, cy, 1);
        let xx = cy % 2;
        self.set_kind(cx + xx, cy - 1, 1);
        self.set_kind(cx + xx, cy + 1, 1);
        self.set_kind(cx + xx - 1, cy - 1, 1);
        self.set_kind(cx + xx - 1, cy + 1, 1);
    }
}

struct Player {
    x: f32,
    y: f32,
    start: (f32, f32),
    mx: i32,
    my: i32,
    px: i32,
    py: i32,
    slide: i32,  // side picked for sliding along a wall, 0 when not sliding
    clear: i32,  // steps walked since the last slide
    anim: Animator,
}

struct Car {
    fire_truck: bool,
    x: f32,
    y: f32,
    mx: i32,
    my: i32,
    dx: i32,
    dy: i32,
    last: (i32, i32),
    speed: f32,
}

impl Car {
    fn locate(&mut self, a: &Assets) {
        (self.mx, self.my) = a.cell_at(self.x, self.y);
    }

    fn drive(&mut self, a: &Assets, city: &City, rng: &mut Rng) {
        self.x = (self.x as f64 + self.dx as f64 * 0.5 * self.speed as f64) as f32;
        self.y = (self.y as f64 + self.dy as f64 * 0.25 * self.speed as f64) as f32;

        if self.speed < 1.0 {
            self.speed += 0.01;
        }

        // Turn round at the end of a road.
        let ahead = a.cell_at(self.x + (self.dx * 4) as f32, self.y + (self.dy * 2) as f32);
        (self.mx, self.my) = ahead;
        if !city.road(self.mx, self.my) {
            self.dx = -self.dx;
            self.dy = -self.dy;
        }

        (self.mx, self.my) = a.cell_at(self.x - (self.dx * 8) as f32, self.y - (self.dy * 4) as f32);

        if (self.mx, self.my) != self.last {
            let alt = self.my % 2 == 1;
            let (l, r) = (self.mx - if alt { 0 } else { 1 }, self.mx + if alt { 1 } else { 0 });
            let tl = city.road(l, self.my - 1);
            let tr = city.road(r, self.my - 1);
            let mut bl = city.road(l, self.my + 1);
            let mut br = city.road(r, self.my + 1);
            if self.dx == self.dy {
                if (tr || bl) && (rng.below(2) == 0 || !br || !tl) {
                    if tr && bl && rng.below(2) == 0 {
                        bl = false;
                    }
                    (self.dx, self.dy) = if bl { (-1, 1) } else { (1, -1) };
                    self.speed = 0.5;
                }
            } else if (tl || br) && (rng.below(2) == 0 || !bl || !tr) {
                if tl && br && rng.below(2) == 0 {
                    br = false;
                }
                (self.dx, self.dy) = if br { (1, 1) } else { (-1, -1) };
                self.speed = 0.5;
            }
            self.last = (self.mx, self.my);
        }
    }
}

#[derive(PartialEq)]
enum Screen {
    Title,
    Playing,
}

pub struct Game {
    assets: Assets,
    rng: Rng,
    screen: Screen,
    city: City,
    player: Player,
    cars: Vec<Car>,
    score: i32,
    hearts: i32,
    time: i32,
    can_play: bool,
    pub paused: bool,
    view: (f32, f32),
    keys: u32,
    previous_keys: u32,
    events: u32,
}

impl Game {
    pub fn new(seed: u32) -> Self {
        let assets = Assets::load();
        let mut rng = Rng::new(seed);
        let city = City::new(&mut rng);
        let player = Player { x: 0.0, y: 0.0, start: (0.0, 0.0), mx: 0, my: 0, px: 0, py: 0, slide: 0, clear: 0, anim: Animator::new() };
        let mut game = Game {
            assets,
            rng,
            screen: Screen::Title,
            city,
            player,
            cars: Vec::new(),
            score: 0,
            hearts: 3,
            time: 0,
            can_play: true,
            paused: false,
            view: (0.0, 0.0),
            keys: 0,
            previous_keys: 0,
            events: 0,
        };
        game.setup();
        game
    }

    pub fn take_events(&mut self) -> u32 {
        std::mem::take(&mut self.events)
    }

    fn setup(&mut self) {
        self.score = 0;
        self.time = 0;
        self.hearts = 3;
        self.city = City::new(&mut self.rng);
        self.can_play = true;
        self.paused = false;
        let start = (
            self.rng.range(200.0, (CITY_W * 40 - 200) as f32),
            self.rng.range(200.0, (CITY_H * 10 - 200) as f32),
        );
        let p = &mut self.player;
        p.start = start;
        (p.x, p.y) = start;
        (p.mx, p.my) = self.assets.cell_at(p.x, p.y);
        self.city.make_center(p.mx, p.my);

        self.cars.clear();
        for _ in 0..4 {
            self.spawn(false);
            self.spawn(true);
        }
    }

    /// The Police constructor, which FireTruck shared.
    fn spawn(&mut self, fire_truck: bool) {
        let mut x = self.rng.range(200.0, (CITY_W * 40 - 200) as f32);
        let y = self.rng.range(200.0, (CITY_H * 10 - 200) as f32) - 5.0;

        let ddx = (self.player.x - x) as i32;
        let ddy = (self.player.y - y) as i32;
        if ((ddx * ddx + ddy * ddy) as f64).sqrt() < 100.0 {
            x += if self.player.x < 250.0 { 300.0 } else { -300.0 };
        }

        let mut car = Car { fire_truck, x, y, mx: 0, my: 0, dx: 0, dy: 0, last: (-1000, -1000), speed: 0.0 };
        car.locate(&self.assets);
        // Slide down to a road, starting again from the top if there is none.
        for _ in 0..1000 {
            if self.city.road(car.mx, car.my) {
                break;
            }
            car.y += 20.0;
            if car.y > (CITY_H * 10) as f32 {
                car.y = 15.0;
                car.x = self.rng.range(200.0, (CITY_W * 40 - 200) as f32);
            }
            car.locate(&self.assets);
        }

        let alt = car.my % 2 == 1;
        let (l, r) = (car.mx - if alt { 0 } else { 1 }, car.mx + if alt { 1 } else { 0 });
        (car.dx, car.dy) = if self.city.road(l, car.my - 1) {
            (-1, -1)
        } else if self.city.road(r, car.my - 1) {
            (1, -1)
        } else if self.city.road(l, car.my + 1) {
            (-1, 1)
        } else if self.city.road(r, car.my + 1) {
            (1, 1)
        } else {
            (0, 0)
        };
        self.cars.push(car);
    }

    fn down(&self, key: u32) -> bool {
        self.keys & key != 0
    }

    fn pressed(&self, key: u32) -> bool {
        self.keys & !self.previous_keys & key != 0
    }

    /// One 1/100 s step.
    pub fn update(&mut self, keys: u32) {
        self.keys = keys;
        if self.down(TITLE) {
            self.screen = Screen::Title;
        }
        match self.screen {
            Screen::Title => {
                // The original went on reading a held Enter and paused the new game.
                if self.pressed(A) || self.pressed(START) {
                    self.screen = Screen::Playing;
                    self.setup();
                }
            }
            Screen::Playing => self.update_playing(),
        }
        self.previous_keys = keys;
    }

    fn update_playing(&mut self) {
        if !self.paused && self.can_play {
            if self.hearts <= 0 {
                self.can_play = false;
                self.time = 0;
            }

            self.update_city();
            self.update_player();
            for i in 0..self.cars.len() {
                self.update_car(i);
            }

            let target_x = (self.player.x - 100.0).clamp(-5.0, (CITY_W * 40 - 195) as f32);
            let target_y = (self.player.y - 150.0).clamp(-30.0, (CITY_H * 10 - 270) as f32);
            self.view.0 += (target_x - self.view.0) / 10.0;
            self.view.1 += (target_y - self.view.1) / 10.0;

            self.time += 1;
            if self.time % 1000 == 0 {
                self.spawn(false);
                self.spawn(true);
            }
        }
        if !self.can_play {
            self.time += 1;
        }
        if self.pressed(START) {
            if self.can_play {
                self.paused = !self.paused;
            } else {
                self.screen = Screen::Title;
            }
        }
        if self.pressed(SELECT) {
            self.events |= MUSIC_SWITCH;
        }
    }

    fn update_player(&mut self) {
        let dx = self.down(RIGHT) as i32 - self.down(LEFT) as i32;
        let dy = self.down(DOWN) as i32 - self.down(UP) as i32;
        let burn = self.down(A);
        let (a, city, p) = (&self.assets, &self.city, &mut self.player);

        let before = (p.x, p.y);
        p.x += dx as f32 * 0.5;
        (p.mx, p.my) = a.cell_at(p.x, p.y);
        if city.kind(p.mx, p.my) >= 100 {
            p.x -= dx as f32 * 0.5;
        }
        p.y += dy as f32 * 0.25;
        (p.mx, p.my) = a.cell_at(p.x, p.y);
        if city.kind(p.mx, p.my) >= 100 {
            p.y -= dy as f32 * 0.25;
        }

        // Not in the original. A thumb is less exact than arrow keys, so walking
        // straight into a wall follows the street instead of stopping. Burning
        // still stops, to stay beside the building.
        if self.keys & ASSIST != 0 && !burn && (dx == 0) != (dy == 0) {
            if (p.x, p.y) != before {
                p.clear += 1;
                if p.clear > 20 {
                    p.slide = 0;
                }
            } else {
                // Walls are pixel stairs, so a step along one is diagonal or,
                // where that catches on a stair, just sideways.
                let step = |(x, y): (f32, f32), side: i32| {
                    let (sx, sy) = if dx != 0 { (0, side) } else { (side, 0) };
                    let side_only = (x + sx as f32 * 0.5, y + sy as f32 * 0.25);
                    let diagonal = (side_only.0 + dx as f32 * 0.5, side_only.1 + dy as f32 * 0.25);
                    [diagonal, side_only].into_iter().find(|&(x, y)| {
                        let (mx, my) = a.cell_at(x, y);
                        city.kind(mx, my) < 100
                    })
                };
                if p.slide == 0 {
                    // Pick the side that leads further on.
                    let ahead = |side| {
                        let mut at = before;
                        for _ in 0..160 {
                            let Some(next) = step(at, side) else { break };
                            at = next;
                        }
                        (at.0 - before.0) * dx as f32 + (at.1 - before.1) * 2.0 * dy as f32
                    };
                    p.slide = if ahead(1) >= ahead(-1) { 1 } else { -1 };
                }
                if let Some(next) = step(before, p.slide) {
                    (p.x, p.y) = next;
                }
                p.clear = 0;
            }
        } else {
            p.slide = 0;
        }

        if dx != 0 || dy != 0 {
            let seq = match (dx, dy) {
                (0, _) => if dy > 0 { 0 } else { 4 },
                (_, 0) => 2,
                _ => if dy > 0 { 1 } else { 3 },
            };
            p.anim.transition(&a.player_sprite, seq);
            if dx != 0 {
                p.anim.set_mirror(dx > 0);
            }
            p.px = dx * 4;
            p.py = dy * 4;
        } else {
            p.anim.stop();
        }
        p.anim.update(&a.player_sprite);
        (p.mx, p.my) = a.cell_at(p.x, p.y);

        if burn {
            let (mx, my) = a.cell_at(p.x + p.px as f32, p.y + p.py as f32);
            self.burn(mx, my, 10);
        }
    }

    fn update_car(&mut self, i: usize) {
        let Game { assets, city, player, cars, rng, .. } = self;
        let car = &mut cars[i];
        car.drive(assets, city, rng);
        car.locate(assets);

        if car.fire_truck {
            let alt = car.my % 2 == 1;
            let (mx, my) = (car.mx, car.my);
            let (l, r) = (mx - if alt { 0 } else { 1 }, mx - if alt { 1 } else { 0 });
            for (x, y) in [(l, my - 1), (r, my - 1), (l, my + 1), (r, my + 1)] {
                self.restore(i, x, y);
            }
            return;
        }

        let mut ddx = (player.x - car.x) as i32;
        let mut ddy = (player.y - car.y) as i32;
        if !city.road(player.mx, player.my) {
            return;
        }
        let distance = ((ddx * ddx + ddy * ddy) as f64).sqrt();
        if distance < 15.0 {
            (player.x, player.y) = player.start;
            self.hearts -= 1;
            self.events |= SOUND_SIREN;
        } else if distance < 100.0 && ddx.abs() > 10 && ddy.abs() > 10 {
            ddx = ddx.signum();
            ddy = ddy.signum();
            (car.mx, car.my) = assets.cell_at(car.x + (ddx * 10) as f32, car.y + (ddy * 5) as f32);
            if city.road(car.mx, car.my) {
                car.dx = ddx;
                car.dy = ddy;
            }
            car.locate(assets);
        }
    }

    /// A fire truck puts out a fire, or starts rebuilding a ruin.
    fn restore(&mut self, truck: usize, x: i32, y: i32) {
        let Some(index) = City::index(x, y) else { return };
        let cell = &mut self.city.cells[index];
        if cell.fire.take().is_some() {
            self.cars[truck].speed = 0.0;
        }
        if cell.kind == 100 {
            cell.life = 0;
            cell.target_life = 0;
            self.update_cell(x, y);
            self.cars[truck].speed = 0.0;
        }
    }

    fn burn(&mut self, x: i32, y: i32, points: i32) {
        let Some(index) = City::index(x, y) else { return };
        let cell = &mut self.city.cells[index];
        if cell.kind <= 100 || cell.fire.is_some() {
            return;
        }
        cell.fire = Some(Animator::new());
        cell.life = 0;
        cell.points = points;
        if (x - self.player.mx).abs() < 4 && (y - self.player.my).abs() < 8 {
            self.events |= SOUND_FIRE;
        }
    }

    fn update_city(&mut self) {
        for y in 0..CITY_H {
            for x in 0..CITY_W {
                self.update_cell(x, y);
            }
        }
    }

    fn update_cell(&mut self, x: i32, y: i32) {
        let cell = &mut self.city.cells[(x + y * CITY_W) as usize];
        cell.life += 1;
        if let Some(fire) = cell.fire.as_mut() {
            let life = cell.life;
            let mut stage = 0;
            for threshold in [10, 20, 30] {
                if life > threshold {
                    stage += 1;
                }
            }
            if life > 40 {
                cell.kind = 100;
            }
            if life > 55 {
                stage -= 1;
            }
            if life > 65 {
                stage -= 1;
            }
            fire.transition(&self.assets.fire_sprite, stage);
            fire.update(&self.assets.fire_sprite);
            if life > 75 {
                // Burnt out: score it and spread to the four neighbours.
                let points = cell.points;
                let xx = y % 2;
                self.score += points;
                self.burn(x + xx, y - 1, points + 5);
                self.burn(x + xx, y + 1, points + 5);
                self.burn(x - 1 + xx, y - 1, points + 5);
                self.burn(x - 1 + xx, y + 1, points + 5);
                let target_life = self.rng.below(8000) + 4000;
                let cell = &mut self.city.cells[(x + y * CITY_W) as usize];
                cell.fire = None;
                cell.life = 0;
                cell.target_life = target_life;
            }
        } else if cell.kind == 101 {
            if cell.life > cell.target_life {
                cell.kind = self.rng.below(BUILDING_COUNT - 2) + 102;
                cell.life = 0;
            }
        } else if cell.kind == 100 && cell.life > cell.target_life {
            cell.kind = 101;
            cell.life = 0;
            cell.target_life = self.rng.below(6000) + 6000;
        }
    }

    pub fn draw(&self, screen: &mut Bitmap) {
        match self.screen {
            Screen::Title => screen.sprite(&self.assets.title, 0, 0),
            Screen::Playing => self.draw_playing(screen),
        }
    }

    fn draw_playing(&self, screen: &mut Bitmap) {
        let a = &self.assets;
        screen.clear(color(5));

        if self.can_play {
            self.draw_city(screen);

            // Arrows above everyone, so they show through buildings.
            screen.sprite(&a.playerptr, self.on_screen_x(self.player.x) - 3, self.on_screen_y(self.player.y) - 20);
            for car in &self.cars {
                let ptr = if car.fire_truck { &a.fireptr } else { &a.policeptr };
                screen.sprite(ptr, car.x as i32 - self.view.0 as i32 - 3, car.y as i32 - self.view.1 as i32 - 20);
            }

            if self.paused {
                screen.sprite(&a.pausescreen, 0, 0);
                self.draw_map(screen);
            }

            screen.sprite(&a.console, 0, 0);
            for i in 0..self.hearts {
                screen.sprite(&a.heart, 24 + 17 * i, 280);
            }
        } else {
            screen.sprite(&a.gameover, 0, 0);
            let y = ((self.time - 100) / 5).min(a.credits.h - 190);
            screen.blit(&a.credits, 0, y, 0, 70, 200, 190);
        }

        let mut x = 98;
        for byte in format!("{:08}", self.score).bytes() {
            let Some((w, h, px)) = a.digits.get(byte.wrapping_sub(b'0') as usize) else { continue };
            for yy in 0..*h {
                for xx in 0..*w {
                    if px[(yy * w + xx) as usize] != 0 {
                        screen.set(x + xx, 3 + yy, color(0));
                    }
                }
            }
            x += w;
        }
    }

    fn on_screen_x(&self, x: f32) -> i32 {
        (x - self.view.0) as i32
    }

    fn on_screen_y(&self, y: f32) -> i32 {
        (y - self.view.1) as i32
    }

    fn draw_city(&self, screen: &mut Bitmap) {
        let a = &self.assets;
        let (vx, vy) = (self.view.0 as i32, self.view.1 as i32);
        // Only the cells that can reach the screen.
        let columns = ((vx / 40 - 2).max(0))..((vx + WIDTH) / 40 + 2).min(CITY_W);
        let rows = ((vy / 10 - 3).max(0))..((vy + HEIGHT) / 10 + 8).min(CITY_H);
        let left = |x: i32, y: i32| x * 40 + if y % 2 == 1 { 20 } else { 0 } - vx;

        for y in rows.clone() {
            for x in columns.clone() {
                let mut road = 0;
                if self.city.road(x, y) {
                    let alt = y % 2 == 1;
                    let (l, r) = (x - if alt { 0 } else { 1 }, x + if alt { 1 } else { 0 });
                    for (bit, nx, ny) in [(8, l, y - 1), (4, r, y - 1), (2, l, y + 1), (1, r, y + 1)] {
                        if self.city.road(nx, ny) {
                            road |= bit;
                        }
                    }
                }
                screen.blit(&a.tiles, road * 38, 0, left(x, y), y * 10 - vy, 40, 20);
            }
        }

        for y in 0..CITY_H {
            let top = y * 10 - vy;
            let visible = rows.contains(&y);

            if visible {
                for x in columns.clone() {
                    self.draw_building(screen, &a.buildings, x, y, left(x, y), top);
                }
            }

            if self.player.my == y {
                let p = &self.player;
                p.anim.draw(&a.player_sprite, screen, self.on_screen_x(p.x), self.on_screen_y(p.y));
            }
            for car in self.cars.iter().filter(|c| c.my == y) {
                let (x, yy) = (car.x as i32 - vx, car.y as i32 - vy);
                if car.fire_truck {
                    let (sx, sy) = (if car.dx < 0 { 0 } else { 21 }, if car.dy > 0 { 0 } else { 16 });
                    screen.blit(&a.firetruck, sx, sy, x - 8, yy - 3, 21, 16);
                } else {
                    let (sx, sy) = (if car.dx < 0 { 0 } else { 16 }, if car.dy > 0 { 0 } else { 11 });
                    screen.blit(&a.police, sx, sy, x - 10, yy - 3, 16, 11);
                }
            }

            // Half transparent buildings again, over whatever drove behind them.
            if visible {
                for x in columns.clone() {
                    self.draw_building(screen, &a.overlays, x, y, left(x, y), top);
                }
            }
        }
    }

    fn draw_building(&self, screen: &mut Bitmap, images: &[Bitmap], x: i32, y: i32, left: i32, top: i32) {
        let Some(cell) = self.city.cell(x, y) else { return };
        if cell.kind < 100 {
            return;
        }
        let image = &images[(cell.kind - 100) as usize];
        screen.sprite(image, left, top - image.h + 20);
        if let Some(fire) = &cell.fire {
            fire.draw(&self.assets.fire_sprite, screen, left, top);
        }
    }

    fn draw_map(&self, screen: &mut Bitmap) {
        let off_x = (self.view.0 + 100.0) as i32 / 20;
        let off_y = (self.view.1 + 150.0) as i32 / 20;
        for y in 0..CITY_H {
            let yy = y - off_y + 150;
            for x in 0..CITY_W {
                let xx = x * 2 + (y % 2) - off_x + 100;
                let shade = match self.city.kind(x, y) {
                    1 => 2,
                    100 => 1,
                    k if k > 100 => 3,
                    _ => 4,
                };
                screen.rect_fill(xx, yy, xx + 1, yy, color(shade));
            }
        }
        for car in &self.cars {
            screen.set(car.mx * 2 - off_x + 100, car.my - off_y + 150, color(0));
        }
        let (xx, yy) = (self.player.mx * 2 - off_x + 100, self.player.my - off_y + 150);
        screen.set(xx, yy, color(0));
        screen.sprite(&self.assets.playerptr, xx - 3, yy - 7);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Random play for a long stretch: nothing may panic, and games must end.
    #[test]
    fn survives_random_play() {
        let mut screen = Bitmap::new(WIDTH, HEIGHT);
        let mut endings = 0;
        let mut best = 0;
        for seed in 0..20 {
            let mut game = Game::new(seed);
            let mut input = Rng::new(seed + 1000);
            game.update(START);
            let mut keys = 0;
            for tick in 0..60_000 {
                if tick % 50 == 0 {
                    keys = input.next() & (UP | DOWN | LEFT | RIGHT | A);
                }
                game.update(keys);
                if tick % 97 == 0 {
                    game.draw(&mut screen);
                    game.paused = true;
                    game.draw(&mut screen);
                    game.paused = false;
                }
                if !game.can_play {
                    for _ in 0..6000 {
                        game.update(0);
                    }
                    game.draw(&mut screen);
                    game.update(START);
                    assert!(game.screen == Screen::Title);
                    endings += 1;
                    break;
                }
            }
            best = best.max(game.score);
        }
        println!("{endings} of 20 games ended, best score {best}");
        assert!(endings > 0);
    }

    /// Holding one direction gets further with the touch assist, and never
    /// ends up inside a building.
    #[test]
    fn assist_slides_along_walls() {
        let walk = |seed, keys| {
            let mut game = Game::new(seed);
            game.update(START);
            game.update(0);
            game.cars.clear();
            let start = (game.player.x, game.player.y);
            for _ in 0..500 {
                game.update(keys);
                let (mx, my) = game.assets.cell_at(game.player.x, game.player.y);
                assert!(game.city.kind(mx, my) < 100);
            }
            (game.player.x - start.0).hypot((game.player.y - start.1) * 2.0)
        };
        let (mut plain, mut assisted) = (0.0, 0.0);
        for seed in 0..20 {
            for key in [UP, DOWN, LEFT, RIGHT] {
                plain += walk(seed, key) / 80.0;
                assisted += walk(seed, key | ASSIST) / 80.0;
            }
        }
        println!("average walk {plain} without assist, {assisted} with");
        assert!(assisted > plain * 1.5);
    }
}
