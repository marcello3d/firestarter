//! A small tracker player for the game's two tunes, an Impulse Tracker module
//! and a FastTracker 2 module. It covers the features those files use, not the
//! whole of either format.

use std::f32::consts::TAU;

static HYBRID_RAINBOW: &[u8] = include_bytes!("../../data/hybrid_rainbow.it");
static LITTLE_BUSTERS: &[u8] = include_bytes!("../../data/lilbustr.xm");

/// Pitches are in 1/64 semitones, the slide unit of both formats.
const MIDDLE_C: i32 = 60 * 64;

#[derive(Clone, Copy, Default, PartialEq)]
enum Note {
    #[default]
    None,
    Key(u8),
    Off,
    Cut,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Volume {
    #[default]
    None,
    Set(i32),
    Pan(i32),
    /// Added once, at the start of the row.
    Fine(i32),
    /// Added on every later tick. Zero repeats the last slide.
    Slide(i32),
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Effect {
    #[default]
    None,
    VolumeSlide(u8),
    Arpeggio(u8),
    PitchUp(u8),
    PitchTo(u8),
    Tremolo(u8),
}

#[derive(Clone, Copy, Default)]
struct Cell {
    note: Note,
    instrument: usize,
    volume: Volume,
    effect: Effect,
}

#[derive(Default)]
struct Sample {
    /// One silent sample, the sound, then three more for interpolation.
    data: Vec<f32>,
    end: f64,
    loop_length: f64,
    volume: i32,
    gain: f32,
    pan: Option<i32>,
    middle_c: f32,
    tuning: i32,
    vibrato: [i32; 3], // speed, depth, rate
}

impl Sample {
    fn set_data(&mut self, mut sound: Vec<f32>, start: usize, end: usize, looped: bool, ping_pong: bool) {
        let end = end.min(sound.len());
        let looped = looped && start < end;
        if looped {
            sound.truncate(end);
            if ping_pong {
                sound.extend_from_within(start..);
                sound[end..].reverse();
            }
            self.loop_length = (sound.len() - start) as f64;
        }
        self.end = sound.len() as f64;
        self.data = vec![0.0];
        self.data.extend(&sound);
        for i in 0..3 {
            self.data.push(if looped { self.data[1 + start + i % (sound.len() - start)] } else { 0.0 });
        }
    }

    fn at(&self, position: f64) -> f32 {
        let i = position as usize;
        let t = (position - i as f64) as f32;
        let [a, b, c, d] = [self.data[i], self.data[i + 1], self.data[i + 2], self.data[i + 3]];
        b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
    }
}

#[derive(Clone, Default)]
struct Envelope {
    points: Vec<(i32, f32)>, // tick, level from 0 to 1
    repeat: Option<(usize, usize)>,
    sustain: Option<(usize, usize)>,
}

impl Envelope {
    fn level(&self, tick: i32) -> f32 {
        for pair in self.points.windows(2) {
            let ((t0, v0), (t1, v1)) = (pair[0], pair[1]);
            if tick < t1 {
                return v0 + (v1 - v0) * (tick - t0) as f32 / (t1 - t0) as f32;
            }
        }
        self.points.last().map_or(1.0, |p| p.1)
    }

    fn next(&self, tick: i32, released: bool) -> i32 {
        let held = if released { None } else { self.sustain };
        if let Some((start, end)) = held.or(self.repeat) {
            if tick >= self.points[end].0 {
                return self.points[start].0;
            }
        }
        (tick + 1).min(self.points.last().map_or(0, |p| p.0))
    }

    fn finished(&self, tick: i32) -> bool {
        self.repeat.is_none() && self.points.last().is_some_and(|p| tick >= p.0)
    }
}

#[derive(Default)]
struct Instrument {
    /// The key and sample (from 1) that each note plays.
    keys: Vec<(u8, usize)>,
    envelope: Option<Envelope>,
    /// How much of the volume goes on each tick once the note fades.
    fade: f32,
    gain: f32,
    filter: Option<(f32, f32)>, // cutoff, resonance
}

struct Module {
    impulse: bool,
    orders: Vec<usize>,
    restart: usize,
    patterns: Vec<Vec<Cell>>,
    channels: usize,
    instruments: Vec<Instrument>,
    samples: Vec<Sample>,
    speed: i32,
    tempo: i32,
    gain: f32,
}

fn u16_at(d: &[u8], at: usize) -> usize {
    u16::from_le_bytes([d[at], d[at + 1]]) as usize
}

fn u32_at(d: &[u8], at: usize) -> usize {
    u32::from_le_bytes([d[at], d[at + 1], d[at + 2], d[at + 3]]) as usize
}

fn load_it(d: &[u8]) -> Module {
    const CHANNELS: usize = 64;
    let [orders, instruments, samples, patterns] = [32, 34, 36, 38].map(|at| u16_at(d, at));
    let table = 192 + orders;
    let offset = |i: usize| u32_at(d, table + 4 * i);

    let load_instrument = |i| {
        let at = offset(i);
        let e = at + 0x130;
        let envelope = (d[e] & 1 != 0).then(|| Envelope {
            points: (0..d[e + 1] as usize)
                .map(|p| e + 6 + 3 * p)
                .map(|p| (u16_at(d, p + 1) as i32, d[p] as f32 / 64.0))
                .collect(),
            repeat: (d[e] & 2 != 0).then_some((d[e + 2] as usize, d[e + 3] as usize)),
            sustain: (d[e] & 4 != 0).then_some((d[e + 4] as usize, d[e + 5] as usize)),
        });
        let (cutoff, resonance) = (d[at + 58], d[at + 59]);
        Instrument {
            keys: (0..120).map(|k| at + 64 + 2 * k).map(|k| (d[k], d[k + 1] as usize)).collect(),
            envelope,
            fade: u16_at(d, at + 20) as f32 / 1024.0,
            gain: d[at + 24] as f32 / 128.0,
            filter: (cutoff & 128 != 0).then_some(((cutoff & 127) as f32, (resonance & 127) as f32)),
        }
    };

    let load_sample = |i| {
        let at = offset(instruments + i);
        let flags = d[at + 18];
        let length = if flags & 1 != 0 { u32_at(d, at + 48) } else { 0 };
        let start = u32_at(d, at + 72);
        let flip = if d[at + 46] & 1 != 0 { 0 } else { 0x80 };
        let sound = (0..length)
            .map(|n| match flags & 2 != 0 {
                true => (u16_at(d, start + 2 * n) as u16 ^ (flip << 8)) as i16 as f32 / 32768.0,
                false => (d[start + n] ^ flip as u8) as i8 as f32 / 128.0,
            })
            .collect();
        let mut sample = Sample {
            volume: d[at + 19] as i32,
            gain: d[at + 17] as f32 / 64.0,
            pan: (d[at + 47] & 128 != 0).then_some((d[at + 47] & 127) as i32),
            middle_c: u32_at(d, at + 60) as f32,
            vibrato: [d[at + 76] as i32, d[at + 77] as i32, d[at + 78] as i32],
            ..Default::default()
        };
        sample.set_data(sound, u32_at(d, at + 52), u32_at(d, at + 56), flags & 16 != 0, flags & 64 != 0);
        sample
    };

    let load_pattern = |i| {
        let start = offset(instruments + samples + i);
        if start == 0 {
            return vec![Cell::default(); 64 * CHANNELS];
        }
        let rows = u16_at(d, start + 2);
        let mut cells = vec![Cell::default(); rows * CHANNELS];
        let mut masks = [0u8; CHANNELS];
        let mut last = [Cell::default(); CHANNELS];
        let mut at = start + 8;
        let mut row = 0;
        let mut byte = || {
            at += 1;
            d[at - 1]
        };
        while row < rows {
            let code = byte();
            if code == 0 {
                row += 1;
                continue;
            }
            let channel = (code as usize - 1) & 63;
            if code & 128 != 0 {
                masks[channel] = byte();
            }
            let (mask, last) = (masks[channel], &mut last[channel]);
            if mask & 1 != 0 {
                last.note = match byte() {
                    key @ 0..=119 => Note::Key(key),
                    254 => Note::Cut,
                    _ => Note::Off,
                };
            }
            if mask & 2 != 0 {
                last.instrument = byte() as usize;
            }
            if mask & 4 != 0 {
                last.volume = match byte() as i32 {
                    v @ 0..=64 => Volume::Set(v),
                    v @ 65..=74 => Volume::Fine(v - 65),
                    v @ 75..=84 => Volume::Fine(75 - v),
                    v @ 85..=94 => Volume::Slide(v - 85),
                    v @ 95..=104 => Volume::Slide(95 - v),
                    v @ 128..=192 => Volume::Pan(v - 128),
                    _ => Volume::None,
                };
            }
            if mask & 8 != 0 {
                let (effect, value) = (byte(), byte());
                last.effect = match effect + 64 {
                    b'D' => Effect::VolumeSlide(value),
                    b'F' => Effect::PitchUp(value),
                    b'J' => Effect::Arpeggio(value),
                    b'R' => Effect::Tremolo(value),
                    _ => Effect::None,
                };
            }
            let cell = &mut cells[row * CHANNELS + channel];
            if mask & 0x11 != 0 {
                cell.note = last.note;
            }
            if mask & 0x22 != 0 {
                cell.instrument = last.instrument;
            }
            if mask & 0x44 != 0 {
                cell.volume = last.volume;
            }
            if mask & 0x88 != 0 {
                cell.effect = last.effect;
            }
        }
        cells
    };

    Module {
        impulse: true,
        orders: d[192..table].iter().map(|&o| o as usize).take_while(|&o| o != 255).filter(|&o| o != 254).collect(),
        restart: 0,
        patterns: (0..patterns).map(load_pattern).collect(),
        channels: CHANNELS,
        instruments: (0..instruments).map(load_instrument).collect(),
        samples: (0..samples).map(load_sample).collect(),
        speed: d[50] as i32,
        tempo: d[51] as i32,
        gain: 0.34,
    }
}

fn load_xm(d: &[u8]) -> Module {
    let [length, restart, channels, patterns, instruments, _, speed, tempo] =
        [64, 66, 68, 70, 72, 74, 76, 78].map(|at| u16_at(d, at));
    let mut at = 60 + u32_at(d, 60);
    let mut module = Module {
        impulse: false,
        orders: d[80..80 + length].iter().map(|&o| o as usize).collect(),
        restart,
        patterns: Vec::new(),
        channels,
        instruments: Vec::new(),
        samples: Vec::new(),
        speed: speed as i32,
        tempo: tempo as i32,
        gain: 0.85,
    };

    for _ in 0..patterns {
        let (rows, size) = (u16_at(d, at + 5), u16_at(d, at + 7));
        at += u32_at(d, at);
        let end = at + size;
        let mut cells = vec![Cell::default(); rows * channels];
        for cell in &mut cells {
            if at >= end {
                break;
            }
            let mut mask = 31;
            if d[at] & 128 != 0 {
                mask = d[at];
                at += 1;
            }
            let mut fields = [0u8; 5];
            for (i, field) in fields.iter_mut().enumerate() {
                if mask >> i & 1 != 0 {
                    *field = d[at];
                    at += 1;
                }
            }
            let [note, instrument, volume, effect, value] = fields;
            *cell = Cell {
                note: match note {
                    1..=96 => Note::Key(note - 1),
                    97 => Note::Off,
                    _ => Note::None,
                },
                instrument: instrument as usize,
                volume: if (0x10..=0x50).contains(&volume) { Volume::Set(volume as i32 - 16) } else { Volume::None },
                effect: if effect == 3 { Effect::PitchTo(value) } else { Effect::None },
            };
        }
        at = end;
        module.patterns.push(cells);
    }

    for _ in 0..instruments {
        let head = at;
        let count = u16_at(d, head + 27);
        at += u32_at(d, head);
        if count == 0 {
            module.instruments.push(Instrument::default());
            continue;
        }
        let first = module.samples.len() + 1;
        let kind = d[head + 233];
        let point = |i: usize| d[head + i] as usize;
        module.instruments.push(Instrument {
            keys: (0..96).map(|k| (k as u8, first + d[head + 33 + k] as usize)).collect(),
            envelope: (kind & 1 != 0).then(|| Envelope {
                points: (0..point(225))
                    .map(|p| head + 129 + 4 * p)
                    .map(|p| (u16_at(d, p) as i32, u16_at(d, p + 2) as f32 / 64.0))
                    .collect(),
                sustain: (kind & 2 != 0).then_some((point(227), point(227))),
                repeat: (kind & 4 != 0).then_some((point(228), point(229))),
            }),
            fade: u16_at(d, head + 239) as f32 / 32768.0,
            gain: 1.0,
            filter: None,
        });

        let header_size = u32_at(d, head + 29);
        let headers = at;
        at += count * header_size;
        for h in (0..count).map(|i| headers + i * header_size) {
            let (length, kind) = (u32_at(d, h), d[h + 14]);
            let wide = kind & 16 != 0;
            let width = if wide { 2 } else { 1 };
            let mut value = 0u16; // samples are stored as differences
            let sound = (0..length / width)
                .map(|n| {
                    if wide {
                        value = value.wrapping_add(u16_at(d, at + 2 * n) as u16);
                    } else {
                        value = value.wrapping_add((d[at + n] as u16) << 8);
                    }
                    value as i16 as f32 / 32768.0
                })
                .collect();
            at += length;
            let mut sample = Sample {
                volume: d[h + 12] as i32,
                gain: 1.0,
                pan: Some(d[h + 15] as i32 / 4),
                middle_c: 8363.0,
                tuning: (d[h + 16] as i8 as i32 + 12) * 64 + d[h + 13] as i8 as i32 / 2,
                ..Default::default()
            };
            let (start, size) = (u32_at(d, h + 4) / width, u32_at(d, h + 8) / width);
            sample.set_data(sound, start, start + size, kind & 3 != 0, kind & 2 != 0);
            module.samples.push(sample);
        }
    }
    module
}

#[derive(Clone, Default)]
struct Channel {
    cell: Cell,
    instrument: usize,
    sample: usize, // from 1, 0 is silent
    position: f64,
    step: f64,
    pitch: i32,
    target: i32,
    volume: i32,
    pan: i32,
    envelope_tick: i32,
    released: bool,
    fading: bool,
    fade: f32,
    tremolo: i32,
    vibrato: i32,
    vibrato_depth: i32,
    fresh: bool,
    left: f32,
    right: f32,
    target_left: f32,
    target_right: f32,
    filter: Option<[f32; 3]>,
    history: [f32; 2],
    last: [f32; 2],
    slide_memory: u8,
    arpeggio_memory: u8,
    pitch_memory: u8,
    glide_memory: u8,
    tremolo_memory: u8,
    volume_memory: i32,
}

/// Effects with a zero value repeat the last one.
fn recall(memory: &mut u8, value: u8) -> u8 {
    if value != 0 {
        *memory = value;
    }
    *memory
}

pub struct Player {
    module: Module,
    rate: f32,
    order: usize,
    row: usize,
    tick: i32,
    left_in_tick: f64,
    channels: Vec<Channel>,
    /// What cut-off notes leave behind, faded quickly so they do not click.
    residue: [f32; 2],
    pub output: Vec<f32>,
}

impl Player {
    pub fn new(tune: u32, rate: f32) -> Self {
        let module = if tune == 0 { load_it(HYBRID_RAINBOW) } else { load_xm(LITTLE_BUSTERS) };
        let channels = vec![Channel { pan: 32, ..Default::default() }; module.channels];
        Player { module, rate, order: 0, row: 0, tick: 0, left_in_tick: 0.0, channels, residue: [0.0; 2], output: Vec::new() }
    }

    /// Fills `output` with interleaved stereo.
    pub fn render(&mut self, frames: usize) {
        self.output.clear();
        self.output.resize(frames * 2, 0.0);
        let mut done = 0;
        while done < frames {
            if self.left_in_tick < 1.0 {
                self.advance();
                self.left_in_tick += self.rate as f64 * 2.5 / self.module.tempo as f64;
            }
            let count = (self.left_in_tick as usize).min(frames - done);
            self.mix(done, count);
            self.left_in_tick -= count as f64;
            done += count;
        }
    }

    fn advance(&mut self) {
        if self.tick == 0 {
            let pattern = &self.module.patterns[self.module.orders[self.order]];
            for i in 0..self.channels.len() {
                self.channels[i].cell = pattern[self.row * self.module.channels + i];
            }
            let rows = pattern.len() / self.module.channels;
            for channel in &mut self.channels {
                start_row(&self.module, channel, &mut self.residue);
            }
            self.row += 1;
            if self.row == rows {
                self.row = 0;
                self.order += 1;
                if self.order == self.module.orders.len() {
                    self.order = self.module.restart;
                }
            }
        }
        for channel in &mut self.channels {
            update(&self.module, channel, self.tick, self.rate, &mut self.residue);
        }
        self.tick = (self.tick + 1) % self.module.speed;
    }

    fn mix(&mut self, from: usize, count: usize) {
        let output = &mut self.output[from * 2..(from + count) * 2];
        let glide = 1.0 - (-1.0 / (0.001 * self.rate)).exp();
        for channel in self.channels.iter_mut().filter(|c| c.sample != 0) {
            let sample = &self.module.samples[channel.sample - 1];
            for frame in output.chunks_exact_mut(2) {
                if channel.position >= sample.end {
                    if sample.loop_length == 0.0 {
                        silence(channel, &mut self.residue);
                        break;
                    }
                    let over = (channel.position - sample.end) % sample.loop_length;
                    channel.position = sample.end - sample.loop_length + over;
                }
                let mut value = sample.at(channel.position);
                if let Some([a, b, c]) = channel.filter {
                    value = a * value + b * channel.history[0] + c * channel.history[1];
                    channel.history = [value, channel.history[0]];
                }
                channel.left += (channel.target_left - channel.left) * glide;
                channel.right += (channel.target_right - channel.right) * glide;
                channel.last = [value * channel.left, value * channel.right];
                frame[0] += channel.last[0];
                frame[1] += channel.last[1];
                channel.position += channel.step;
            }
        }
        let decay = (-1.0 / (0.002 * self.rate)).exp();
        for frame in output.chunks_exact_mut(2) {
            for side in 0..2 {
                frame[side] = soften((frame[side] + self.residue[side]) * self.module.gain);
                self.residue[side] *= decay;
            }
        }
    }
}

fn silence(channel: &mut Channel, residue: &mut [f32; 2]) {
    residue[0] += channel.last[0];
    residue[1] += channel.last[1];
    channel.last = [0.0; 2];
    channel.sample = 0;
}

fn restart_envelope(channel: &mut Channel) {
    channel.envelope_tick = 0;
    channel.released = false;
    channel.fading = false;
    channel.fade = 1.0;
}

fn start_row(module: &Module, channel: &mut Channel, residue: &mut [f32; 2]) {
    let cell = channel.cell;
    if (1..=module.instruments.len()).contains(&cell.instrument) {
        channel.instrument = cell.instrument;
    }
    let instrument = channel.instrument.checked_sub(1).map(|i| &module.instruments[i]);

    let mut sounding = channel.sample;
    match (cell.note, instrument) {
        (Note::Key(key), Some(instrument)) => {
            let (key, sample) = instrument.keys.get(key as usize).copied().unwrap_or((key, 0));
            sounding = if sample <= module.samples.len() { sample } else { 0 };
            let tuning = if sounding != 0 { module.samples[sounding - 1].tuning } else { 0 };
            channel.target = key as i32 * 64 + tuning;
            let gliding = matches!(cell.effect, Effect::PitchTo(_)) && channel.sample != 0;
            if !gliding {
                silence(channel, residue);
                channel.sample = sounding;
                channel.pitch = channel.target;
                channel.position = 0.0;
                channel.history = [0.0; 2];
                channel.vibrato = 0;
                channel.vibrato_depth = 0;
                channel.tremolo = 0;
                channel.fresh = true;
                restart_envelope(channel);
            }
        }
        (Note::Cut, _) => silence(channel, residue),
        (Note::Off, Some(instrument)) => {
            channel.released = true;
            match (&instrument.envelope, module.impulse) {
                // FastTracker stops a note that has no envelope.
                (None, false) => channel.volume = 0,
                (Some(envelope), true) => channel.fading |= envelope.repeat.is_some(),
                _ => channel.fading = true,
            }
        }
        _ => {}
    }
    if cell.instrument != 0 && sounding != 0 && cell.note != Note::Off {
        let sample = &module.samples[sounding - 1];
        channel.volume = sample.volume;
        channel.pan = sample.pan.unwrap_or(channel.pan);
        restart_envelope(channel);
    }

    match cell.volume {
        Volume::Set(volume) => channel.volume = volume,
        Volume::Pan(pan) => channel.pan = pan,
        Volume::Fine(change) => channel.volume += change,
        Volume::Slide(change) if change != 0 => channel.volume_memory = change,
        _ => {}
    }
}

fn update(module: &Module, channel: &mut Channel, tick: i32, rate: f32, residue: &mut [f32; 2]) {
    let first = tick == 0;
    let mut pitch_offset = 0;
    let mut volume_offset = 0.0;
    if !first && matches!(channel.cell.volume, Volume::Slide(_)) {
        channel.volume += channel.volume_memory;
    }
    match channel.cell.effect {
        Effect::VolumeSlide(value) => {
            let value = recall(&mut channel.slide_memory, value) as i32;
            channel.volume += match (value >> 4, value & 15) {
                (up, 0) if !first || up == 15 => up,
                (0, down) if !first || down == 15 => -down,
                (_, 0) | (0, _) => 0,
                (up, 15) => if first { up } else { 0 },
                (15, down) => if first { -down } else { 0 },
                _ => 0,
            };
        }
        Effect::PitchUp(value) => {
            let value = recall(&mut channel.pitch_memory, value) as i32;
            channel.pitch += match (value, first) {
                (0..=0xdf, false) => value * 4,
                (0xe0..=0xef, true) => value & 15,
                (0xf0..=0xff, true) => (value & 15) * 4,
                _ => 0,
            };
        }
        Effect::PitchTo(value) => {
            let step = recall(&mut channel.glide_memory, value) as i32 * 4;
            if !first {
                channel.pitch += (channel.target - channel.pitch).clamp(-step, step);
            }
        }
        Effect::Arpeggio(value) => {
            let value = recall(&mut channel.arpeggio_memory, value) as i32;
            pitch_offset = 64 * [0, value >> 4, value & 15][tick as usize % 3];
        }
        Effect::Tremolo(value) => {
            let memory = channel.tremolo_memory;
            let speed = if value >> 4 != 0 { value >> 4 } else { memory >> 4 };
            let depth = if value & 15 != 0 { value & 15 } else { memory & 15 };
            channel.tremolo_memory = speed << 4 | depth;
            channel.tremolo = (channel.tremolo + speed as i32 * 4) & 255;
            volume_offset = (channel.tremolo as f32 / 256.0 * TAU).sin() * depth as f32 * 2.0;
        }
        Effect::None => {}
    }
    channel.volume = channel.volume.clamp(0, 64);
    if channel.sample == 0 {
        return;
    }

    let sample = &module.samples[channel.sample - 1];
    let instrument = &module.instruments[channel.instrument - 1];
    let mut level = 1.0;
    if let Some(envelope) = &instrument.envelope {
        level = envelope.level(channel.envelope_tick);
        // Impulse Tracker fades a note whose envelope has run out.
        if module.impulse && envelope.finished(channel.envelope_tick) && (channel.released || envelope.sustain.is_none()) {
            channel.fading = true;
            if level == 0.0 {
                return silence(channel, residue);
            }
        }
        channel.envelope_tick = envelope.next(channel.envelope_tick, channel.released);
    }
    if channel.fading {
        channel.fade -= instrument.fade;
        if channel.fade <= 0.0 {
            return silence(channel, residue);
        }
    }

    let [speed, depth, build_up] = sample.vibrato;
    channel.vibrato = (channel.vibrato + speed) & 255;
    channel.vibrato_depth = (channel.vibrato_depth + build_up).min(depth * 256);
    let wobble = (channel.vibrato as f32 / 256.0 * TAU).sin() * (channel.vibrato_depth / 256) as f32;

    let pitch = (channel.pitch + pitch_offset - MIDDLE_C) as f32 + wobble;
    channel.step = (sample.middle_c * (pitch / 768.0).exp2() / rate) as f64;

    let volume = (channel.volume as f32 + volume_offset).clamp(0.0, 64.0) / 64.0;
    let volume = volume * level * channel.fade * sample.gain * instrument.gain;
    let pan = channel.pan as f32 / 64.0;
    channel.target_left = volume * (1.0 - pan);
    channel.target_right = volume * pan;
    if std::mem::take(&mut channel.fresh) {
        channel.left = channel.target_left;
        channel.right = channel.target_right;
        channel.filter = instrument.filter.map(|(cutoff, resonance)| filter(cutoff, resonance, rate));
    }
}

/// Impulse Tracker's resonant low-pass filter.
fn filter(cutoff: f32, resonance: f32, rate: f32) -> [f32; 3] {
    let period = rate / (TAU * 110.0 * (cutoff / 24.0 + 0.25).exp2());
    let loss = 10f32.powf(-resonance * (24.0 / 128.0) / 20.0);
    let d = (loss - ((1.0 - loss) / period).min(2.0)) * period;
    let e = period * period;
    let a = 1.0 / (1.0 + d + e);
    let c = -e * a;
    [a, 1.0 - a - c, c]
}

/// Rounds off the loudest peaks, so the music can play loud without clipping.
fn soften(value: f32) -> f32 {
    const KNEE: f32 = 0.6;
    const ROOM: f32 = 0.3;
    let over = value.abs() - KNEE;
    if over <= 0.0 { value } else { (KNEE + ROOM * (over / ROOM).tanh()).copysign(value) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plays each tune past its end. Set MUSIC_OUT to a folder to keep WAV files.
    #[test]
    fn plays_both_tunes() {
        const RATE: usize = 48000;
        for (tune, name) in ["hybrid_rainbow", "lilbustr"].iter().enumerate() {
            let mut player = Player::new(tune as u32, RATE as f32);
            let mut sound = Vec::new();
            let (mut seconds, mut length) = (0, None);
            while seconds < 400 && length.is_none_or(|l| seconds < l + 10) {
                let before = player.order;
                player.render(RATE);
                sound.extend_from_slice(&player.output);
                seconds += 1;
                if player.order < before && length.is_none() {
                    length = Some(seconds);
                }
            }
            let peak = sound.iter().fold(0f32, |m, s| m.max(s.abs()));
            let rms = (sound.iter().map(|s| s * s).sum::<f32>() / sound.len() as f32).sqrt();
            let clipped = sound.iter().filter(|s| s.abs() > 1.0).count();
            println!("{name}: loops after {length:?} s, peak {peak:.2}, rms {rms:.3}, clipped {clipped}");
            if let Ok(folder) = std::env::var("MUSIC_OUT") {
                let bytes: Vec<u8> =
                    sound.iter().flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()).collect();
                let mut wav = Vec::new();
                wav.extend(b"RIFF");
                wav.extend((36 + bytes.len() as u32).to_le_bytes());
                wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
                wav.extend((RATE as u32).to_le_bytes());
                wav.extend((RATE as u32 * 4).to_le_bytes());
                wav.extend(b"\x04\0\x10\0data");
                wav.extend((bytes.len() as u32).to_le_bytes());
                wav.extend(bytes);
                std::fs::write(format!("{folder}/{name}.wav"), wav).unwrap();
            }
            assert!(length.is_some(), "{name} never looped");
            assert!(peak.is_finite() && rms > 0.01, "{name} is silent or broken");
            assert!(peak <= 1.0, "{name} clips");
        }
    }
}
