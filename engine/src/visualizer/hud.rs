use super::chop::Frame;

pub(crate) fn glyph(c: char) -> [u8; 7] {
    match c {
        'A' => [14, 17, 17, 31, 17, 17, 17],
        'B' => [30, 17, 17, 30, 17, 17, 30],
        'C' => [14, 17, 16, 16, 16, 17, 14],
        'D' => [30, 17, 17, 17, 17, 17, 30],
        'E' => [31, 16, 16, 30, 16, 16, 31],
        'F' => [31, 16, 16, 30, 16, 16, 16],
        'G' => [14, 17, 16, 23, 17, 17, 15],
        'H' => [17, 17, 17, 31, 17, 17, 17],
        'I' => [31, 4, 4, 4, 4, 4, 31],
        'J' => [7, 2, 2, 2, 18, 18, 12],
        'K' => [17, 18, 20, 24, 20, 18, 17],
        'L' => [16, 16, 16, 16, 16, 16, 31],
        'M' => [17, 27, 21, 21, 17, 17, 17],
        'N' => [17, 25, 21, 19, 17, 17, 17],
        'O' => [14, 17, 17, 17, 17, 17, 14],
        'P' => [30, 17, 17, 30, 16, 16, 16],
        'Q' => [14, 17, 17, 17, 21, 18, 13],
        'R' => [30, 17, 17, 30, 20, 18, 17],
        'S' => [15, 16, 16, 14, 1, 1, 30],
        'T' => [31, 4, 4, 4, 4, 4, 4],
        'U' => [17, 17, 17, 17, 17, 17, 14],
        'V' => [17, 17, 17, 17, 17, 10, 4],
        'W' => [17, 17, 17, 21, 21, 27, 17],
        'X' => [17, 17, 10, 4, 10, 17, 17],
        'Y' => [17, 17, 10, 4, 4, 4, 4],
        'Z' => [31, 1, 2, 4, 8, 16, 31],
        '0' => [14, 17, 19, 21, 25, 17, 14],
        '1' => [4, 12, 4, 4, 4, 4, 14],
        '2' => [14, 17, 1, 6, 8, 16, 31],
        '3' => [30, 1, 1, 14, 1, 1, 30],
        '4' => [2, 6, 10, 18, 31, 2, 2],
        '5' => [31, 16, 16, 30, 1, 1, 30],
        '6' => [14, 16, 16, 30, 17, 17, 14],
        '7' => [31, 1, 2, 4, 8, 8, 8],
        '8' => [14, 17, 17, 14, 17, 17, 14],
        '9' => [14, 17, 17, 15, 1, 1, 14],
        '&' => [12, 18, 20, 8, 21, 18, 13],
        '(' => [2, 4, 8, 8, 8, 4, 2],
        ')' => [8, 4, 2, 2, 2, 4, 8],
        '/' => [1, 1, 2, 4, 8, 16, 16],
        '-' | '–' | '—' => [0, 0, 0, 31, 0, 0, 0],
        '_' => [0, 0, 0, 0, 0, 0, 31],
        ':' => [0, 6, 6, 0, 6, 6, 0],
        '.' => [0, 0, 0, 0, 0, 4, 4],
        '\'' | '’' => [6, 6, 4, 0, 0, 0, 0],
        ' ' => [0; 7],
        _ => [14, 17, 1, 2, 4, 0, 4],
    }
}

pub struct Hud {
    header: String,
    title: String,
    metadata: String,
    color: [u8; 3],
}

struct Canvas<'a> {
    rgb: &'a mut [u8],
    w: usize,
    h: usize,
    right: usize,
    color: [u8; 3],
}

impl Canvas<'_> {
    fn rect(&mut self, x: usize, y: usize, w: usize, h: usize, alpha: u16) {
        for j in y..(y + h).min(self.h) {
            for i in x..(x + w).min(self.right) {
                let pixel = &mut self.rgb[(j * self.w + i) * 3..][..3];
                for (d, s) in pixel.iter_mut().zip(self.color) {
                    *d = ((u16::from(*d) * (255 - alpha) + u16::from(s) * alpha + 127) / 255) as u8;
                }
            }
        }
    }

    fn text(&mut self, x: usize, y: usize, text: &str, size: usize, alpha: u16) {
        for (i, c) in text.chars().enumerate() {
            let x = x + i * 6 * size;
            if x + 5 * size > self.right {
                break;
            }
            for (j, row) in glyph(c).into_iter().enumerate() {
                for k in 0..5 {
                    if row & (16 >> k) != 0 {
                        self.rect(x + k * size, y + j * size, size, size, alpha);
                    }
                }
            }
        }
    }
}

impl Hud {
    pub fn new(album: &str, title: &str, artist: &str, number: Option<u32>, id: &str) -> Self {
        let track = number.map_or_else(|| "--".into(), |n| format!("{n:02}"));
        let artist = if artist.is_empty() {
            String::new()
        } else {
            format!("{artist} / ")
        };
        Self {
            header: format!("{album} // TRACK {track}").to_uppercase(),
            title: title.to_uppercase(),
            metadata: format!("{artist}{id}").to_uppercase(),
            color: [218, 226, 234],
        }
    }

    pub fn draw(&self, rgb: &mut [u8], w: usize, h: usize, audio: &Frame, frame: usize, fps: u32) {
        if w < 96 || h < 260 {
            return;
        }
        let x = w * 8 / 100;
        let y = h * 12 / 100;
        let right = w * 82 / 100;
        let s = ((right - x) / (6 * 31)).min(h / 430).max(1);
        let title_s = (s * 2)
            .min((right - x) / (6 * self.title.chars().count().max(1)))
            .max(s);
        let mut canvas = Canvas {
            rgb,
            w,
            h,
            right,
            color: self.color,
        };
        canvas.text(x, y, &self.header, s, 167);
        canvas.rect(x, y + 10 * s, (right - x) / 4, s, 78);
        canvas.text(x, y + 15 * s, &self.title, title_s, 219);
        canvas.text(x, y + 19 * s + 7 * title_s, &self.metadata, s, 124);

        let meter_y = h * 75 / 100;
        for (i, band) in audio.bands.iter().enumerate() {
            let col = x + i * 7 * s;
            let steps = (band * 6.).round() as usize;
            for j in 0..6 {
                canvas.rect(
                    col,
                    meter_y.saturating_sub(j * 3 * s),
                    s * 5,
                    s * 2,
                    if j < steps { 142 + 8 * j as u16 } else { 34 },
                );
            }
        }
        let seconds = frame / fps as usize;
        let time = format!(
            "{:02}:{:02}.{:02}",
            seconds / 60,
            seconds % 60,
            frame % fps as usize
        );
        canvas.text(x, meter_y + 6 * s, &time, s, 161);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_punctuation_has_a_distinct_readable_glyph() {
        for mark in ['\'', '’', ':', '/', '(', ')'] {
            assert_ne!(glyph(mark), glyph('?'));
            assert_ne!(glyph(mark), glyph(' '));
        }
        assert_eq!(glyph('\''), glyph('’'));
    }

    #[test]
    fn telemetry_does_not_draw_in_platform_margins() {
        let hud = Hud::new(
            "Oxide & Telemetry",
            "Track title",
            "",
            Some(8),
            "01 / XY OXIDE",
        );
        let mut pixels = vec![0; 360 * 640 * 3];
        hud.draw(&mut pixels, 360, 640, &Frame::default(), 1943, 30);
        assert!(pixels
            .as_chunks::<{ 360 * 3 }>()
            .0
            .iter()
            .enumerate()
            .all(|(y, row)| {
                row.as_chunks::<3>().0.iter().enumerate().all(|(x, p)| {
                    *p == [0; 3] || ((28..295).contains(&x) && (76..512).contains(&y))
                })
            }));
        assert!(pixels.iter().any(|&p| p > 150));
    }
}
