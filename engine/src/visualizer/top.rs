use rayon::prelude::*;

pub type Color = [f32; 3];
pub type Point = (f32, f32);

pub struct FrameBuf {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<Color>,
}

impl FrameBuf {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            pixels: vec![[0.; 3]; width * height],
        }
    }

    #[inline]
    fn sample(&self, x: f32, y: f32) -> Color {
        let x = x.clamp(0., (self.width - 1) as f32);
        let y = y.clamp(0., (self.height - 1) as f32);
        let ix = x as usize;
        let iy = y as usize;
        let nx = (ix + 1).min(self.width - 1);
        let ny = (iy + 1).min(self.height - 1);
        let a = self.pixels[iy * self.width + ix];
        let b = self.pixels[iy * self.width + nx];
        let c = self.pixels[ny * self.width + ix];
        let d = self.pixels[ny * self.width + nx];
        let fx = x - ix as f32;
        let fy = y - iy as f32;
        std::array::from_fn(|k| mix(mix(a[k], b[k], fx), mix(c[k], d[k], fx), fy))
    }

    pub fn background(&mut self, color: impl Fn(f32, f32, f32) -> Color + Sync) {
        let (w, h) = (self.width as f32, self.height as f32);
        self.pixels
            .par_chunks_mut(self.width)
            .enumerate()
            .for_each(|(y, row)| {
                let v = y as f32 / h;
                for (x, p) in row.iter_mut().enumerate() {
                    let u = x as f32 / w;
                    let falloff = (1. - 1.5 * (u - 0.5).powi(2) - 2.2 * (v - 0.46).powi(2)).max(0.);
                    let bg = color(u, v, falloff);
                    for i in 0..3 {
                        p[i] += bg[i];
                    }
                }
            });
    }

    #[inline]
    fn add(&mut self, x: i32, y: i32, color: Color, alpha: f32) {
        let p = &mut self.pixels[y as usize * self.width + x as usize];
        for i in 0..3 {
            p[i] += color[i] * alpha;
        }
    }

    fn raster(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        mut draw: impl FnMut(&mut Self, i32, i32),
    ) {
        let (x0, y0) = (x0.floor().max(0.) as i32, y0.floor().max(0.) as i32);
        let x1 = (x1.ceil() as i32).min(self.width as i32);
        let y1 = (y1.ceil() as i32).min(self.height as i32);
        for y in y0..y1 {
            for x in x0..x1 {
                draw(self, x, y);
            }
        }
    }

    pub fn draw_line_aa(&mut self, a: Point, b: Point, width: f32, color: Color) {
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        let span = dx.abs().max(dy.abs());
        let parts = (span / 14.).ceil().max(1.) as usize;
        let r = width * 0.5 + 0.5;
        let inv = (dx * dx + dy * dy).max(1e-8).recip();
        for part in 0..parts {
            let t0 = part as f32 / parts as f32;
            let t1 = (part + 1) as f32 / parts as f32;
            let (x0, x1) = (a.0 + t0 * dx, a.0 + t1 * dx);
            let (y0, y1) = (a.1 + t0 * dy, a.1 + t1 * dy);
            self.raster(
                x0.min(x1) - r,
                y0.min(y1) - r,
                x0.max(x1) + r,
                y0.max(y1) + r,
                |fb, x, y| {
                    let px = x as f32 + 0.5 - a.0;
                    let py = y as f32 + 0.5 - a.1;
                    let t = ((px * dx + py * dy) * inv).clamp(0., 1.);
                    if t < t0 || (part + 1 != parts && t >= t1) {
                        return;
                    }
                    let d = ((px - t * dx).powi(2) + (py - t * dy).powi(2)).sqrt();
                    fb.add(x, y, color, (r - d).clamp(0., 1.));
                },
            );
        }
    }

    pub fn draw_circle_glow(&mut self, p: Point, radius: f32, color: Color) {
        let r = radius.max(0.75);
        self.raster(p.0 - r, p.1 - r, p.0 + r, p.1 + r, |fb, x, y| {
            let d = ((x as f32 + 0.5 - p.0).powi(2) + (y as f32 + 0.5 - p.1).powi(2)) / (r * r);
            fb.add(x, y, color, (1. - d).max(0.).powi(3));
        });
    }

    pub fn draw_ring(&mut self, p: Point, radius: f32, width: f32, color: Color) {
        let edge = width * 0.5 + 0.5;
        let r = radius + edge;
        let inner = (radius - edge).max(0.);
        for y in
            ((p.1 - r).floor().max(0.) as i32)..((p.1 + r).ceil() as i32).min(self.height as i32)
        {
            let dy = y as f32 + 0.5 - p.1;
            let outer_x = (r * r - dy * dy).max(0.).sqrt();
            let inner_x = (inner * inner - dy * dy).max(0.).sqrt();
            let spans = [(-outer_x, -inner_x), (inner_x, outer_x)];
            let whole = [(-outer_x, outer_x)];
            let spans: &[(f32, f32)] = if inner_x > 0. { &spans } else { &whole };
            for &(start, end) in spans {
                for x in ((p.0 + start - 0.5).ceil().max(0.) as i32)
                    ..((p.0 + end - 0.5).floor() as i32 + 1).min(self.width as i32)
                {
                    let dx = x as f32 + 0.5 - p.0;
                    let d = (dx * dx + dy * dy).sqrt();
                    self.add(x, y, color, (edge - (radius - d).abs()).clamp(0., 1.));
                }
            }
        }
    }

    pub fn draw_rect_alpha(&mut self, p: Point, size: Point, color: Color, alpha: f32) {
        let end = (p.0 + size.0, p.1 + size.1);
        self.raster(p.0, p.1, end.0, end.1, |fb, x, y| {
            let (x, y) = (x as f32, y as f32);
            let coverage = ((x + 1.).min(end.0) - x.max(p.0)) * ((y + 1.).min(end.1) - y.max(p.1));
            fb.add(x as i32, y as i32, color, coverage * alpha);
        });
    }
}

pub struct FeedbackTop {
    pub zoom: f32,
    pub rotation: f32,
    pub curl: f32,
    pub curl_frequency: f32,
    pub decay: f32,
}

impl FeedbackTop {
    pub fn apply(&self, previous: &FrameBuf, target: &mut FrameBuf, time: f32) {
        let (cx, cy) = (target.width as f32 * 0.5, target.height as f32 * 0.5);
        let (sin, cos) = self.rotation.sin_cos();
        let (s, c) = (sin / self.zoom, cos / self.zoom);
        let warp = self.curl * cx;
        let t = time * 0.61 * self.curl_frequency;
        let x_warp: Vec<_> = (0..target.width)
            .map(|x| {
                let dx = x as f32 - cx;
                warp * (dx * 4. * self.curl_frequency / cx - t).sin()
            })
            .collect();
        target
            .pixels
            .par_chunks_mut(target.width)
            .enumerate()
            .for_each(|(y, row)| {
                let dy = y as f32 - cy;
                let offset_x = warp * (dy * 6. * self.curl_frequency / cy + t).sin();
                let (x0, y0) = (cx - s * dy + offset_x, cy + c * dy);
                for (x, (pixel, warp_y)) in row.iter_mut().zip(&x_warp).enumerate() {
                    let dx = x as f32 - cx;
                    let sx = x0 + c * dx;
                    let sy = y0 + s * dx + warp_y;
                    *pixel = if sx >= 0.
                        && sy >= 0.
                        && sx < previous.width as f32
                        && sy < previous.height as f32
                    {
                        previous.sample(sx, sy).map(|v| v * self.decay)
                    } else {
                        [0.; 3]
                    };
                }
            });
    }
}

#[inline]
pub fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub fn blend(a: Color, b: Color, t: f32) -> Color {
    std::array::from_fn(|i| mix(a[i], b[i], t))
}

pub fn gain(color: Color, v: f32) -> Color {
    color.map(|x| x * v)
}

#[inline]
pub fn hash(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846ca68b);
    x ^ (x >> 16)
}

#[inline]
pub fn unit(seed: u32) -> f32 {
    (hash(seed) >> 8) as f32 * (1. / 16_777_216.)
}

pub fn value_noise(x: f32, y: f32, z: f32) -> f32 {
    let base = |x: i32, y: i32, z: i32| {
        (x as u32).wrapping_mul(73856093)
            ^ (y as u32).wrapping_mul(19349663)
            ^ (z as u32).wrapping_mul(83492791)
    };
    let smooth = |x: f32| {
        let f = x - x.floor();
        f * f * (3. - 2. * f)
    };
    let (ix, iy, iz) = (x.floor() as i32, y.floor() as i32, z.floor() as i32);
    let (u, v, w) = (smooth(x), smooth(y), smooth(z));
    let at = |x, y, z| unit(base(x, y, z));
    let plane = |z| {
        mix(
            mix(at(ix, iy, z), at(ix + 1, iy, z), u),
            mix(at(ix, iy + 1, z), at(ix + 1, iy + 1, z), u),
            v,
        )
    };
    mix(plane(iz), plane(iz + 1), w)
}

pub fn fbm(x: f32, y: f32, z: f32) -> f32 {
    0.57 * value_noise(x, y, z)
        + 0.29 * value_noise(2.05 * x + 4., 2.05 * y - 7., z * 1.7)
        + 0.14 * value_noise(4.1 * x - 9., 4.1 * y + 3., z * 2.9)
}

pub struct Post {
    highlights: FrameBuf,
    scratch: FrameBuf,
    bloom: FrameBuf,
    transfer: [f32; 4097],
}

impl Post {
    pub fn new(w: usize, h: usize) -> Self {
        let (w, h) = (w.div_ceil(4), h.div_ceil(4));
        Self {
            highlights: FrameBuf::new(w, h),
            scratch: FrameBuf::new(w, h),
            bloom: FrameBuf::new(w, h),
            transfer: std::array::from_fn(|i| {
                let x = i as f32 / 512.;
                let aces = ((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14)).clamp(0., 1.);
                if aces < 0.0031308 {
                    12.92 * aces
                } else {
                    1.055 * aces.powf(1. / 2.4) - 0.055
                }
            }),
        }
    }

    pub fn render(&mut self, current: &FrameBuf, output: &mut [u8], flux: f32, frame: u32) {
        let (w, h) = (current.width, current.height);
        let (bw, bh) = (self.bloom.width, self.bloom.height);
        self.highlights
            .pixels
            .par_chunks_mut(bw)
            .enumerate()
            .for_each(|(by, row)| {
                for (bx, dest) in row.iter_mut().enumerate() {
                    let mut sum = [0.; 3];
                    for y in by * 4..(by * 4 + 4).min(h) {
                        for x in bx * 4..(bx * 4 + 4).min(w) {
                            let c = current.pixels[y * w + x];
                            let hi = c[0].max(c[1]).max(c[2]);
                            let k = (hi - 0.53).max(0.) / hi.max(1e-6);
                            for i in 0..3 {
                                sum[i] += c[i] * k;
                            }
                        }
                    }
                    *dest = gain(sum, 1. / 16.);
                }
            });
        let radius = (bw / 65).max(1) as isize;
        let blur = |src: &FrameBuf, dst: &mut FrameBuf, horizontal: bool| {
            dst.pixels
                .par_chunks_mut(bw)
                .enumerate()
                .for_each(|(y, row)| {
                    for (x, dest) in row.iter_mut().enumerate() {
                        let mut sum = [0.; 3];
                        for offset in -radius..=radius {
                            let sx = (x as isize + if horizontal { offset } else { 0 })
                                .clamp(0, bw as isize - 1)
                                as usize;
                            let sy = (y as isize + if horizontal { 0 } else { offset })
                                .clamp(0, bh as isize - 1)
                                as usize;
                            let p = src.pixels[sy * bw + sx];
                            for i in 0..3 {
                                sum[i] += p[i];
                            }
                        }
                        *dest = gain(sum, 1. / (2 * radius + 1) as f32);
                    }
                });
        };
        blur(&self.highlights, &mut self.scratch, true);
        blur(&self.scratch, &mut self.bloom, false);
        let shift = (0.0013 + flux * 0.0028) * w as f32;
        output
            .par_chunks_mut(w * 3)
            .enumerate()
            .for_each(|(y, row)| {
                let ny = 2. * y as f32 / h as f32 - 1.;
                let scan = if y % 3 == 0 { 0.969 } else { 1. };
                for (x, dest) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                    let nx = 2. * x as f32 / w as f32 - 1.;
                    let fx = x as f32;
                    let dx = nx * shift;
                    let dy = ny * shift;
                    let r = current.sample(fx + dx, y as f32 + dy)[0];
                    let g = current.pixels[y * w + x][1];
                    let b = current.sample(fx - dx, y as f32 - dy)[2];
                    let bloom = self
                        .bloom
                        .sample(fx * 0.25 - 0.375, y as f32 * 0.25 - 0.375);
                    let vignette = (1. - 0.22 * (nx * nx + 0.65 * ny * ny)).max(0.);
                    let grain =
                        (unit((y * w + x) as u32 ^ frame.wrapping_mul(0x9e3779b9)) - 0.5) * 0.034;
                    for (c, value) in [r, g, b].into_iter().enumerate() {
                        let hdr = (value + 0.8 * bloom[c]) * vignette;
                        let index = (hdr.max(0.) * 512.).min(4095.) as usize;
                        let transfer = mix(
                            self.transfer[index],
                            self.transfer[index + 1],
                            (hdr * 512. - index as f32).clamp(0., 1.),
                        );
                        dest[c] = ((transfer * scan + grain).clamp(0., 1.) * 255. + 0.5) as u8;
                    }
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feedback_is_center_relative_and_bilinear() {
        let mut previous = FrameBuf::new(4, 4);
        previous.pixels[2 * 4 + 3] = [4., 2., 0.];
        let mut next = FrameBuf::new(4, 4);
        FeedbackTop {
            zoom: 2.,
            rotation: 0.,
            curl: 0.,
            curl_frequency: 1.,
            decay: 0.5,
        }
        .apply(&previous, &mut next, 0.);
        assert_eq!(next.pixels[2 * 4 + 3], [1., 0.5, 0.]);
    }

    #[test]
    fn bloom_spreads_hdr_light_into_the_surround() {
        let mut framebuffer = FrameBuf::new(32, 48);
        let mut rgb = vec![0; 32 * 48 * 3];
        framebuffer.draw_rect_alpha((12., 20.), (4., 4.), [5., 2., 1.], 1.);
        Post::new(32, 48).render(&framebuffer, &mut rgb, 0., 0);
        assert!(rgb[(21 * 32 + 13) * 3] > 220);
        assert!(rgb[(21 * 32 + 17) * 3] > 20);
        assert!(rgb[0] < 5);
    }
}
