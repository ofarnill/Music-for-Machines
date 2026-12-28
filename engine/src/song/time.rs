#[derive(Clone, Copy)]
pub(super) struct Tempo {
    pub cycle: f64,
    pub seconds: f64,
    pub length: f64,
    beat_seconds: f64,
    bpm: f64,
    slope: f64,
}

impl Tempo {
    pub fn new(cycle: u32, seconds: f64, length: u32, beats: f64, start: f32, end: f32) -> Self {
        let bpm = f64::from(start);
        let length = f64::from(length);
        Self {
            cycle: f64::from(cycle),
            seconds,
            length,
            beat_seconds: beats * 60.0,
            bpm,
            slope: (f64::from(end) - bpm) / length,
        }
    }

    pub fn at(self, cycle: f64) -> f64 {
        let x = cycle - self.cycle;
        let in_ramp = x.clamp(0.0, self.length);
        if self.slope == 0.0 {
            return self.seconds + x * self.beat_seconds / self.bpm;
        }
        let elapsed = self.beat_seconds / self.slope * (self.slope * in_ramp / self.bpm).ln_1p();
        let excess = x - in_ramp;
        self.seconds + elapsed + excess * self.beat_seconds / (self.bpm + self.slope * in_ramp)
    }

    pub fn cycle_at(self, seconds: f64) -> f64 {
        let elapsed = seconds - self.seconds;
        if self.slope == 0.0 {
            return self.cycle + elapsed * self.bpm / self.beat_seconds;
        }
        let end = self.at(self.cycle + self.length);
        if seconds >= end {
            return self.cycle
                + self.length
                + (seconds - end) * (self.bpm + self.slope * self.length) / self.beat_seconds;
        }
        if elapsed <= 0.0 {
            return self.cycle + elapsed * self.bpm / self.beat_seconds;
        }
        self.cycle + self.bpm / self.slope * (elapsed * self.slope / self.beat_seconds).exp_m1()
    }
}
