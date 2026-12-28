use std::f32::consts::TAU;

use clap::ValueEnum;

use super::chop::Frame;
use super::top::{blend, fbm, gain, unit, Color, FeedbackTop, FrameBuf, Point};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, ValueEnum)]
#[value(rename_all = "snake_case")]
pub enum Preset {
    #[default]
    Auto,
    LissajousOxide,
    TopologyDrift,
    InstancedMonolith,
    FerrofluidField,
}

const PATCHES: [Preset; 4] = [
    Preset::LissajousOxide,
    Preset::TopologyDrift,
    Preset::InstancedMonolith,
    Preset::FerrofluidField,
];

pub fn title_seed(title: &str) -> u32 {
    title.bytes().fold(2166136261_u32, |h, x| {
        (h ^ u32::from(x)).wrapping_mul(16777619)
    })
}

impl Preset {
    pub fn resolve(self, number: Option<u32>, title: &str) -> Self {
        if self == Self::Auto {
            PATCHES[number
                .filter(|&n| n > 0)
                .map_or_else(|| title_seed(title), |n| n - 1) as usize
                % PATCHES.len()]
        } else {
            self
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::LissajousOxide => "01 / XY OXIDE",
            Self::TopologyDrift => "02 / TOPOLOGY",
            Self::InstancedMonolith => "03 / MONOLITH",
            Self::FerrofluidField => "04 / FERROFLUID",
            Self::Auto => unreachable!("resolve preset before rendering"),
        }
    }

    fn feedback_base(self) -> (f32, f32, f32, f32) {
        match self {
            Self::LissajousOxide => (1.013, 0.012, 0.0035, 0.84),
            Self::TopologyDrift => (1.019, -0.002, 0.001, 0.81),
            Self::InstancedMonolith => (1.008, 0.008, 0.0008, 0.78),
            Self::FerrofluidField => (1.01, -0.018, 0.0052, 0.86),
            Self::Auto => unreachable!("resolve preset before rendering"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Palette {
    bg: Color,
    ink: Color,
    light: Color,
    hot: Color,
}

// Secondary, primary, accent, background; in album order.
const ALBUM_PALETTES: [[u32; 4]; 20] = [
    [0x407b67, 0x80c99e, 0xd6f48d, 0x142d29],
    [0xaf5931, 0xffbc25, 0xffef94, 0x331a17],
    [0x854454, 0xd98d7c, 0xf6cea5, 0x281b2c],
    [0xa03926, 0xfd743a, 0xffcc76, 0x2d172a],
    [0x3e7fa3, 0x89e5ff, 0xe8faff, 0x101f36],
    [0x4c7944, 0xb6f91b, 0x19ffd7, 0x1c2b13],
    [0x3a36a2, 0x8772ff, 0xfc4fd1, 0x191435],
    [0x805793, 0xe185d5, 0x91e6ec, 0x241a30],
    [0x641c66, 0xb82b7d, 0xff759b, 0x301329],
    [0x304c9d, 0x686ffb, 0xff8070, 0x171638],
    [0x744b29, 0xebb352, 0xfdf2c2, 0x2c251b],
    [0x236c6b, 0x35d4b5, 0xdbffcf, 0x102729],
    [0x603887, 0xbf86ea, 0xe7cbff, 0x251533],
    [0x38607e, 0x548bed, 0x95e9f2, 0x142534],
    [0xb82c72, 0xff437e, 0xffc13d, 0x331129],
    [0x165496, 0x1cb8f2, 0x6bfac1, 0x101c36],
    [0x63743f, 0xaced66, 0xfbed97, 0x242b1d],
    [0x7b419a, 0xeb55fc, 0xf9fa56, 0x291735],
    [0x835b68, 0xf18d67, 0xffde9b, 0x302034],
    [0x547081, 0x8dadbd, 0xeed7b2, 0x19252e],
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Motif {
    Compass,
    Satellites,
    Brackets,
    Echoes,
    Rosette,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct TrackStyle {
    palette: Palette,
    seed: u32,
    sides: usize,
    density: usize,
    zoom: f32,
    spin: f32,
    speed: f32,
    curl_frequency: f32,
    tilt: f32,
    fov: f32,
    motif: Motif,
}

impl TrackStyle {
    fn new(number: Option<u32>, title: &str) -> Self {
        let seed = title_seed(title) ^ number.unwrap_or(0).wrapping_mul(0x9e3779b9);
        let slot = match number {
            Some(n @ 1..=20) => n as usize - 1,
            _ => seed as usize % ALBUM_PALETTES.len(),
        };
        let [ink, light, hot, bg] = ALBUM_PALETTES[slot].map(|rgb| {
            [16_u32, 8, 0].map(|shift| (((rgb >> shift) & 255) as f32 / 255.).powf(2.2))
        });
        let sample = |offset: u32| unit(seed.wrapping_add(offset));
        Self {
            palette: Palette {
                bg: gain(bg, 0.65),
                ink,
                light: gain(light, 1.15),
                hot: gain(hot, 1.4),
            },
            seed,
            sides: 3 + (slot * 5 + slot / 4) % 6,
            density: 3 + (slot * 3 + slot / 5) % 8,
            zoom: (if slot % 3 == 1 { -1. } else { 1. }) * (0.72 + sample(1) * 0.68),
            spin: (if slot.is_multiple_of(2) { 1. } else { -1. }) * (0.65 + sample(2) * 0.8),
            speed: 0.62 + sample(3) * 0.85,
            curl_frequency: 0.65 + sample(4) * 1.35,
            tilt: 0.22 + sample(5) * 0.44,
            fov: 0.97 + sample(6) * 0.42,
            motif: [
                Motif::Compass,
                Motif::Satellites,
                Motif::Brackets,
                Motif::Echoes,
                Motif::Rosette,
            ][slot % 5],
        }
    }
}

#[derive(Clone, Copy)]
struct Particle {
    p: Point,
    velocity: Point,
    life: f32,
    hue: f32,
}

pub struct Patch {
    preset: Preset,
    style: TrackStyle,
    last_flux: f32,
    last_spawn: f32,
    burst: u32,
    particles: Vec<Particle>,
}

impl Patch {
    pub fn new(preset: Preset, title: &str, number: Option<u32>) -> Self {
        Self {
            preset,
            style: TrackStyle::new(number, title),
            last_flux: 0.,
            last_spawn: -1.,
            burst: 0,
            particles: Vec::new(),
        }
    }

    pub fn feedback(&self, a: &Frame, t: f32, dt: f32) -> FeedbackTop {
        let (zoom, turn, curl, decay) = self.preset.feedback_base();
        let step = dt * 30.;
        FeedbackTop {
            zoom: (1. + (zoom - 1. + 0.011 * a.bands[0]) * self.style.zoom).powf(step),
            rotation: (turn + 0.003 * (t * 0.43).sin()) * self.style.spin * step,
            curl: curl * (0.6 + a.flux * 0.65) * step,
            curl_frequency: self.style.curl_frequency,
            decay: decay.powf(step),
        }
    }

    pub fn draw(&mut self, fb: &mut FrameBuf, audio: &Frame, time: f32, dt: f32) {
        let style = self.style;
        let palette = style.palette;
        let width = fb.width as f32;
        let height = fb.height as f32;
        let scale = width.min(height * 9. / 16.);
        let mid = (width * 0.5, height * 0.465);
        let drift = time * style.speed + unit(style.seed) * TAU;
        let background_gain = 0.64 * (1. - 0.86_f32.powf(dt * 30.));
        fb.background(|u, v, falloff| {
            let stripe = (1. - (u * 0.7 + v - 0.75).abs() * 2.).max(0.);
            gain(
                blend(palette.bg, gain(palette.ink, 0.034), stripe * 0.27),
                background_gain * (0.45 + falloff * falloff),
            )
        });
        atmosphere(fb, palette, style.seed, mid, scale, drift);
        draw_motif(fb, &style, mid, scale, audio, drift);
        match self.preset {
            Preset::LissajousOxide => lissajous_oxide(fb, &style, mid, scale, audio, drift),
            Preset::TopologyDrift => topology_drift(fb, &style, mid, scale, audio, drift),
            Preset::InstancedMonolith => instanced_monolith(fb, &style, mid, scale, audio, drift),
            Preset::FerrofluidField => ferrofluid_field(fb, &style, mid, scale, audio, drift),
            Preset::Auto => unreachable!(),
        }
        self.draw_particles(fb, mid, scale, audio, time, dt);
    }

    fn draw_particles(
        &mut self,
        fb: &mut FrameBuf,
        mid: Point,
        s: f32,
        a: &Frame,
        time: f32,
        dt: f32,
    ) {
        if a.flux > 0.45
            && (a.flux - self.last_flux > 0.075 || self.last_flux < 0.45)
            && time - self.last_spawn > 0.085
        {
            self.burst = self.burst.wrapping_add(1);
            self.last_spawn = time;
            for i in 0..(6. + 18. * a.flux) as u32 {
                let seed = self.style.seed ^ self.burst.wrapping_mul(0x5bd1e995) ^ (i * 19);
                let angle = TAU * unit(seed);
                let (sin, cos) = angle.sin_cos();
                let speed = 0.10 + 0.28 * unit(seed.wrapping_add(1));
                let radius = 0.08 + 0.16 * unit(seed.wrapping_add(2));
                let float = if self.preset == Preset::FerrofluidField {
                    -0.12
                } else {
                    0.
                };
                self.particles.push(Particle {
                    p: (radius * cos, radius * sin),
                    velocity: (speed * cos, speed * sin + float),
                    life: 0.35 + 0.65 * unit(seed.wrapping_add(3)),
                    hue: unit(seed.wrapping_add(4)),
                });
            }
        }
        self.last_flux = a.flux;
        self.particles.retain_mut(|p| {
            p.life -= dt;
            p.p.0 += p.velocity.0 * dt;
            p.p.1 += p.velocity.1 * dt;
            if p.life <= 0. {
                return false;
            }
            let c = gain(
                blend(self.style.palette.light, self.style.palette.hot, p.hue),
                p.life * p.life * 1.5,
            );
            let pos = at(mid, p.p, s);
            fb.draw_line_aa(
                pos,
                (
                    pos.0 - 0.023 * s * p.velocity.0,
                    pos.1 - 0.023 * s * p.velocity.1,
                ),
                (s * 0.0012).max(0.7),
                c,
            );
            fb.draw_circle_glow(pos, (s * 0.007).max(1.), gain(c, 0.7));
            true
        });
    }
}

fn at(mid: Point, p: Point, s: f32) -> Point {
    (mid.0 + p.0 * s, mid.1 + p.1 * s)
}

fn polar(mid: Point, angle: f32, radius: f32) -> Point {
    let (sin, cos) = angle.sin_cos();
    at(mid, (cos, sin), radius)
}

fn atmosphere(fb: &mut FrameBuf, p: Palette, seed: u32, mid: Point, s: f32, time: f32) {
    for i in 0..84 {
        let seed = seed.wrapping_add(i * 13);
        let x = unit(seed) - 0.5;
        let y = (unit(seed.wrapping_add(1)) - 0.5) * 1.38;
        if x * x + y * y < 0.059 {
            continue;
        }
        let pulse = 0.07 + 0.06 * (time * 0.7 + i as f32).sin();
        fb.draw_circle_glow(
            at(mid, (x, y), s),
            (s * (0.001 + 0.002 * unit(seed.wrapping_add(2)))).max(0.8),
            gain(p.light, pulse),
        );
    }
}

fn draw_motif(fb: &mut FrameBuf, style: &TrackStyle, mid: Point, s: f32, a: &Frame, t: f32) {
    let c = gain(style.palette.hot, 0.10 + a.bands[3] * 0.22);
    let width = (s * 0.0011).max(0.7);
    let angle = t * 0.11 * style.spin;
    for i in 0..style.sides {
        let u = angle + TAU * i as f32 / style.sides as f32;
        let inner = polar(mid, u, s * 0.367);
        let outer = polar(mid, u, s * (0.39 + a.bands[0] * 0.025));
        match style.motif {
            Motif::Compass => fb.draw_line_aa(inner, outer, width, c),
            Motif::Satellites => {
                fb.draw_circle_glow(outer, s * (0.008 + a.flux * 0.006), c);
                fb.draw_ring(outer, s * 0.015, width, gain(c, 0.55));
            }
            Motif::Brackets => {
                let elbow = polar(mid, u + 0.055, s * 0.398);
                fb.draw_line_aa(inner, outer, width, c);
                fb.draw_line_aa(outer, elbow, width, c);
            }
            Motif::Echoes => fb.draw_ring(inner, s * (0.024 + 0.012 * a.rms), width, c),
            Motif::Rosette => {
                let next = polar(mid, u + TAU / style.sides as f32, s * 0.405);
                fb.draw_line_aa(outer, next, width, gain(c, 0.45));
            }
        }
    }
}

fn lissajous_oxide(fb: &mut FrameBuf, style: &TrackStyle, mid: Point, s: f32, a: &Frame, t: f32) {
    let p = style.palette;
    let r = s * (0.288 + 0.021 * a.bands[0]);
    for i in 0..(style.density / 2).max(2) {
        let radius = 0.81 + i as f32 * 0.11;
        fb.draw_ring(mid, r * radius, (s * 0.0011).max(0.75), gain(p.ink, 0.22));
    }
    for (i, bin) in a.spectrum.iter().enumerate() {
        let angle = TAU * i as f32 / 64. + t * 0.055 * style.spin;
        let v = bin.sqrt();
        let end = polar(mid, angle, r + s * (0.011 + 0.075 * v));
        let c = blend(p.ink, p.hot, v * 0.86);
        fb.draw_line_aa(
            polar(mid, angle, r * 1.035),
            end,
            (s * (0.0012 + 0.0014 * v)).max(0.8),
            gain(c, 0.35 + v * 1.35),
        );
        if i % 4 == 0 {
            fb.draw_circle_glow(polar(mid, angle, r * 1.32), s * 0.004, gain(c, 0.56));
        }
    }
    let (sin, cos) = (t * 0.14 * style.spin + 0.3 * a.stereo_width).sin_cos();
    let peak = a
        .waveform
        .iter()
        .fold(0.1_f32, |m, &(l, r)| m.max(l.abs()).max(r.abs()));
    for mirror in [false, true] {
        let trace = |i: usize| {
            let (l, r) = a.waveform[i];
            let u = i as f32 / 255. * TAU;
            let x = l / peak * 0.20 + 0.088 * (style.sides as f32 * u + t * 0.7).sin();
            let y = r / peak * (0.24 - style.tilt * 0.10)
                + 0.088 * ((style.sides + 1) as f32 * u - t * 0.41).sin();
            let m = if mirror { -1. } else { 1. };
            at(mid, (m * (cos * x - sin * y), sin * x + cos * y), s)
        };
        for i in 1..256 {
            let c = if mirror {
                gain(p.ink, 0.16)
            } else {
                gain(blend(p.light, p.hot, i as f32 / 255.), 0.09 + 0.15 * a.rms)
            };
            fb.draw_line_aa(
                trace(i - 1),
                trace(i),
                (s * (0.0018 + 0.0006 * a.rms)).max(1.),
                c,
            );
        }
    }
}

fn topology_drift(fb: &mut FrameBuf, style: &TrackStyle, mid: Point, s: f32, a: &Frame, t: f32) {
    const COLS: usize = 48;
    let rows = 12 + 2 * style.density;
    let p = style.palette;
    let mut next = [(0., 0.); COLS];
    for row in 0..rows {
        let z = row as f32 / (rows - 1) as f32;
        let depth = 1. / (style.fov + (1. - z) * (0.95 + style.tilt));
        let old = next;
        let y0 = z * (0.45 + style.tilt * 0.52) - 0.27;
        let scan = (1. - (z - (t * 0.17).fract()).abs() * 11.).max(0.);
        for col in 0..COLS {
            let u = col as f32 / (COLS - 1) as f32;
            let ridge = fbm(
                u * style.sides as f32,
                z * 4.7 - t * 0.65 * style.spin,
                t * 0.2,
            );
            let energy = a.spectrum[col * 63 / (COLS - 1)].sqrt();
            let y = y0 - (ridge * (0.20 + energy * 0.24) + a.bands[1] * 0.05) * depth;
            next[col] = at(mid, ((u - 0.5) * 0.82 * depth, y), s);
            if col > 0 {
                let color = blend(
                    p.ink,
                    p.light,
                    (z * 0.34 + ridge * 0.42 + scan * 0.24).min(1.),
                );
                fb.draw_line_aa(
                    next[col - 1],
                    next[col],
                    (s * (0.001 + 0.001 * scan)).max(0.75),
                    gain(color, 0.14 + scan * 0.37 + z * 0.26 + energy * 0.28),
                );
            }
            if row > 0 && col % style.sides == 0 {
                fb.draw_line_aa(
                    old[col],
                    next[col],
                    (s * 0.001).max(0.7),
                    gain(p.ink, 0.18 + 0.17 * scan),
                );
            }
        }
    }
    let mut prev = at(mid, (-0.35, -0.36), s);
    for (i, &(l, r)) in a.waveform.iter().enumerate() {
        let x = -0.35 + 0.70 * i as f32 / 255.;
        let pos = at(mid, (x, -0.36 + (l + r) * 0.077), s);
        fb.draw_line_aa(
            prev,
            pos,
            (s * 0.0016).max(0.9),
            gain(p.hot, 0.35 + a.bands[3] * 0.34),
        );
        prev = pos;
    }
}

fn project(mid: Point, s: f32, xyz: (f32, f32, f32), angle: f32, tilt: f32, fov: f32) -> Point {
    let (x, y, z) = xyz;
    let (s1, c1) = angle.sin_cos();
    let (s2, c2) = tilt.sin_cos();
    let dx = c1 * x + s1 * z;
    let dz = -s1 * x + c1 * z;
    let dy = c2 * y - s2 * dz;
    let scale = 1. / (fov + s2 * y + c2 * dz);
    at(mid, (dx * scale, dy * scale), s)
}

fn instanced_monolith(
    fb: &mut FrameBuf,
    style: &TrackStyle,
    mid: Point,
    s: f32,
    a: &Frame,
    t: f32,
) {
    let p = style.palette;
    let azimuth = t * 0.47 * style.spin;
    let tilt = style.tilt + (t * 0.31).sin() * 0.16;
    let project = |xyz| project(mid, s, xyz, azimuth, tilt, style.fov);
    let beam = 0.4 + a.flux * 0.8;
    fb.draw_circle_glow(mid, s * 0.31, gain(p.ink, 0.19 + 0.19 * a.bands[0]));
    let layers = style.density + 2;
    for i in (0..layers).rev() {
        let n = style.sides;
        let depth = i as f32 / (layers - 1) as f32;
        let radius = (0.115 + 0.248 * depth) * (1. + 0.14 * a.bands[0]);
        let y = (depth - 0.5) * 0.51;
        let vertex = |j| {
            let (sn, cs) =
                (TAU * j as f32 / n as f32 + i as f32 * (0.27 + (t * 0.42).sin() * 0.18)).sin_cos();
            (cs * radius, y, sn * radius)
        };
        for j in 0..n {
            let v = vertex(j);
            let b = project(v);
            let c = project(vertex(j + 1));
            let color = blend(p.light, p.hot, depth);
            fb.draw_line_aa(
                b,
                c,
                (s * 0.0021).max(1.),
                gain(color, beam * (0.48 + 0.44 * a.bands[i % 5])),
            );
            fb.draw_circle_glow(b, s * 0.011, gain(p.hot, beam));
        }
    }
    for (i, bin) in a.spectrum.iter().enumerate() {
        let angle = TAU * i as f32 / 64.;
        let (sin, cos) = angle.sin_cos();
        let r = 0.35 + 0.04 * a.bands[0];
        let (x, z) = (r * cos, r * sin);
        let v = bin.sqrt();
        let base = project((x, 0.34, z));
        let peak = project((x, 0.34 - 0.23 * v - 0.016, z));
        fb.draw_line_aa(
            base,
            peak,
            (s * (0.0018 + 0.0036 * v)).max(0.9),
            gain(blend(p.ink, p.hot, v), 0.45 + 0.85 * v),
        );
        if i % 4 == 0 {
            let tick = (s * 0.0024).max(1.);
            fb.draw_rect_alpha(
                (base.0 - tick * 0.5, base.1 - tick * 0.5),
                (tick, tick),
                p.hot,
                0.25 + v * 0.5,
            );
        }
    }
    for i in 0..18 {
        let u = i as f32 + t * (0.51 + (i % 3) as f32 * 0.12);
        let (sin, cos) = u.sin_cos();
        let pos = project((0.43 * cos, 0.23 * (u * 0.53).sin(), 0.43 * sin));
        fb.draw_circle_glow(
            pos,
            s * (0.004 + 0.006 * a.flux),
            gain(p.hot, 0.3 + beam * 0.45),
        );
    }
}

fn ferrofluid_field(fb: &mut FrameBuf, style: &TrackStyle, mid: Point, s: f32, a: &Frame, t: f32) {
    let p = style.palette;
    let charge = 0.5 * a.bands[0] + 0.35 * a.bands[1] + 0.15 * a.flux;
    let core = 0.083 + charge * 0.054;
    let radius = (core + 0.025) * s;
    let (cx, cy) = mid;
    let x0 = (cx - radius).floor().max(0.) as usize;
    let x1 = ((cx + radius).ceil() as usize).min(fb.width);
    let y0 = (cy - radius).floor().max(0.) as usize;
    let y1 = ((cy + radius).ceil() as usize).min(fb.height);
    for y in y0..y1 {
        for x in x0..x1 {
            let u = (x as f32 - cx) / s;
            let v = (y as f32 - cy) / s;
            let wave = (u * 29. + v * 70. * style.tilt + t * 1.3).cos();
            let d = (u * u + v * v).sqrt() - core + 0.012 * wave;
            let rim = (1. - d.abs() * 138.).max(0.).powi(2);
            let interior = (-d * 13.).clamp(0., 1.);
            let base = blend(p.ink, p.light, 0.4 + 0.4 * wave);
            let pixel = &mut fb.pixels[y * fb.width + x];
            for k in 0..3 {
                pixel[k] = pixel[k] * (1. - 0.81 * interior)
                    + base[k] * rim * (0.34 + charge)
                    + p.hot[k] * interior * (0.04 + wave.max(0.) * 0.16);
            }
        }
    }
    let rings = 7 + 2 * style.density;
    for i in 0..rings {
        let ring = i as f32 / (rings - 1) as f32;
        let r = core + 0.023 + 0.255 * ring;
        let tint = blend(p.ink, p.light, (1. - ring).powf(0.65));
        let contour = |j: usize| {
            let u = TAU * j as f32 / 144. + 0.12 * t * style.spin;
            let (y, x) = u.sin_cos();
            let z = t * (0.29 + 0.09 * ring);
            let warp = fbm(x * 2.4 + ring * 2., y * 2.4 - ring * 2., z);
            let n = fbm(x * 2. + 2.8 * warp, y * 2. - 2.4 * warp, z + ring);
            let lobes = (style.sides as f32 * u + t * 0.52).cos();
            let r = r
                + (n - 0.55) * (0.105 + 0.045 * charge)
                + a.spectrum[j * 64 / 144] * 0.026
                + lobes * (0.014 + 0.023 * charge);
            (polar(mid, u + 0.15 * warp, r * s), n)
        };
        let (mut prev, _) = contour(0);
        for j in 1..=144 {
            let (pos, n) = contour(j % 144);
            let hot = ((n - 0.56).max(0.) * (2. + charge)).min(1.);
            fb.draw_line_aa(
                prev,
                pos,
                (s * (0.0011 + 0.0016 * hot)).max(0.8),
                gain(blend(tint, p.hot, hot), 0.24 + 0.31 * hot + 0.16 * charge),
            );
            prev = pos;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn album_track_styles_are_stable_and_change_every_preset() {
        let mut palettes = Vec::new();
        for number in 1..=20 {
            let style = TrackStyle::new(Some(number), "Title");
            assert_eq!(style, TrackStyle::new(Some(number), "Title"));
            assert!((3..=8).contains(&style.sides));
            assert!(!palettes.contains(&style.palette));
            palettes.push(style.palette);
        }
        assert_ne!(TrackStyle::new(Some(1), "A"), TrackStyle::new(Some(1), "B"));
        let audio = Frame {
            bands: [0.6; 5],
            ..Frame::default()
        };
        for preset in PATCHES {
            let mut a = FrameBuf::new(144, 256);
            let mut b = FrameBuf::new(144, 256);
            let mut first = Patch::new(preset, "", Some(1));
            let mut second = Patch::new(preset, "", Some(5));
            assert_ne!(
                first.feedback(&audio, 1., 1. / 30.).curl_frequency,
                second.feedback(&audio, 1., 1. / 30.).curl_frequency
            );
            first.draw(&mut a, &audio, 1., 1. / 30.);
            second.draw(&mut b, &audio, 1., 1. / 30.);
            assert_ne!(a.pixels, b.pixels);
        }
    }

    #[test]
    fn presets_render_distinct_frames_and_auto_is_stable() {
        let mut signatures = Vec::new();
        for (index, preset) in PATCHES.into_iter().enumerate() {
            assert_eq!(
                Preset::Auto.resolve(Some(index as u32 + 1), "Title"),
                preset
            );
            let mut fb = FrameBuf::new(144, 256);
            let a = Frame {
                bands: [0.7; 5],
                flux: 0.8,
                spectrum: std::array::from_fn(|i| i as f32 / 64.),
                ..Frame::default()
            };
            Patch::new(preset, "Title", None).draw(&mut fb, &a, 0.25, 1. / 30.);
            let total: f32 = fb.pixels.iter().flatten().sum();
            assert!(total.is_finite() && total > 100.);
            signatures.push(fb.pixels);
        }
        for i in 0..signatures.len() {
            assert!(!signatures[..i].contains(&signatures[i]));
        }
        assert_eq!(
            Preset::Auto.resolve(None, "Title"),
            Preset::Auto.resolve(Some(0), "Title")
        );
    }
}
