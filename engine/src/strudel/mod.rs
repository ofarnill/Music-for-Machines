use serde::Deserialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drum {
    Bd,
    Sd,
    Lt,
    Ht,
    Ch,
    Oh,
    Cy,
    Cp,
    Rim,
    Click,
    Tick,
    Zap,
    Pop,
}

impl Drum {
    pub fn is_click(self) -> bool {
        matches!(self, Self::Click | Self::Tick | Self::Zap | Self::Pop)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    Drum(Drum),
    Note(u8),
}

impl Sound {
    pub fn parse(word: &str) -> Option<Self> {
        let drum = match word {
            "bd" => Some(Drum::Bd),
            "sd" => Some(Drum::Sd),
            "lt" => Some(Drum::Lt),
            "ht" => Some(Drum::Ht),
            "ch" | "hh" => Some(Drum::Ch),
            "oh" => Some(Drum::Oh),
            "cy" => Some(Drum::Cy),
            "cp" => Some(Drum::Cp),
            "rim" | "rs" => Some(Drum::Rim),
            "click" => Some(Drum::Click),
            "tick" => Some(Drum::Tick),
            "zap" => Some(Drum::Zap),
            "pop" => Some(Drum::Pop),
            _ => None,
        };
        if let Some(drum) = drum {
            return Some(Self::Drum(drum));
        }
        if let Ok(midi) = word.parse::<u8>() {
            return (midi <= 127).then_some(Self::Note(midi));
        }
        let mut chars = word.chars().peekable();
        let mut pitch = match chars.next()? {
            'c' => 0,
            'd' => 2,
            'e' => 4,
            'f' => 5,
            'g' => 7,
            'a' => 9,
            'b' => 11,
            _ => return None,
        };
        match chars.peek() {
            Some('#') => {
                pitch += 1;
                chars.next();
            }
            Some('b') => {
                pitch -= 1;
                chars.next();
            }
            _ => {}
        }
        let octave: i16 = chars.collect::<String>().parse::<i8>().ok()?.into();
        u8::try_from((octave + 1) * 12 + pitch)
            .ok()
            .filter(|&midi| midi <= 127)
            .map(Self::Note)
    }
}

#[derive(Clone, Debug)]
enum Node {
    Atom(Option<Sound>),
    Seq(Vec<(Node, f64)>),
    Alt(Vec<(Node, f64)>),
    Stack(Vec<Node>),
    Repeat(Box<Node>, u32),
    Slow(Box<Node>, u32),
    Meter(Box<Node>, f64),
    Euclid(Box<Node>, Vec<bool>),
    Degrade(Box<Node>, f64),
    Mark(Box<Node>, Step),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Step {
    pub ratchets: u8,
    pub bounce: bool,
    pub reverse: bool,
    pub accent: bool,
    pub slide: bool,
}

#[derive(Debug)]
pub struct Pattern(Node);

struct Parser<'a> {
    rest: &'a str,
    depth: u32,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<char> {
        self.rest.chars().next()
    }

    fn take(&mut self, c: char) -> bool {
        if let Some(rest) = self.rest.strip_prefix(c) {
            self.rest = rest;
            true
        } else {
            false
        }
    }

    fn whitespace(&mut self) {
        self.rest = self.rest.trim_start();
    }

    fn span(&mut self, predicate: impl Fn(char) -> bool) -> &'a str {
        let len = self.rest.find(|c| !predicate(c)).unwrap_or(self.rest.len());
        let (span, rest) = self.rest.split_at(len);
        self.rest = rest;
        span
    }

    fn count(&mut self, allow_zero: bool) -> Result<u32, String> {
        self.whitespace();
        self.span(|c| c.is_ascii_digit())
            .parse::<u32>()
            .ok()
            .filter(|&n| (u32::from(!allow_zero)..=1024).contains(&n))
            .ok_or_else(|| "expected an integer pattern count no greater than 1024".into())
    }

    fn separator(&mut self, c: char) -> Result<(), String> {
        self.whitespace();
        self.take(c)
            .then_some(())
            .ok_or_else(|| format!("expected '{c}'"))
    }

    fn element(&mut self) -> Result<(Node, f64), String> {
        let mut node = if self.take('[') {
            let group = self.group()?;
            self.separator(']')?;
            group
        } else if self.take('<') {
            self.depth += 1;
            let branches = self.sequence()?;
            self.depth -= 1;
            self.separator('>')?;
            Node::Alt(branches)
        } else if self.take('{') {
            self.depth += 1;
            let entries = self.sequence()?;
            self.depth -= 1;
            self.separator('}')?;
            self.separator('%')?;
            let count = self.count(false)?;
            let steps: f64 = entries.iter().map(|(_, weight)| weight).sum();
            Node::Meter(Box::new(Node::Seq(entries)), f64::from(count) / steps)
        } else if self.take('~') {
            Node::Atom(None)
        } else {
            let token = self.span(|c| c.is_ascii_alphanumeric() || c == '#' || c == '-');
            Node::Atom(Some(Sound::parse(token).ok_or_else(|| {
                if token.is_empty() {
                    format!("unexpected token {:?}", self.peek())
                } else {
                    format!("unknown note or drum '{token}'")
                }
            })?))
        };
        let mut weight = 1.0;
        for _ in 0..32 {
            if self.take('*') {
                node = Node::Repeat(Box::new(node), self.count(false)?);
            } else if self.take('/') {
                node = Node::Slow(Box::new(node), self.count(false)?);
            } else if self.take('@') {
                weight = self
                    .span(|c| c.is_ascii_digit() || c == '.')
                    .parse::<f64>()
                    .ok()
                    .filter(|x| (0.015625..=1024.0).contains(x))
                    .ok_or_else(|| "elongation must be between 1/64 and 1024".to_owned())?;
            } else if self.take('?') {
                let amount = self.span(|c| c.is_ascii_digit() || c == '.');
                let chance = if amount.is_empty() {
                    0.5
                } else {
                    amount
                        .parse::<f64>()
                        .ok()
                        .filter(|x| (0.0..=1.0).contains(x))
                        .ok_or_else(|| "degrade amount must be between 0 and 1".to_owned())?
                };
                node = Node::Degrade(Box::new(node), chance);
            } else if self.take('^') {
                let mut step = Step::default();
                if self.take('r') {
                    step.reverse = true;
                } else if self.take('a') {
                    step.accent = true;
                } else if self.take('s') {
                    step.slide = true;
                } else {
                    step.bounce = self.take('b');
                    let count = self.count(false)?;
                    if !(2..=8).contains(&count) {
                        return Err("ratchets must have 2..8 hits".into());
                    }
                    step.ratchets = count as u8;
                }
                node = Node::Mark(Box::new(node), step);
            } else if self.take('(') {
                let pulses = self.count(true)?;
                self.separator(',')?;
                let steps = self.count(false)?;
                self.whitespace();
                let offset = if self.take(',') {
                    self.whitespace();
                    let sign = if self.take('-') { -1 } else { 1 };
                    sign * self.count(true)? as i32
                } else {
                    0
                };
                self.separator(')')?;
                if pulses > steps {
                    return Err("Euclidean pulses cannot exceed steps".into());
                }
                node = Node::Euclid(Box::new(node), euclid(pulses, steps, offset));
            } else {
                return Ok((node, weight));
            }
        }
        Err("too many consecutive pattern modifiers".into())
    }

    fn sequence(&mut self) -> Result<Vec<(Node, f64)>, String> {
        if self.depth > 32 {
            return Err("pattern nesting exceeds 32 levels".into());
        }
        let mut entries = Vec::new();
        loop {
            self.whitespace();
            if matches!(self.peek(), None | Some(']' | '>' | '}' | ',')) {
                break;
            }
            entries.push(self.element()?);
        }
        if entries.is_empty() {
            return Err("empty sequence: use '~' for a rest".into());
        }
        Ok(entries)
    }

    fn group(&mut self) -> Result<Node, String> {
        self.depth += 1;
        let mut branches = vec![Node::Seq(self.sequence()?)];
        while self.take(',') {
            branches.push(Node::Seq(self.sequence()?));
        }
        self.depth -= 1;
        if branches.len() == 1 {
            Ok(branches.pop().unwrap())
        } else {
            Ok(Node::Stack(branches))
        }
    }
}

fn euclid(pulses: u32, steps: u32, offset: i32) -> Vec<bool> {
    if pulses == 0 {
        return vec![false; steps as usize];
    }
    // Bjorklund distributes pulses into runs separated by the rests.
    let mut groups: Vec<Vec<bool>> = vec![vec![true]; pulses as usize];
    groups.resize(steps as usize, vec![false]);
    let mut left = pulses as usize;
    let mut right = (steps - pulses) as usize;
    while right > 1 {
        let n = left.min(right);
        for i in 0..n {
            let tail = std::mem::take(&mut groups[left + i]);
            groups[i].extend(tail);
        }
        groups.drain(left..left + n);
        (left, right) = (n, left.max(right) - n);
    }
    let mut pattern: Vec<_> = groups.into_iter().flatten().collect();
    pattern.rotate_right(offset.rem_euclid(steps as i32) as usize);
    pattern
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    pub sound: Sound,
    pub start: f64,
    pub length: f64,
    pub velocity: f32,
    pub step: Step,
}

#[derive(Clone, Copy, Deserialize, Debug)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Transform {
    Slow {
        factor: f64,
    },
    Fast {
        factor: f64,
    },
    Swing {
        amount: f64,
    },
    SwingMs {
        ms: f64,
    },
    Humanize {
        timing_ms: f64,
        velocity: f64,
    },
    MicroShift {
        ms: f64,
    },
    DegradeBy {
        amount: f64,
    },
    Every {
        cycles: u32,
        transform: BasicTransform,
    },
}

#[derive(Clone, Copy, Deserialize, Debug)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum BasicTransform {
    Slow { factor: f64 },
    Fast { factor: f64 },
    Swing { amount: f64 },
    SwingMs { ms: f64 },
    Humanize { timing_ms: f64, velocity: f64 },
    MicroShift { ms: f64 },
    DegradeBy { amount: f64 },
}

impl From<BasicTransform> for Transform {
    fn from(value: BasicTransform) -> Self {
        match value {
            BasicTransform::Slow { factor } => Self::Slow { factor },
            BasicTransform::Fast { factor } => Self::Fast { factor },
            BasicTransform::Swing { amount } => Self::Swing { amount },
            BasicTransform::SwingMs { ms } => Self::SwingMs { ms },
            BasicTransform::Humanize {
                timing_ms,
                velocity,
            } => Self::Humanize {
                timing_ms,
                velocity,
            },
            BasicTransform::MicroShift { ms } => Self::MicroShift { ms },
            BasicTransform::DegradeBy { amount } => Self::DegradeBy { amount },
        }
    }
}

impl Transform {
    pub fn validate(self) -> bool {
        let unit = |x| (0.0..=1.0).contains(&x);
        match self {
            Self::Slow { factor } | Self::Fast { factor } => (0.0625..=16.0).contains(&factor),
            Self::Swing { amount } => unit(amount),
            Self::SwingMs { ms } => (0.0..=100.0).contains(&ms),
            Self::Humanize {
                timing_ms,
                velocity,
            } => (0.0..=100.0).contains(&timing_ms) && unit(velocity),
            Self::MicroShift { ms } => (-100.0..=100.0).contains(&ms),
            Self::DegradeBy { amount } => unit(amount),
            Self::Every { cycles, transform } => cycles > 0 && Self::from(transform).validate(),
        }
    }

    fn for_cycle(self, cycle: u32) -> Option<Self> {
        match self {
            Self::Every { cycles, transform } => {
                (cycle.checked_rem(cycles) == Some(0)).then(|| transform.into())
            }
            transform => Some(transform),
        }
    }
}

fn hash(mut key: u64) -> u64 {
    key = (key ^ (key >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    key = (key ^ (key >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    key ^ (key >> 31)
}

fn random(key: u64) -> f64 {
    (hash(key) >> 11) as f64 / (1_u64 << 53) as f64
}

struct Query {
    low: f64,
    high: f64,
    sample_at: Option<f64>,
    visits: usize,
    events: Vec<Event>,
}

const EPS: f64 = 1e-10;

impl Query {
    fn covers(&self, start: f64, length: f64) -> bool {
        let end = start + length;
        if let Some(at) = self.sample_at {
            at >= self.low - EPS && at < self.high - EPS && at >= start - EPS && at < end - EPS
        } else {
            start < self.high - EPS && end > self.low + EPS
        }
    }

    fn emit(
        &mut self,
        node: &Node,
        cycle: u32,
        start: f64,
        length: f64,
        seed: u64,
    ) -> Result<(), String> {
        if !self.covers(start, length) {
            return Ok(());
        }
        self.visits += 1;
        if self.visits > 65_536 {
            return Err("pattern exceeds the per-cycle expansion limit".into());
        }
        match node {
            Node::Atom(Some(sound)) if self.sample_at.is_some() || start >= self.low - EPS => {
                self.events.push(Event {
                    sound: *sound,
                    start,
                    length,
                    velocity: 1.0,
                    step: Step::default(),
                })
            }
            Node::Atom(_) => {}
            Node::Seq(entries) => {
                let unit = length / entries.iter().map(|(_, w)| w).sum::<f64>();
                let mut offset = 0.0;
                for (i, (child, weight)) in entries.iter().enumerate() {
                    self.emit(
                        child,
                        cycle,
                        start + offset * unit,
                        weight * unit,
                        hash(seed ^ i as u64),
                    )?;
                    offset += weight;
                }
            }
            Node::Alt(children) => {
                let bounds = (self.low, self.high);
                self.low = self.low.max(start);
                self.high = self.high.min(start + length);
                let period = children.iter().map(|(_, weight)| weight).sum::<f64>();
                let local = f64::from(cycle);
                for index in (local / period).floor() as u32..((local + 1.0) / period).ceil() as u32
                {
                    let mut position = f64::from(index) * period - local;
                    for (i, (child, weight)) in children.iter().enumerate() {
                        self.emit(
                            child,
                            index,
                            start + position * length,
                            weight * length,
                            hash(seed ^ i as u64 ^ hash(u64::from(index))),
                        )?;
                        position += weight;
                    }
                }
                (self.low, self.high) = bounds;
            }
            Node::Stack(children) => {
                for (i, child) in children.iter().enumerate() {
                    self.emit(child, cycle, start, length, hash(seed ^ i as u64))?;
                }
            }
            Node::Repeat(child, count) => {
                let unit = length / f64::from(*count);
                for i in 0..*count {
                    self.emit(
                        child,
                        cycle.wrapping_mul(*count).wrapping_add(i),
                        start + f64::from(i) * unit,
                        unit,
                        hash(seed ^ u64::from(i)),
                    )?;
                }
            }
            Node::Slow(child, count) => {
                let offset = f64::from(cycle % count);
                // Restrict a stretched child to this occurrence's slot in its parent.
                let bounds = (self.low, self.high);
                self.low = self.low.max(start);
                self.high = self.high.min(start + length);
                self.emit(
                    child,
                    cycle / count,
                    start - length * offset,
                    length * f64::from(*count),
                    seed,
                )?;
                (self.low, self.high) = bounds;
            }
            Node::Meter(child, rate) => {
                let bounds = (self.low, self.high);
                self.low = self.low.max(start);
                self.high = self.high.min(start + length);
                let local = f64::from(cycle);
                for index in (local * rate).floor() as u32..((local + 1.0) * rate).ceil() as u32 {
                    let position = f64::from(index) / rate - local;
                    self.emit(
                        child,
                        index,
                        start + position * length,
                        length / rate,
                        hash(seed ^ u64::from(index)),
                    )?;
                }
                (self.low, self.high) = bounds;
            }
            Node::Euclid(child, slots) => {
                let unit = length / slots.len() as f64;
                for (i, &hit) in slots.iter().enumerate() {
                    let beat = start + i as f64 * unit;
                    if hit
                        && self.covers(beat, unit)
                        && (self.sample_at.is_some() || beat >= self.low - EPS)
                    {
                        let bounds = (self.low, self.high, self.sample_at);
                        let first = self.events.len();
                        (self.low, self.high, self.sample_at) = (start, start + length, Some(beat));
                        self.emit(child, cycle, start, length, seed)?;
                        (self.low, self.high, self.sample_at) = bounds;
                        for event in &mut self.events[first..] {
                            event.start = beat;
                            event.length = unit;
                        }
                    }
                }
            }
            Node::Degrade(child, chance) => {
                let first = self.events.len();
                self.emit(child, cycle, start, length, hash(seed))?;
                let mut index = first;
                while index < self.events.len() {
                    if random(seed ^ self.events[index].start.to_bits()) < *chance {
                        self.events.swap_remove(index);
                    } else {
                        index += 1;
                    }
                }
            }
            Node::Mark(child, step) => {
                let first = self.events.len();
                self.emit(child, cycle, start, length, seed)?;
                for event in &mut self.events[first..] {
                    if step.ratchets != 0 {
                        event.step.ratchets = step.ratchets;
                        event.step.bounce = step.bounce;
                    }
                    event.step.reverse |= step.reverse;
                    event.step.accent |= step.accent;
                    event.step.slide |= step.slide;
                }
            }
        }
        Ok(())
    }
}

impl Pattern {
    pub fn parse(source: &str) -> Result<Self, String> {
        let mut parser = Parser {
            rest: source,
            depth: 0,
        };
        let pattern = parser.group()?;
        if let Some(token) = parser.peek() {
            return Err(format!("unexpected token '{token}'"));
        }
        Ok(Self(pattern))
    }

    pub fn sounds(&self) -> impl Iterator<Item = Sound> {
        fn collect(node: &Node, sounds: &mut Vec<Sound>) {
            match node {
                Node::Atom(sound) => sounds.extend(*sound),
                Node::Seq(nodes) | Node::Alt(nodes) => {
                    nodes.iter().for_each(|(node, _)| collect(node, sounds))
                }
                Node::Stack(nodes) => nodes.iter().for_each(|node| collect(node, sounds)),
                Node::Repeat(node, _)
                | Node::Slow(node, _)
                | Node::Meter(node, _)
                | Node::Euclid(node, _)
                | Node::Mark(node, _)
                | Node::Degrade(node, _) => collect(node, sounds),
            }
        }
        let mut sounds = Vec::new();
        collect(&self.0, &mut sounds);
        sounds.into_iter()
    }

    pub fn events(
        &self,
        cycle: u32,
        seconds_per_cycle: f64,
        seed: u64,
        transforms: &[Transform],
    ) -> Result<Vec<Event>, String> {
        let active: Vec<_> = transforms
            .iter()
            .filter_map(|t| t.for_cycle(cycle))
            .collect();
        let rate = active.iter().fold(1.0, |rate, t| match t {
            Transform::Fast { factor } => rate * factor,
            Transform::Slow { factor } => rate / factor,
            _ => rate,
        });
        if !(0.015625..=64.0).contains(&rate) {
            return Err("combined pattern rate must be between 1/64 and 64".into());
        }
        let low = f64::from(cycle);
        let high = low + 1.0;
        let mut query = Query {
            low,
            high,
            sample_at: None,
            visits: 0,
            events: Vec::new(),
        };
        for index in (low * rate).floor() as u32..(high * rate).ceil() as u32 {
            query.emit(
                &self.0,
                index,
                f64::from(index) / rate,
                1.0 / rate,
                hash(seed ^ u64::from(index)),
            )?;
        }
        let mut events = query.events;
        for (stage, transform) in active.iter().enumerate() {
            let mut i = 0;
            events.retain_mut(|event| {
                let key = hash(seed ^ u64::from(cycle)) ^ hash(i) ^ hash(stage as u64);
                i += 1;
                match *transform {
                    Transform::Swing { amount } => {
                        let step = 1.0 / 8.0;
                        let phase = event.start.rem_euclid(2.0 * step);
                        let offset = (step - (phase - step).abs()) * amount * 0.5;
                        event.start += offset;
                    }
                    Transform::SwingMs { ms } => {
                        let eighth = event.start * 8.0;
                        let grid = eighth.round();
                        if (eighth - grid).abs() < 1e-6 && grid.rem_euclid(2.0) == 1.0 {
                            event.start += ms / (1000.0 * seconds_per_cycle);
                        }
                    }
                    Transform::Humanize {
                        timing_ms,
                        velocity,
                    } => {
                        event.start +=
                            (random(key) * 2.0 - 1.0) * timing_ms / (1000.0 * seconds_per_cycle);
                        event.velocity *= (1.0 - random(key ^ 0xa3) * velocity) as f32;
                    }
                    Transform::MicroShift { ms } => {
                        event.start += ms / (1000.0 * seconds_per_cycle)
                    }
                    Transform::DegradeBy { amount } => return random(key) >= amount,
                    _ => {}
                }
                true
            });
        }
        events.sort_by(|a, b| a.start.total_cmp(&b.start));
        Ok(events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn events(source: &str, cycle: u32) -> Vec<Event> {
        Pattern::parse(source)
            .unwrap()
            .events(cycle, 2.0, 42, &[])
            .unwrap()
    }

    #[test]
    fn parses_weighted_nested_sequences_and_stacks() {
        let hits = events("bd@2 [ch ~] [c3,eb3,g#3]", 0);
        assert_eq!(hits.len(), 5);
        assert_eq!(hits[0].length, 0.5);
        assert_eq!(hits[1].length, 0.125);
        assert_eq!(hits[2].start, 0.75);
        assert_eq!(hits[3].sound, Sound::Note(51));
        assert_eq!(hits[4].sound, Sound::Note(56));
        assert!(events("~", 0).is_empty());
    }

    #[test]
    fn alternates_repeats_and_slows() {
        assert_eq!(events("<c3 60 g3>", 1)[0].sound, Sound::Note(60));
        assert_eq!(events("[c3 eb3]/2", 1)[0].sound, Sound::Note(51));
        assert!(events("bd/2", 1).is_empty());
        assert_eq!(events("bd*4", 0)[3].start, 0.75);
        let weighted = "<bd@1.5 sd>";
        assert_eq!(events(weighted, 0)[0].length, 1.5);
        assert_eq!(events(weighted, 1)[0].start, 1.5);
        assert_eq!(events(weighted, 2)[0].start, 2.5);
        assert_eq!(events("<c3 eb3>*2", 2)[1].sound, Sound::Note(51));
    }

    #[test]
    fn meter_keeps_phase_and_millisecond_swing_targets_only_eighth_offbeats() {
        let starts: Vec<_> = (0..8)
            .flat_map(|cycle| events("{rs ~ ~ rs ~ ~ ~}%16", cycle))
            .map(|event| (16.0 * event.start).round() as usize)
            .collect();
        assert_eq!(
            starts,
            (0..128)
                .filter(|step| matches!(step % 7, 0 | 3))
                .collect::<Vec<_>>()
        );
        assert!(events("{~ ~ ~}%16", 1).is_empty());
        for bad in ["{rs ~ ~}", "{}%16", "{rs ~}%0"] {
            assert!(Pattern::parse(bad).is_err());
        }
        let eighths = Pattern::parse("hh*8")
            .unwrap()
            .events(0, 2.0, 42, &[Transform::SwingMs { ms: 14.0 }])
            .unwrap();
        assert!((eighths[1].start - 0.132).abs() < 1e-9);
        assert_eq!(eighths[2].start, 0.25);
        let triplets = Pattern::parse("hh*12")
            .unwrap()
            .events(0, 2.0, 42, &[Transform::SwingMs { ms: 14.0 }])
            .unwrap();
        assert_eq!(triplets, events("hh*12", 0));
    }

    #[test]
    fn euclidean_rotation_and_edges() {
        let hits = |pattern| {
            events(pattern, 0)
                .into_iter()
                .map(|e| e.start)
                .collect::<Vec<_>>()
        };
        assert_eq!(hits("bd(3,8)"), [0.0, 0.375, 0.75]);
        assert_eq!(hits("bd(3,8,1)"), [0.125, 0.5, 0.875]);
        assert!(hits("ch(0,8)").is_empty());
        assert_eq!(hits("ch(8,8)").len(), 8);
        let sequence = events("[bd sd](3,8)", 0);
        assert_eq!(
            sequence.iter().map(|event| event.sound).collect::<Vec<_>>(),
            [
                Sound::Drum(Drum::Bd),
                Sound::Drum(Drum::Bd),
                Sound::Drum(Drum::Sd)
            ]
        );
    }

    #[test]
    fn degradation_and_groove_are_deterministic() {
        assert_eq!(events("ch*16?", 1), events("ch*16?", 1));
        assert!(events("ch?1", 0).is_empty());
        assert_eq!(events("ch?0", 0).len(), 1);
        let pattern = Pattern::parse("bd ch").unwrap();
        let transform = Transform::Every {
            cycles: 2,
            transform: BasicTransform::Fast { factor: 2.0 },
        };
        assert_eq!(pattern.events(0, 2.0, 42, &[transform]).unwrap().len(), 4);
        assert_eq!(pattern.events(1, 2.0, 42, &[transform]).unwrap().len(), 2);
    }

    #[test]
    fn rejects_malformed_patterns() {
        for bad in [
            "", "[]", "bd(9,8)", "[c3", "bd/0", "ch?1.2", "snare", "128", "c3>",
        ] {
            assert!(Pattern::parse(bad).is_err(), "{bad}");
        }
        assert!(Pattern::parse("bd*1024*1024")
            .unwrap()
            .events(0, 2.0, 0, &[])
            .is_err());
    }
}
