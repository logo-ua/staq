//! Compression the way RAR 5 has it: what repeats is told by how far back and how
//! long it is, the last four distances stay at hand, and the codes for all that are
//! made anew for every block.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;

/// Bytes, a filter, the same again, one of the last four distances, new matches.
const MAIN: usize = 306;
const CHANGE: usize = 256;
const SAME: usize = 257;
const LAST: usize = 258;
const NEW: usize = 262;
/// Distances, their lowest four bits, and lengths at one of the last distances.
const FAR: usize = 64;
const LOW: usize = 16;
const AGAIN: usize = 44;
const ALL: usize = MAIN + FAR + LOW + AGAIN;
const LONGEST: usize = 4097;
/// Bits in a block, so that nobody has to hold too much of it at once.
const BIGGEST: usize = 1 << 19;

/// What is weighed at once, and what is packed independently of its neighbours.
const PART: usize = 1 << 15;
pub const SEGMENT: usize = 1 << 19;
/// Places this close are looked up apart from the others.
pub const NEAR: usize = 1 << 18;

/// How hard to look for what repeats.
#[derive(Clone, Copy)]
pub struct Effort {
    /// How far back a match may be.
    pub window: usize,
    /// How many places to try among the close ones and among all.
    near: usize,
    far: usize,
    /// A match of this length needs no better one.
    enough: usize,
    /// How often to weigh all the ways through the data; 0 takes what looks good.
    rounds: usize,
}

impl Effort {
    pub const FAST: Self = Self { window: 8 << 20, near: 4, far: 1, enough: 32, rounds: 0 };
    pub const NORMAL: Self = Self { window: 32 << 20, near: 16, far: 3, enough: 64, rounds: 1 };
    pub const BEST: Self = Self { window: 64 << 20, near: 48, far: 16, enough: 128, rounds: 2 };
}

// -------------------------------------------------------------------- numbers and their slots

/// The slot of a length without its two bytes that go without saying, and how many
/// bits follow.
fn length_slot(l: u32) -> (usize, u32) {
    if l < 8 {
        return (l as usize, 0);
    }
    let bits = l.ilog2() - 2;
    ((bits * 4 + 4 + (l >> bits & 3)) as usize, bits)
}

fn distance_slot(d: u32) -> (usize, u32) {
    if d < 4 {
        return (d as usize, 0);
    }
    let bits = d.ilog2() - 1;
    ((bits * 2 + 2 + (d >> bits & 1)) as usize, bits)
}

/// Far matches are never short, so their lengths are told as less.
fn less(distance: u32) -> u32 {
    (distance > 0x100) as u32 + (distance > 0x2000) as u32 + (distance > 0x40000) as u32
}

// -------------------------------------------------------------------- steps through the data

#[derive(Clone, Copy, Default)]
struct Step {
    /// 0 is a byte, 1 to 4 one of the last distances, 5 the same again, and any more
    /// a new distance plus 5.
    how: u32,
    len: u32,
}
const AGAIN_SAME: u32 = 5;
/// From here on it is not a step, but tells how the next `len` bytes were changed.
const CHANGES: u32 = u32::MAX - 32;

/// What the reader of an archive remembers from one step to the next.
#[derive(Clone, Copy, Default)]
struct State {
    last: [u32; 4],
    len: u32,
}

impl State {
    fn after(mut self, step: Step) -> Self {
        match step.how {
            0 | AGAIN_SAME => {}
            how @ 1..5 => {
                self.last[..how as usize].rotate_right(1);
                self.len = step.len;
            }
            how => {
                self.last = [how - AGAIN_SAME, self.last[0], self.last[1], self.last[2]];
                self.len = step.len;
            }
        }
        self
    }
}

// -------------------------------------------------------------------- counting and weighing

#[derive(Clone)]
struct Counts([u32; ALL]);

impl Counts {
    fn add(&mut self, step: Step, byte: u8) {
        let n = &mut self.0;
        match step.how {
            0 => n[byte as usize] += 1,
            AGAIN_SAME => n[SAME] += 1,
            how @ 1..5 => {
                n[LAST + how as usize - 1] += 1;
                n[MAIN + FAR + LOW + length_slot(step.len - 2).0] += 1;
            }
            how => {
                let distance = how - AGAIN_SAME;
                n[NEW + length_slot(step.len - 2 - less(distance)).0] += 1;
                let (slot, bits) = distance_slot(distance - 1);
                n[MAIN + slot] += 1;
                if bits >= 4 {
                    n[MAIN + FAR + (distance - 1 & 15) as usize] += 1;
                }
            }
        }
    }
    fn join(&mut self, other: &Self) {
        self.0.iter_mut().zip(&other.0).for_each(|(a, b)| *a += b);
    }
}

/// What a step will cost, in 64ths of a bit, judging by what was usual so far.
struct Costs {
    main: [u32; MAIN],
    far: [u32; FAR],
    low: [u32; LOW],
    /// By length: new matches near by, and at one of the last distances.
    new: Vec<u32>,
    again: Vec<u32>,
}

impl Costs {
    fn new(counts: &Counts) -> Self {
        fn weigh<const N: usize>(counts: &[u32], bits: impl Fn(usize) -> u32) -> [u32; N] {
            let all = counts.iter().sum::<u32>() as f32 + N as f32 * 0.4;
            std::array::from_fn(|i| ((all / (counts[i] as f32 + 0.4)).log2() * 64.0).clamp(24.0, 1200.0) as u32 + bits(i) * 64)
        }
        let c = &counts.0;
        let raw = |slot: usize| if slot < 4 { 0 } else { slot as u32 / 2 - 1 };
        let main: [u32; MAIN] = weigh(&c[..MAIN], |_| 0);
        let again: [u32; AGAIN] = weigh(&c[MAIN + FAR + LOW..], |_| 0);
        let by_length = |of: &[u32]| {
            (0..=LONGEST as u32)
                .map(|l| {
                    let (slot, bits) = length_slot(l.saturating_sub(2));
                    of[slot] + bits * 64
                })
                .collect()
        };
        Self {
            far: weigh(&c[MAIN..MAIN + FAR], |s| raw(s).saturating_sub(if raw(s) >= 4 { 4 } else { 0 })),
            low: weigh(&c[MAIN + FAR..MAIN + FAR + LOW], |_| 0),
            new: by_length(&main[NEW..]),
            again: by_length(&again),
            main,
        }
    }
    fn distance(&self, distance: u32) -> u32 {
        let (slot, bits) = distance_slot(distance - 1);
        self.far[slot] + if bits >= 4 { self.low[(distance - 1 & 15) as usize] } else { 0 }
    }
}

// -------------------------------------------------------------------- finding what repeats

fn word(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(data[at..at + 4].try_into().unwrap())
}
fn long(data: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(data[at..at + 8].try_into().unwrap())
}

/// How many bytes are the same in both places, up to `most`.
fn common(data: &[u8], a: usize, b: usize, most: usize) -> usize {
    let (x, y) = (&data[a..a + most], &data[b..b + most]);
    let mut n = 0;
    for (p, q) in x.chunks_exact(8).zip(y.chunks_exact(8)) {
        let other = u64::from_le_bytes(p.try_into().unwrap()) ^ u64::from_le_bytes(q.try_into().unwrap());
        if other != 0 {
            return n + other.trailing_zeros() as usize / 8;
        }
        n += 8;
    }
    n + x[n..].iter().zip(&y[n..]).take_while(|(p, q)| p == q).count()
}

/// For every place of the window, how far back the same six bytes were seen.
pub struct Links {
    back: Vec<AtomicU32>,
    heads: Vec<u32>,
}

impl Links {
    pub fn new(size: usize) -> Self {
        let mut back = Vec::new();
        back.resize_with(size, Default::default);
        Self { back, heads: vec![0; (size / 2).next_power_of_two().clamp(1 << 12, 1 << 22)] }
    }

    /// The first `by` bytes of the window are gone, and the others moved up.
    pub fn slide(&mut self, by: usize, len: usize) {
        for i in by..len {
            self.back[i - by].store(self.back[i].load(Relaxed), Relaxed);
        }
        self.heads.iter_mut().for_each(|h| *h = h.saturating_sub(by as u32));
    }

    /// Looks up the places from `start` to the end; nothing before `low` counts.
    pub fn add(&mut self, data: &[u8], low: usize, start: usize, threads: usize) {
        let end = data.len().saturating_sub(7);
        let shift = 64 - self.heads.len().trailing_zeros();
        // every thread has its own part of the table
        let share = self.heads.len() / threads.next_power_of_two();
        let (parts, back) = (share.trailing_zeros(), &self.back);
        std::thread::scope(|s| {
            for (i, heads) in self.heads.chunks_mut(share).enumerate() {
                s.spawn(move || {
                    for at in start..end {
                        let hash = ((long(data, at) << 16).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> shift) as usize;
                        if hash >> parts == i {
                            let head = &mut heads[hash & (share - 1)];
                            back[at].store(if *head as usize > low { at as u32 + 1 - *head } else { 0 }, Relaxed);
                            *head = at as u32 + 1;
                        }
                    }
                });
            }
        });
        // the last bytes are too few to be looked up
        self.back[start.max(end)..data.len()].iter().for_each(|b| b.store(0, Relaxed));
    }
}

/// A piece of the window to be packed on its own.
pub struct Job {
    /// Where the file begins, or the window.
    pub low: usize,
    pub start: usize,
    pub end: usize,
    /// The file ends here.
    pub last: bool,
    /// How its parts were changed to repeat more: the first one, how many, and how.
    changes: Vec<(usize, usize, Change)>,
}

impl Job {
    pub fn new(low: usize, start: usize, end: usize, last: bool) -> Self {
        Self { low, start, end, last, changes: Vec::new() }
    }

    /// What was changed can only be undone when all of it is there, so the reader
    /// needs a window with plenty of room for it.
    pub fn window(&self) -> usize {
        self.changes.iter().map(|c| c.1 * PART * 4).max().unwrap_or(0)
    }
}

/// What the reader has to undo when a piece is unpacked.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Change {
    Not,
    /// Calls and jumps in programs tell where they lead, not how far away that is.
    Calls,
    /// Bytes tell how much they differ from the ones so many places before.
    Delta(usize),
}

impl Change {
    fn sign(self) -> u32 {
        match self {
            Self::Delta(step) => CHANGES + step as u32,
            _ => CHANGES,
        }
    }

    fn make(self, data: &mut [u8], at: u64) {
        match self {
            Self::Not => {}
            Self::Calls => {
                const ALL: i64 = 1 << 24;
                let mut i = 0;
                while i + 4 < data.len() {
                    i += 1;
                    if data[i - 1] & 0xfe == 0xe8 {
                        let here = (at as i64 + i as i64) % ALL;
                        let far = word(data, i) as i32 as i64;
                        let place = match far + here {
                            0..ALL => far + here,
                            _ if (0..ALL).contains(&far) => far - ALL,
                            _ => far,
                        };
                        data[i..i + 4].copy_from_slice(&(place as i32).to_le_bytes());
                        i += 4;
                    }
                }
            }
            Self::Delta(step) => {
                let mut to = Vec::with_capacity(data.len());
                for channel in 0..step {
                    let mut before = 0u8;
                    for b in data[channel.min(data.len())..].iter().step_by(step) {
                        to.push(before.wrapping_sub(*b));
                        before = *b;
                    }
                }
                data.copy_from_slice(&to);
            }
        }
    }
}

/// What one thread needs for its work.
pub struct Bench {
    heads: Vec<u32>,
    links: Vec<u32>,
    threes: Vec<u32>,
    found: Vec<(u32, u32)>,
    first: Vec<u32>,
    price: Vec<u32>,
    steps: Vec<Step>,
    states: Vec<State>,
    way: Vec<(Step, u8)>,
    /// For the places of a block.
    noted: [(u32, u32); BLOCK],
    close: [usize; BLOCK],
    far: Vec<Vec<(u32, u32)>>,
    best: [usize; BLOCK],
    going: [(usize, usize); BLOCK],
}

/// Places that are looked up together.
const BLOCK: usize = 128;
/// They may be so far apart, as a power of two.
const WIDEST: usize = 4;
/// Inside a match of this length another one is hardly ever better.
const GOOD: usize = 16;
const HEADS: u32 = 16;
const THREES: u32 = 13;

impl Default for Bench {
    fn default() -> Self {
        Self {
            heads: vec![0; 1 << HEADS],
            links: vec![0; NEAR],
            threes: vec![0; 1 << THREES],
            found: Vec::new(),
            first: Vec::new(),
            price: vec![0; PART + 1],
            steps: vec![Step::default(); PART + 1],
            states: vec![State::default(); PART + 1],
            way: Vec::new(),
            noted: [(0, 0); BLOCK],
            close: [0; BLOCK],
            far: vec![Vec::new(); BLOCK],
            best: [0; BLOCK],
            going: [(0, 0); BLOCK],
        }
    }
}

struct Place<'a> {
    data: &'a [u8],
    back: &'a [AtomicU32],
    job: &'a Job,
    effort: Effort,
}

impl Place<'_> {
    /// Where the six bytes that are at `from` were before, not too far from `at`.
    fn before(&self, from: usize, at: usize) -> Option<usize> {
        let step = self.back.get(from).map_or(0, |b| b.load(Relaxed)) as usize;
        let before = from.checked_sub(step).filter(|_| step > 0)?;
        (before >= self.job.low.max((at + LONGEST).saturating_sub(self.effort.window))).then_some(before)
    }
}

impl Bench {
    /// Notes a place, and gives the last ones that began with the same three and
    /// four bytes.
    fn note(&mut self, data: &[u8], at: usize) -> (u32, u32) {
        let four = word(data, at);
        let hash = (four.wrapping_mul(0x9E37_79B1) >> (32 - HEADS)) as usize;
        let near = std::mem::replace(&mut self.heads[hash], at as u32 + 1);
        self.links[at % NEAR] = near;
        let three = ((four << 8).wrapping_mul(0x9E37_79B1) >> (32 - THREES)) as usize;
        (near, std::mem::replace(&mut self.threes[three], at as u32 + 1))
    }

    /// Finds the close matches at a place, each longer and further than the one
    /// before, and tells how long the longest is.
    fn near(&mut self, place: &Place, at: usize, (mut near, three): (u32, u32), tries: usize) -> usize {
        let Place { data, job, effort, .. } = place;
        let most = (job.end - at).min(LONGEST);
        let mut best = 2;
        if three as usize > job.low && at + 1 - three as usize <= 0x2000 {
            let len = common(data, three as usize - 1, at, most);
            if len > best {
                best = len;
                self.found.push((len as u32, at as u32 + 1 - three));
            }
        }
        if best >= effort.enough {
            return best;
        }
        let shortest = best;
        best = best.max(3);
        let four = word(data, at);
        let lowest = job.low.max((at + 1 + (BLOCK << WIDEST)).saturating_sub(NEAR));
        for _ in 0..tries {
            if near as usize <= lowest || best >= most {
                break;
            }
            let from = near as usize - 1;
            if data[from + best] == data[at + best] && word(data, from) == four {
                let len = common(data, from, at, most);
                if len > best {
                    best = len;
                    self.found.push((len as u32, (at - from) as u32));
                    if len >= effort.enough {
                        return best;
                    }
                }
            }
            near = self.links[from % NEAR];
        }
        if best == 3 { shortest } else { best }
    }

    /// Finds the matches at a place, looking everywhere.
    fn find(&mut self, place: &Place, at: usize) {
        let Place { data, job, effort, .. } = place;
        let most = (job.end - at).min(LONGEST);
        if data.len() < at + 8 || most < 4 {
            return;
        }
        let noted = self.note(data, at);
        let mut best = self.near(place, at, noted, effort.near).max(5);
        if best >= effort.enough {
            return;
        }
        let four = word(data, at);
        let mut from = at;
        for _ in 0..effort.far {
            let Some(next) = place.before(from, at).filter(|_| best < most) else { break };
            from = next;
            if data[from + best] == data[at + best] && word(data, from) == four {
                let len = common(data, from, at, most);
                if len > best {
                    best = len;
                    self.found.push((len as u32, (at - from) as u32));
                    if len >= effort.enough {
                        return;
                    }
                }
            }
        }
    }

    /// Which change makes this data smaller. `at` is where it is in its file.
    fn judge(&mut self, data: &[u8], at: u64) -> Change {
        if data.len() < 1024 {
            return Change::Not;
        }
        // the same place is called from many others, each at its own distance
        let (mut calls, mut places, mut ways) = (0, 0, 0);
        let mut seen = [[0u32; 1024]; 2];
        let mut again = |kind: usize, n: u32| std::mem::replace(&mut seen[kind][(n.wrapping_mul(0x9E37_79B1) >> 22) as usize], n) == n;
        for i in 1..data.len() - 4 {
            if data[i - 1] & 0xfe == 0xe8 && data[i + 3].wrapping_add(1) < 2 {
                let way = word(data, i);
                calls += 1;
                ways += again(0, way) as u32;
                places += again(1, way.wrapping_add((at + i as u64) as u32)) as u32;
            }
        }
        if calls as usize > data.len() / 1024 && places > ways + ways / 4 + calls / 32 {
            return Change::Calls;
        }
        // how evenly the bytes are spread tells how well they pack
        const TRY: usize = 1 << 12;
        let part = &data[(data.len() / 2).saturating_sub(TRY / 2)..];
        let part = &part[..part.len().min(TRY)];
        let mix = |step: usize| {
            let mut counts = [0u32; 256];
            match step {
                0 => part.iter().for_each(|b| counts[*b as usize] += 1),
                _ => part.iter().zip(&part[step..]).for_each(|(a, b)| counts[a.wrapping_sub(*b) as usize] += 1),
            }
            let all = (part.len() - step) as f32;
            counts.iter().filter(|n| **n > 0).map(|n| *n as f32 * (all / *n as f32).log2()).sum::<f32>() / all
        };
        let best = (1..=32).map(|n| (mix(n), n)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
        if best.0 > mix(0) * 0.9 {
            return Change::Not;
        }
        let mut size = |change: Change| {
            let mut data = data.to_vec();
            change.make(&mut data, at);
            let job = Job::new(0, 0, data.len(), true);
            self.press(&Place { data: &data, back: &[], job: &job, effort: Effort::FAST }).len()
        };
        let change = Change::Delta(best.1);
        if size(change) < size(Change::Not) * 97 / 100 { change } else { Change::Not }
    }

    /// Changes the parts of a job for which that is good.
    fn dress(&mut self, data: &mut [u8], at: u64) -> Vec<(usize, usize, Change)> {
        let mut changes: Vec<(usize, usize, Change)> = Vec::new();
        for (i, part) in data.chunks(PART).enumerate() {
            let change = self.judge(part, at + (i * PART) as u64);
            match changes.last_mut() {
                Some((_, n, before)) if *before == change => *n += 1,
                _ => changes.push((i, 1, change)),
            }
        }
        changes.retain(|c| c.2 != Change::Not);
        for (i, n, change) in &changes {
            let range = i * PART..((i + n) * PART).min(data.len());
            change.make(&mut data[range], at + (i * PART) as u64);
        }
        changes
    }

    /// Packs a piece into blocks that need nothing from the ones before but the data.
    fn press(&mut self, place: &Place) -> Vec<u8> {
        let Place { data, job, effort, .. } = *place;
        let mut changes = job.changes.iter().peekable();
        self.heads.fill(0);
        self.threes.fill(0);
        for at in job.start.saturating_sub(NEAR).max(job.low)..job.start.min(data.len().saturating_sub(7)) {
            self.note(data, at);
        }
        let mut state = State::default();
        let mut usual = Counts([0; ALL]);
        let mut blocks: Vec<(std::ops::Range<usize>, Counts)> = Vec::new();
        self.way.clear();
        let mut start = job.start;
        while start < job.end {
            let end = (start + PART).min(job.end);
            let first = self.way.len();
            let change = changes.next_if(|c| job.start + c.0 * PART == start);
            if let Some((i, n, change)) = change {
                let size = ((i + n) * PART).min(job.end - job.start) - i * PART;
                self.way.push((Step { how: change.sign(), len: size as u32 }, 0));
            }
            let from = self.way.len();
            let mut counts = Counts([0; ALL]);
            if effort.rounds == 0 {
                state = self.quick(place, start, end, state);
                self.way[from..].iter().for_each(|(s, b)| counts.add(*s, *b));
            } else {
                self.search(place, start, end);
                self.guess(place, start, end, state, &mut counts);
                let mut after = state;
                for _ in 0..effort.rounds {
                    counts.join(&usual);
                    let costs = Costs::new(&counts);
                    self.way.truncate(from);
                    after = self.weigh(place, start, end, state, &costs);
                    counts = Counts([0; ALL]);
                    self.way[from..].iter().for_each(|(s, b)| counts.add(*s, *b));
                }
                state = after;
                usual.0.iter_mut().zip(&counts.0).for_each(|(u, c)| *u = (*u + c) / 2);
            }
            counts.0[CHANGE] += change.is_some() as u32;
            blocks.push((first..self.way.len(), counts));
            start = end;
        }
        // neighbours that are alike share their codes
        let mut out = Vec::new();
        let mut blocks = blocks.into_iter();
        let Some((mut range, mut counts)) = blocks.next() else { return out };
        let mut codes = Codes::new(&counts);
        for (next, more) in blocks {
            let alone = Codes::new(&more);
            let mut both = counts.clone();
            both.join(&more);
            let together = Codes::new(&both);
            let size = together.size(&both);
            if size <= BIGGEST && size <= codes.size(&counts) + alone.size(&more) + 24 {
                (range, counts, codes) = (range.start..next.end, both, together);
            } else {
                codes.write(&self.way[range], false, &mut out);
                (range, counts, codes) = (next, more, alone);
            }
        }
        codes.write(&self.way[range], job.last, &mut out);
        out
    }

    /// Finds the matches at all places of a part. The memory is slow to answer, but
    /// answers many at once, so all places of a block go back together.
    fn search(&mut self, place: &Place, start: usize, end: usize) {
        let Place { data, effort, job, .. } = place;
        self.found.clear();
        self.first.clear();
        let whole = data.len().saturating_sub(7).min(job.end.saturating_sub(3));
        let mut at = start;
        let mut vain = 0usize;
        while at < end {
            // when nothing repeats, as in films, there is no point in looking everywhere
            let stride = 1 << (vain >> 9).min(WIDEST);
            let stop = (at + BLOCK * stride).min(end);
            let n = (at..stop.min(whole)).step_by(stride).count();
            for i in 0..n {
                self.noted[i] = self.note(data, at + i * stride);
            }
            let begin = self.found.len();
            let mut going = 0;
            let mut before = 0;
            for i in 0..n {
                let p = at + i * stride;
                let best = self.near(place, p, self.noted[i], if before >= GOOD { effort.near / 4 } else { effort.near });
                before = best;
                (self.close[i], self.best[i]) = (self.found.len() - begin, best);
                self.far[i].clear();
                if best < effort.enough {
                    self.going[going] = (i, p);
                    going += 1;
                }
            }
            for _ in 0..effort.far {
                let mut left = 0;
                for j in 0..going {
                    let (i, from) = self.going[j];
                    if self.best[i] >= GOOD * 2 || i > 0 && self.best[i - 1] >= GOOD.max(self.best[i]) {
                        continue;
                    }
                    if let Some(before) = place.before(from, at + i * stride) {
                        self.going[left] = (i, before);
                        left += 1;
                    }
                }
                going = left;
                for &(i, from) in &self.going[..going] {
                    let p = at + i * stride;
                    let best = self.best[i].max(5);
                    let most = (job.end - p).min(LONGEST);
                    if best < most && data[from + best] == data[p + best] && word(data, from) == word(data, p) {
                        let len = common(data, from, p, most);
                        if len > best {
                            self.best[i] = len;
                            self.far[i].push((len as u32, (p - from) as u32));
                        }
                    }
                }
            }
            // now one place after another
            let close = self.found.split_off(begin);
            let mut p = at;
            while p < stop {
                self.first.push(self.found.len() as u32);
                let i = (p - at) / stride;
                let looked = (p - at) % stride == 0 && i < n;
                p += 1;
                if !looked {
                    continue;
                }
                self.found.extend_from_slice(&close[if i > 0 { self.close[i - 1] } else { 0 }..self.close[i]]);
                self.found.extend_from_slice(&self.far[i]);
                if self.best[i] >= effort.enough {
                    // the same match goes on at the following places
                    let (len, distance) = *self.found.last().unwrap();
                    for left in (1..len).rev().take(end - p) {
                        self.first.push(self.found.len() as u32);
                        if left > 4 {
                            self.found.push((left, distance));
                        }
                        if p >= stop && p < whole {
                            self.note(data, p);
                        }
                        p += 1;
                    }
                }
            }
            at = p;
            vain = match self.best[..n].iter().max() {
                Some(6..) => 0,
                Some(3..) => vain / 2,
                _ => vain + BLOCK * stride,
            };
        }
        self.first.push(self.found.len() as u32);
    }

    /// The longest match at one of the last distances.
    fn latest(data: &[u8], at: usize, most: usize, state: &State) -> (usize, u32) {
        let mut best = (0, 0);
        for (i, d) in state.last.iter().enumerate().filter(|(_, d)| **d != 0) {
            let len = common(data, at - *d as usize, at, most);
            if len > best.0 {
                best = (len, i as u32 + 1);
            }
        }
        best
    }

    /// A quick way through a part, to learn what is usual in it.
    fn guess(&mut self, place: &Place, start: usize, end: usize, mut state: State, counts: &mut Counts) {
        let data = place.data;
        let mut at = start;
        while at < end {
            let found = &self.found[self.first[at - start] as usize..self.first[at - start + 1] as usize];
            let most = (end - at).min(LONGEST);
            let (len, how) = Self::latest(data, at, most, &state);
            let new = found.last().map_or((0, 0), |f| (f.0.min(most as u32) as usize, f.1));
            let step = choose(len, how, new);
            counts.add(step, data[at]);
            state = state.after(step);
            at += step.len as usize;
        }
    }

    /// Goes by what looks good at once, but looks one byte ahead.
    fn quick(&mut self, place: &Place, start: usize, end: usize, mut state: State) -> State {
        let data = place.data;
        let mut at = start;
        let mut vain = 0u32;
        let mut next: Option<Step> = None;
        let look = |me: &mut Self, at: usize, state: &State| {
            me.found.clear();
            me.find(place, at);
            let most = (end - at).min(LONGEST);
            let (len, how) = Self::latest(data, at, most, state);
            let new = me.found.last().map_or((0, 0), |f| (f.0.min(most as u32) as usize, f.1));
            choose(len, how, new)
        };
        while at < end {
            let step = next.take().unwrap_or_else(|| look(self, at, &state));
            if step.how == 0 {
                self.way.push((step, data[at]));
                at += 1;
                vain += 1;
                for _ in 0..(vain >> 6).min(15).min((end - at) as u32) {
                    self.way.push((step, data[at]));
                    at += 1;
                }
                continue;
            }
            vain = 0;
            let mut noted = at + 1;
            if (step.len as usize) < place.effort.enough && at + 1 < end {
                let later = look(self, at + 1, &state);
                noted += 1;
                if later.len > step.len + (later.how > AGAIN_SAME) as u32 {
                    self.way.push((Step { how: 0, len: 1 }, data[at]));
                    at += 1;
                    next = Some(later);
                    continue;
                }
            }
            self.way.push((step, 0));
            state = state.after(step);
            at += step.len as usize;
            for i in noted..at.min(data.len().saturating_sub(7)) {
                self.note(data, i);
            }
        }
        state
    }

    /// Weighs all the ways through a part and takes the cheapest.
    fn weigh(&mut self, place: &Place, start: usize, end: usize, state: State, costs: &Costs) -> State {
        let data = place.data;
        let enough = place.effort.enough;
        let n = end - start;
        self.price[1..=n].fill(u32::MAX);
        self.price[0] = 0;
        self.states[0] = state;
        let mut i = 0;
        while i < n {
            let base = self.price[i];
            if i > 0 {
                let step = self.steps[i];
                self.states[i] = self.states[i - step.len as usize].after(step);
            }
            let state = self.states[i];
            let at = start + i;
            let most = (n - i).min(LONGEST);
            let (price, steps) = (&mut self.price[i..], &mut self.steps[i..]);
            let mut offer = |len: usize, how: u32, cost: u32| {
                if cost < price[len] {
                    price[len] = cost;
                    steps[len] = Step { how, len: len as u32 };
                }
            };
            offer(1, 0, base + costs.main[data[at] as usize]);
            let mut longest = (0, 0);
            for (k, d) in state.last.iter().enumerate().filter(|(_, d)| **d != 0) {
                let from = at - *d as usize;
                if data[from] != data[at] {
                    continue;
                }
                let len = common(data, from, at, most);
                if k == 0 && state.len > 0 && len >= state.len as usize {
                    offer(state.len as usize, AGAIN_SAME, base + costs.main[SAME]);
                }
                let sign = base + costs.main[LAST + k];
                if len > longest.0 {
                    longest = (len, k as u32 + 1);
                }
                if len >= enough {
                    offer(len, k as u32 + 1, sign + costs.again[len]);
                    break;
                }
                for l in 2..=len {
                    offer(l, k as u32 + 1, sign + costs.again[l]);
                }
            }
            if longest.0 >= enough {
                i += longest.0;
                continue;
            }
            let found = &self.found[self.first[i] as usize..self.first[i + 1] as usize];
            let mut from = 3;
            let mut leap = 0;
            for (len, distance) in found {
                let len = (*len as usize).min(most);
                let less = less(*distance) as usize;
                let sign = base + costs.distance(*distance);
                if len >= enough {
                    offer(len, distance + AGAIN_SAME, sign + costs.new[len - less]);
                    leap = len;
                    break;
                }
                for l in from.max(2 + less)..=len {
                    offer(l, distance + AGAIN_SAME, sign + costs.new[l - less]);
                }
                from = len + 1;
            }
            i += leap.max(1);
        }
        // from the end back to the beginning
        let first = self.way.len();
        let mut i = n;
        while i > 0 {
            let step = self.steps[i];
            i -= step.len as usize;
            self.way.push((step, data[start + i]));
        }
        self.way[first..].reverse();
        let last = self.steps[n];
        self.states[n - last.len as usize].after(last)
    }
}

/// A close match may be a little shorter than a new one and still be better.
fn choose(len: usize, how: u32, new: (usize, u32)) -> Step {
    let far = (new.1 > 0x200) as usize + (new.1 > 0x8000) as usize;
    if len >= 2 && len + 1 + far >= new.0 {
        Step { how, len: len as u32 }
    } else if new.0 >= 3 + far {
        Step { how: new.1 + AGAIN_SAME, len: new.0 as u32 }
    } else {
        Step { how: 0, len: 1 }
    }
}

// -------------------------------------------------------------------- codes and bits

/// The lengths of the best codes for these counts, none longer than `most` bits.
fn lengths(counts: &[u32], most: usize, to: &mut [u8]) {
    let mut used: Vec<(u32, usize)> = counts.iter().copied().zip(0..).filter(|c| c.0 > 0).collect();
    match used[..] {
        [] => return,
        // a lone code would leave the tree with a hole in it
        [(_, i)] => {
            to[i] = 1;
            to[(i == 0) as usize] = 1;
            return;
        }
        _ => used.sort_unstable(),
    }
    // Moffat and Katajainen, "In-place calculation of minimum-redundancy codes"
    let n = used.len();
    let mut a: Vec<usize> = used.iter().map(|u| u.0 as usize).collect();
    a[0] += a[1];
    let (mut root, mut leaf) = (0, 2);
    for next in 1..n - 1 {
        if leaf >= n || a[root] < a[leaf] {
            a[next] = a[root];
            a[root] = next;
            root += 1;
        } else {
            a[next] = a[leaf];
            leaf += 1;
        }
        if leaf >= n || (root < next && a[root] < a[leaf]) {
            a[next] += a[root];
            a[root] = next;
            root += 1;
        } else {
            a[next] += a[leaf];
            leaf += 1;
        }
    }
    a[n - 2] = 0;
    for next in (0..n - 2).rev() {
        a[next] = a[a[next]] + 1;
    }
    let mut of = vec![0usize; most + 1];
    let (mut free, mut depth, mut root) = (1, 0, n - 1);
    while free > 0 {
        let mut inner = 0;
        while root > 0 && a[root - 1] == depth {
            inner += 1;
            root -= 1;
        }
        of[depth.min(most)] += free - inner;
        free = 2 * inner;
        depth += 1;
    }
    // codes that were cut short take room from the others
    let mut taken: usize = (1..=most).map(|l| of[l] << (most - l)).sum();
    while taken > 1 << most {
        of[most] -= 1;
        let l = (1..most).rev().find(|l| of[*l] > 0).unwrap();
        of[l] -= 1;
        of[l + 1] += 2;
        taken -= 1;
    }
    let mut used = used.iter().rev();
    for (l, n) in of.iter().enumerate() {
        used.by_ref().take(*n).for_each(|u| to[u.1] = l as u8);
    }
}

/// The codes that belong to these lengths, next to their lengths.
fn codes(lengths: &[u8], to: &mut [(u16, u8)]) {
    let mut code = 0u32;
    for l in 1..=15 {
        for (i, _) in lengths.iter().enumerate().filter(|(_, x)| **x == l) {
            to[i] = (code as u16, l);
            code += 1;
        }
        code <<= 1;
    }
}

struct Bits<'a> {
    to: &'a mut Vec<u8>,
    now: u64,
    have: u32,
}

impl Bits<'_> {
    fn put(&mut self, value: u32, bits: u32) {
        self.now = self.now << bits | value as u64;
        self.have += bits;
        while self.have >= 8 {
            self.have -= 8;
            self.to.push((self.now >> self.have) as u8);
        }
    }
    fn code(&mut self, code: (u16, u8)) {
        self.put(code.0 as u32, code.1 as u32);
    }
}

struct Codes {
    lengths: [u8; ALL],
    /// The lengths themselves, told briefly: a sign, and a number of so many bits.
    table: Vec<(u8, u8, u8)>,
    short: [u8; 20],
}

impl Codes {
    fn new(counts: &Counts) -> Self {
        let mut lengths = [0; ALL];
        let mut from = 0;
        for size in [MAIN, FAR, LOW, AGAIN] {
            self::lengths(&counts.0[from..from + size], 15, &mut lengths[from..from + size]);
            from += size;
        }
        let mut table = Vec::new();
        let mut i = 0;
        while i < ALL {
            let l = lengths[i];
            let mut run = lengths[i..].iter().take_while(|x| **x == l).count();
            i += run;
            let zero = l == 0;
            if !zero {
                table.push((l, 0, 0));
                run -= 1;
            }
            while run > 0 {
                let n = match run {
                    1 | 2 => 1,
                    3..=10 => run,
                    _ => run.min(138),
                };
                table.push(match n {
                    1 => (l, 0, 0),
                    3..=10 => (if zero { 18 } else { 16 }, n as u8 - 3, 3),
                    _ => (if zero { 19 } else { 17 }, n as u8 - 11, 7),
                });
                run -= n;
            }
        }
        let mut signs = [0; 20];
        table.iter().for_each(|t| signs[t.0 as usize] += 1);
        let mut short = [0; 20];
        self::lengths(&signs, 14, &mut short);
        Self { lengths, table, short }
    }

    /// How many bits it all takes.
    fn size(&self, counts: &Counts) -> usize {
        let raw = |i: usize| match i {
            NEW..MAIN => length_bits(i - NEW),
            _ if i >= MAIN + FAR + LOW => length_bits(i - MAIN - FAR - LOW),
            _ if (MAIN + 4..MAIN + FAR).contains(&i) => (i - MAIN) / 2 - 1 - if i - MAIN >= 10 { 4 } else { 0 },
            _ => 0,
        };
        let body: usize = (0..ALL).map(|i| counts.0[i] as usize * (self.lengths[i] as usize + raw(i))).sum();
        body + 104 + self.table.iter().map(|t| self.short[t.0 as usize] as usize + t.2 as usize).sum::<usize>()
    }

    fn write(&self, way: &[(Step, u8)], last: bool, to: &mut Vec<u8>) {
        let start = to.len();
        let mut bits = Bits { to, now: 0, have: 0 };
        bits.put(0, 32); // for the head of the block
        bits.put(0, 8);
        // fifteen would mean that zeros follow
        let mut i = 0;
        while i < 20 {
            let zeros = self.short[i..].iter().take_while(|l| **l == 0).count();
            if zeros > 2 {
                bits.put(15, 4);
                bits.put(zeros.min(17) as u32 - 2, 4);
                i += zeros.min(17);
            } else {
                bits.put(self.short[i] as u32, 4);
                i += 1;
            }
        }
        let mut short = [(0, 0); 20];
        codes(&self.short, &mut short);
        for (sign, value, n) in &self.table {
            bits.code(short[*sign as usize]);
            bits.put(*value as u32, *n as u32);
        }
        let mut code = [(0, 0); ALL];
        let mut from = 0;
        for size in [MAIN, FAR, LOW, AGAIN] {
            codes(&self.lengths[from..from + size], &mut code[from..from + size]);
            from += size;
        }
        for (step, byte) in way {
            match step.how {
                0 => bits.code(code[*byte as usize]),
                AGAIN_SAME => bits.code(code[SAME]),
                how @ CHANGES.. => {
                    bits.code(code[CHANGE]);
                    bits.put(0, 2 + 8); // it begins right here
                    bits.put(2, 2);
                    step.len.to_le_bytes()[..3].iter().for_each(|b| bits.put(*b as u32, 8));
                    match how - CHANGES {
                        0 => bits.put(2, 3),
                        step => bits.put(step - 1, 3 + 5),
                    }
                }
                how @ 1..5 => {
                    let len = step.len - 2;
                    let (slot, n) = length_slot(len);
                    bits.code(code[LAST + how as usize - 1]);
                    bits.code(code[MAIN + FAR + LOW + slot]);
                    bits.put(len & ((1 << n) - 1), n);
                }
                how => {
                    let distance = how - AGAIN_SAME;
                    let len = step.len - 2 - less(distance);
                    let (slot, n) = length_slot(len);
                    bits.code(code[NEW + slot]);
                    bits.put(len & ((1 << n) - 1), n);
                    let distance = distance - 1;
                    let (slot, n) = distance_slot(distance);
                    bits.code(code[MAIN + slot]);
                    let rest = distance & ((1 << n) - 1);
                    if n >= 4 {
                        bits.put(rest >> 4, n - 4);
                        bits.code(code[MAIN + FAR + (rest & 15) as usize]);
                    } else {
                        bits.put(rest, n);
                    }
                }
            }
        }
        // the head says how many bits of the last byte count
        let odd = bits.have;
        if odd > 0 {
            bits.put(0, 8 - odd);
        }
        let size = to.len() - start - 5;
        let bytes = if size < 1 << 8 { 1 } else if size < 1 << 16 { 2 } else { 3 };
        let flags = 0x80 | (last as u8) << 6 | (bytes - 1) << 3 | if odd == 0 { 7 } else { odd as u8 - 1 };
        let told = (size as u32).to_le_bytes();
        let mut head = vec![flags, 0x5A ^ flags ^ told[0] ^ told[1] ^ told[2]];
        head.extend(&told[..bytes as usize]);
        to.splice(start..start + 5, head);
    }
}

fn length_bits(slot: usize) -> usize {
    if slot < 8 { 0 } else { slot / 4 - 1 }
}

/// Changes programs, sound and pictures so that they repeat more. `at` tells where
/// a job is in its file.
pub fn dress(data: &mut [u8], jobs: &mut [Job], at: impl Fn(&Job) -> u64 + Sync, benches: &mut [Bench]) {
    let (mut rest, mut gone) = (data, 0);
    let mut work = Vec::new();
    for job in jobs {
        let (now, more) = std::mem::take(&mut rest)[job.start - gone..].split_at_mut(job.end - job.start);
        (rest, gone) = (more, job.end);
        work.push((job, now));
    }
    let work = Mutex::new(work);
    std::thread::scope(|s| {
        for bench in benches {
            let (work, at) = (&work, &at);
            s.spawn(move || loop {
                let Some((job, data)) = work.lock().unwrap().pop() else { return };
                job.changes = bench.dress(data, at(job));
            });
        }
    });
}

/// Packs pieces of the window with all threads there are. `done` hears of every
/// piece that is ready, and may say that it is enough.
pub fn press(data: &[u8], links: Option<&Links>, jobs: &[Job], effort: Effort, benches: &mut [Bench], done: &(dyn Fn(usize) -> bool + Sync)) -> Option<Vec<Vec<u8>>> {
    let out: Vec<Mutex<Vec<u8>>> = jobs.iter().map(|_| Mutex::default()).collect();
    let (next, stop) = (AtomicUsize::new(0), AtomicBool::new(false));
    let work = |bench: &mut Bench| {
        while !stop.load(Relaxed) {
            let i = next.fetch_add(1, Relaxed);
            let Some(job) = jobs.get(i) else { return };
            *out[i].lock().unwrap() = bench.press(&Place { data, back: links.map_or(&[], |l| &l.back), job, effort });
            if !done(job.end - job.start) {
                stop.store(true, Relaxed);
            }
        }
    };
    std::thread::scope(|s| {
        let work = &work;
        benches.iter_mut().take(jobs.len()).for_each(|b| drop(s.spawn(move || work(b))));
    });
    (!stop.into_inner()).then(|| out.into_iter().map(|o| o.into_inner().unwrap()).collect())
}
