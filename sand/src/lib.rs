//! The rules of the sand world, at /sand.
//!
//! The server steps one world, and every page steps its own copy of it with this same code, built
//! as WebAssembly. Only strokes cross the network, so a step must come out the same everywhere:
//! the rules use whole numbers only, and their randomness comes from the tick number. A world is
//! its tick and its bytes, which hold its cells and its gravity, so a page that loads both carries
//! on in step.

#[cfg(target_arch = "wasm32")]
mod wasm;

/// The world is the shape of a widescreen, to fill a desktop window.
pub const WIDTH: usize = 384;
pub const HEIGHT: usize = 216;
pub const CELLS: usize = WIDTH * HEIGHT;
pub const TICKS_PER_SECOND: u32 = 60;
/// Strokes are painted on every tick that this divides, and at no other time. A page that has heard
/// about one of those ticks knows everything that happens before the next.
pub const TICKS_PER_BEAT: u32 = 2;
/// Gravity turns over this long after it last did, unless people vote to turn it sooner. When it
/// does, the walls people drew turn to sand.
pub const FLIP_TICKS: u32 = 90 * TICKS_PER_SECOND;
/// The widest brush, in cells from its middle. Everyone pours into one world, so a stroke stays small.
pub const MAX_RADIUS: u16 = 3;

pub const EMPTY: u8 = 0;
pub const WALL: u8 = 1;
pub const SAND: u8 = 2;
pub const WATER: u8 = 3;
pub const PLANT: u8 = 4;
pub const FIRE: u8 = 5;
pub const LAVA: u8 = 6;
pub const STEAM: u8 = 7;
pub const STONE: u8 = 8;
/// The Laravel logo, which nothing moves or erases.
pub const LOGO: u8 = 9;

/// What a stroke may paint. `EMPTY` erases.
pub const PAINTABLE: [u8; 7] = [EMPTY, WALL, SAND, WATER, PLANT, FIRE, LAVA];

/// How high the water lies between the dunes of a new world.
const DUNE_WATER: usize = 32;
/// The floor drains while more of the world than this is loose material.
const DRAINS_ABOVE: usize = CELLS * 2 / 5;

/// The bytes before the cells: a mark no cell starts with, whether gravity is up, and the tick it
/// last turned on. Rules from before the mark can't read a world, and a page that has them loads afresh.
const HEADER: usize = 6;
const MARK: u8 = 0xf0;

/// Set on a cell that has had its turn in a tick with an odd number, and cleared in an even one.
const TURN: u8 = 0x80;
const KIND: u8 = 0x7f;

const AROUND: [(i32, i32); 8] = [(0, -1), (1, 0), (0, 1), (-1, 0), (1, -1), (1, 1), (-1, 1), (-1, -1)];

/// A line from one cell to another, painted with a round brush.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stroke {
    pub element: u8,
    pub radius: u16,
    pub from: (u16, u16),
    pub to: (u16, u16),
}

impl Stroke {
    /// Whether a page may send this stroke.
    pub fn is_allowed(&self) -> bool {
        let inside = |(x, y): (u16, u16)| usize::from(x) < WIDTH && usize::from(y) < HEIGHT;

        PAINTABLE.contains(&self.element)
            && (1..=MAX_RADIUS).contains(&self.radius)
            && inside(self.from)
            && inside(self.to)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct World {
    /// How many steps the world has taken.
    pub tick: u32,
    cells: Vec<u8>,
    /// Which way things fall: 1 is down the page, and -1 is up it.
    down: i32,
    /// The tick gravity last turned over on.
    turned_at: u32,
    /// The rules' randomness, which every step seeds from the tick.
    random: u32,
}

impl World {
    /// A world with nothing in it.
    pub fn blank() -> Self {
        Self { tick: 0, cells: vec![EMPTY; CELLS], down: 1, turned_at: 0, random: 1 }
    }

    /// A world with the Laravel logo in the middle, drawn as `#`s in resources/logo.txt, over
    /// dunes with water lying between them.
    pub fn new() -> Self {
        let mut world = Self::blank();
        let rows: Vec<&str> = include_str!("../../resources/logo.txt").lines().collect();
        let (top, left) = ((HEIGHT - rows.len()) / 2, (WIDTH - rows[0].len()) / 2);

        for (y, row) in rows.iter().enumerate() {
            for (x, cell) in row.bytes().enumerate() {
                if cell == b'#' {
                    world.cells[(top + y) * WIDTH + left + x] = LOGO;
                }
            }
        }

        let waiting = world.waiting();
        for x in 0..WIDTH {
            // Each dune is 72 cells from one dip to the next, and from 16 to 52 cells high...
            let dune = 16 + (36 - (x as i32 % 72 - 36).abs()) as usize;
            for height in 0..DUNE_WATER.max(dune) {
                let element = if height < dune { SAND } else { WATER };
                world.cells[(HEIGHT - 1 - height) * WIDTH + x] = element | waiting;
            }
        }

        world
    }

    /// Which way things fall: 1 is down the page, and -1 is up it.
    pub fn gravity(&self) -> i32 {
        self.down
    }

    /// How many ticks until gravity turns over by itself.
    pub fn ticks_to_turn(&self) -> u32 {
        self.turned_at.wrapping_add(FLIP_TICKS).wrapping_sub(self.tick)
    }

    /// Turn gravity over now, and turn the walls people drew to sand.
    pub fn turn(&mut self) {
        self.down = -self.down;
        self.turned_at = self.tick;
        self.crumble();
    }

    /// What is in a cell.
    pub fn at(&self, x: usize, y: usize) -> u8 {
        self.cells[y * WIDTH + x] & KIND
    }

    /// A number that differs when two worlds do.
    pub fn hash(&self) -> u32 {
        let mut hash = 0x811c_9dc5 ^ self.tick ^ self.turned_at.rotate_left(16) ^ u32::from(self.down < 0);
        for cell in &self.cells {
            hash = (hash ^ u32::from(cell & KIND)).wrapping_mul(0x0100_0193);
        }

        hash
    }

    /// Paint a stroke. Erasing and walls replace anything but the logo, and everything else fills
    /// empty cells only. Loose material comes out of the brush in grains.
    pub fn paint(&mut self, stroke: &Stroke) {
        let (ax, ay) = (i64::from(stroke.from.0), i64::from(stroke.from.1));
        let (bx, by) = (i64::from(stroke.to.0), i64::from(stroke.to.1));
        let radius = i64::from(stroke.radius.clamp(1, MAX_RADIUS));
        let (dx, dy) = (bx - ax, by - ay);
        let length = dx * dx + dy * dy;
        let waiting = self.waiting();

        let low = |a: i64, b: i64| (a.min(b) - radius).max(0);
        let high = |a: i64, b: i64, size: usize| (a.max(b) + radius).min(size as i64 - 1);

        for y in low(ay, by)..=high(ay, by, HEIGHT) {
            for x in low(ax, bx)..=high(ax, bx, WIDTH) {
                // How far the cell is from the line, without fractions: both sides are multiplied by the length...
                let (px, py) = (x - ax, y - ay);
                let near = if length == 0 {
                    px * px + py * py <= radius * radius
                } else {
                    let along = (px * dx + py * dy).clamp(0, length);
                    let (ox, oy) = (px * length - dx * along, py * length - dy * along);
                    ox * ox + oy * oy <= radius * radius * length * length
                };
                if !near {
                    continue;
                }

                let at = y as usize * WIDTH + x as usize;
                let there = self.cells[at] & KIND;
                let grain = grain(x as u32, y as u32, self.tick);
                let painted = match stroke.element {
                    EMPTY | WALL => there != LOGO,
                    PLANT => there == EMPTY,
                    LAVA => there == EMPTY && grain % 3 == 0,
                    _ => there == EMPTY && grain % 2 == 0,
                };

                if painted {
                    self.cells[at] = fresh(stroke.element, waiting);
                }
            }
        }
    }

    /// Advance the world by one tick.
    pub fn step(&mut self) {
        let tick = self.tick;
        self.random = tick.wrapping_mul(0x9e37_79b9) ^ 0x85eb_ca6b | 1;
        let down = self.gravity();
        let had = if tick & 1 == 1 { TURN } else { 0 };
        self.balance(down);

        // From the floor up, so that a column falls together, and from alternate sides, so that nothing leans...
        for row in 0..HEIGHT {
            let y = if down > 0 { HEIGHT - 1 - row } else { row };
            let from_left = (tick as usize + row) & 1 == 0;

            for column in 0..WIDTH {
                let x = if from_left { column } else { WIDTH - 1 - column };
                let cell = self.cells[y * WIDTH + x];
                if matches!(cell, EMPTY | WALL | LOGO) || cell & TURN == had {
                    continue;
                }

                let kind = cell & KIND;
                self.cells[y * WIDTH + x] = kind | had;
                let (x, y) = (x as i32, y as i32);

                match kind {
                    SAND => self.sand(x, y, down, had),
                    WATER => self.flow(x, y, down, had, 6),
                    PLANT => self.plant(x, y, had),
                    FIRE => self.fire(x, y, down, had),
                    LAVA => self.lava(x, y, down, had),
                    STEAM => self.steam(x, y, down, had),
                    STONE => self.stone(x, y, down, had),
                    _ => {}
                }
            }
        }

        self.tick = tick.wrapping_add(1);
        if self.ticks_to_turn() == 0 {
            self.turn();
        }
    }

    /// The turn mark of a cell that hasn't had its turn in the coming step.
    fn waiting(&self) -> u8 {
        if self.tick & 1 == 1 { 0 } else { TURN }
    }

    /// When gravity turns over, the walls people drew turn to sand.
    fn crumble(&mut self) {
        let waiting = self.waiting();
        for cell in &mut self.cells {
            if *cell == WALL {
                *cell = SAND | waiting;
            }
        }
    }

    /// Keep the world from filling up: the floor swallows some loose material while there's a lot.
    fn balance(&mut self, down: i32) {
        let loose = self.cells.iter().filter(|&&cell| !matches!(cell & KIND, EMPTY | WALL | LOGO)).count();
        let floor = if down > 0 { HEIGHT - 1 } else { 0 };

        if loose > DRAINS_ABOVE {
            for _ in 0..8 + (loose - DRAINS_ABOVE) / 256 {
                let x = self.roll() as usize % WIDTH;
                if !matches!(self.cells[floor * WIDTH + x], WALL | LOGO) {
                    self.cells[floor * WIDTH + x] = EMPTY;
                }
            }
        }
    }

    fn roll(&mut self) -> u32 {
        self.random ^= self.random << 13;
        self.random ^= self.random >> 17;
        self.random ^= self.random << 5;
        self.random
    }

    /// One way or the other, at random.
    fn side(&mut self) -> i32 {
        if self.roll() & 1 == 0 { 1 } else { -1 }
    }

    /// What is in a cell. Past the edge of the world is wall.
    fn kind(&self, x: i32, y: i32) -> u8 {
        if x < 0 || y < 0 || x >= WIDTH as i32 || y >= HEIGHT as i32 {
            return WALL;
        }

        self.cells[y as usize * WIDTH + x as usize] & KIND
    }

    fn put(&mut self, x: i32, y: i32, kind: u8, had: u8) {
        self.cells[y as usize * WIDTH + x as usize] = if kind == EMPTY { EMPTY } else { kind | had };
    }

    /// Move a cell that has had its turn into another, and what was there into the cell it left.
    fn swap(&mut self, from: (i32, i32), to: (i32, i32), had: u8) {
        let (moving, displaced) = (self.kind(from.0, from.1), self.kind(to.0, to.1));
        self.put(to.0, to.1, moving, had);
        self.put(from.0, from.1, displaced, had);
    }

    /// Sand falls a cell at a time, so that a stream of it has no gaps, sinks through water, and slides off a pile.
    fn sand(&mut self, x: i32, y: i32, down: i32, had: u8) {
        let below = self.kind(x, y + down);
        if below == WATER && self.roll() & 1 == 0 {
            return;
        }
        if matches!(below, EMPTY | WATER | STEAM | FIRE) {
            return self.swap((x, y), (x, y + down), had);
        }

        let side = self.side();
        if let Some(aside) = [side, -side].into_iter().find(|aside| matches!(self.kind(x + aside, y + down), EMPTY | WATER)) {
            self.swap((x, y), (x + aside, y + down), had);
        }
    }

    /// A liquid falls, and where it can't fall at all, spreads sideways as far as `reach`.
    fn flow(&mut self, x: i32, y: i32, down: i32, had: u8, reach: i32) {
        // What is still falling keeps its place in the stream, instead of spreading out in the air...
        if matches!(self.kind(x, y + down), EMPTY | STEAM | FIRE) {
            return self.swap((x, y), (x, y + down), had);
        }

        let side = self.side();
        if let Some(aside) = [side, -side].into_iter().find(|aside| self.kind(x + aside, y + down) == EMPTY) {
            self.swap((x, y), (x + aside, y + down), had);
            return;
        }

        for aside in [side, -side] {
            // It stops at the first edge it could fall off, so it pours over one instead of flying past...
            let mut to = x;
            while (to - x).abs() < reach && self.kind(to + aside, y) == EMPTY {
                to += aside;
                if self.kind(to, y + down) == EMPTY {
                    break;
                }
            }
            if to != x {
                self.swap((x, y), (to, y), had);
                return;
            }
        }
    }

    /// A plant drinks the water next to it and grows into where it was.
    fn plant(&mut self, x: i32, y: i32, had: u8) {
        if self.roll() % 8 != 0 {
            return;
        }

        let (dx, dy) = AROUND[self.roll() as usize % 8];
        if self.kind(x + dx, y + dy) == WATER {
            self.put(x + dx, y + dy, PLANT, had);
        }
    }

    /// Fire sets plants alight, boils water and dies in it, climbs, and burns out when nothing feeds it.
    fn fire(&mut self, x: i32, y: i32, down: i32, had: u8) {
        let mut fed = false;
        for (dx, dy) in &AROUND[..4] {
            match self.kind(x + dx, y + dy) {
                PLANT => {
                    fed = true;
                    if self.roll() % 5 == 0 {
                        self.put(x + dx, y + dy, FIRE, had);
                    }
                }
                WATER => {
                    self.put(x + dx, y + dy, STEAM, had);
                    self.put(x, y, EMPTY, had);
                    return;
                }
                _ => {}
            }
        }

        if !fed && self.roll() % 10 == 0 {
            self.put(x, y, EMPTY, had);
            return;
        }

        if !fed && self.roll() & 1 == 0 {
            let aside = (self.roll() % 3) as i32 - 1;
            if self.kind(x + aside, y - down) == EMPTY {
                self.swap((x, y), (x + aside, y - down), had);
            }
        }
    }

    /// Lava creeps, sets plants alight, spits fire, and turns to stone where it meets water.
    fn lava(&mut self, x: i32, y: i32, down: i32, had: u8) {
        for (dx, dy) in &AROUND[..4] {
            match self.kind(x + dx, y + dy) {
                PLANT if self.roll() % 3 == 0 => self.put(x + dx, y + dy, FIRE, had),
                WATER => {
                    self.put(x + dx, y + dy, STEAM, had);
                    self.put(x, y, STONE, had);
                    return;
                }
                _ => {}
            }
        }

        if self.roll() % 240 == 0 && self.kind(x, y - down) == EMPTY {
            self.put(x, y - down, FIRE, had);
        }
        if self.roll() % 3 == 0 {
            self.flow(x, y, down, had, 1);
        }
    }

    /// Steam rises, bubbles up through water, drifts under what stops it, and in time rains.
    fn steam(&mut self, x: i32, y: i32, down: i32, had: u8) {
        if self.roll() % 400 == 0 {
            self.put(x, y, WATER, had);
            return;
        }
        if self.roll() & 1 == 0 {
            return;
        }

        if matches!(self.kind(x, y - down), EMPTY | WATER) {
            self.swap((x, y), (x, y - down), had);
            return;
        }

        let aside = self.side();
        if self.kind(x + aside, y) == EMPTY {
            self.swap((x, y), (x + aside, y), had);
        }
    }

    /// Stone falls straight down, through anything that flows.
    fn stone(&mut self, x: i32, y: i32, down: i32, had: u8) {
        if matches!(self.kind(x, y + down), EMPTY | WATER | STEAM | FIRE | LAVA) {
            self.swap((x, y), (x, y + down), had);
        }
    }

    /// The world as bytes a page can [`decode`](Self::decode): the header, then the cells. A byte's high half is what is in a run of
    /// cells, and its low half is how many, from 1 to 15. A low half of 0 means the next byte
    /// holds the length, less 16.
    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = vec![MARK, u8::from(self.down < 0)];
        bytes.extend(self.turned_at.to_le_bytes());
        let mut cells = self.cells.iter().map(|cell| cell & KIND).peekable();

        while let Some(kind) = cells.next() {
            let mut run = 1;
            while run < 271 && cells.next_if_eq(&kind).is_some() {
                run += 1;
            }

            if run < 16 {
                bytes.push(kind << 4 | run as u8);
            } else {
                bytes.extend([kind << 4, (run - 16) as u8]);
            }
        }

        bytes
    }

    /// The world that [`encode`](Self::encode) wrote at this tick, if the bytes are one.
    pub fn decode(tick: u32, bytes: &[u8]) -> Option<Self> {
        let [MARK, up @ (0 | 1), a, b, c, d, ..] = *bytes else { return None };
        let down = if up == 1 { -1 } else { 1 };
        let turned_at = u32::from_le_bytes([a, b, c, d]);
        let mut world = Self { tick, cells: Vec::with_capacity(CELLS), down, turned_at, random: 1 };
        let waiting = world.waiting();
        let mut bytes = bytes[HEADER..].iter();

        while let Some(&byte) = bytes.next() {
            let run = match byte & 0x0f {
                0 => usize::from(*bytes.next()?) + 16,
                run => usize::from(run),
            };
            if byte >> 4 > LOGO || world.cells.len() + run > CELLS {
                return None;
            }

            world.cells.extend(std::iter::repeat_n(fresh(byte >> 4, waiting), run));
        }

        (world.cells.len() == CELLS).then_some(world)
    }

    /// Write the world as pixels: four bytes a cell, red, green, blue, and opaque.
    pub fn render(&self, pixels: &mut [u8]) {
        let shimmer = self.tick / 6;

        for (at, (cell, pixel)) in self.cells.iter().zip(pixels.chunks_exact_mut(4)).enumerate() {
            let kind = cell & KIND;
            let (x, y) = ((at % WIDTH) as u32, (at / WIDTH) as u32);
            let shade = match kind {
                EMPTY => 0,
                WATER | LAVA | STEAM => grain(x, y, shimmer),
                FIRE => grain(x, y, self.tick),
                _ => grain(x, y, 0),
            };

            pixel.copy_from_slice(&COLORS[usize::from(kind)][shade as usize % 4]);
        }
    }
}

impl Default for World {
    fn default() -> Self {
        Self::new()
    }
}

/// A new cell of some kind that hasn't had its turn. Cells that never move carry no mark.
fn fresh(kind: u8, waiting: u8) -> u8 {
    if matches!(kind, EMPTY | WALL | LOGO) { kind } else { kind | waiting }
}

/// A number that is the same for a cell each time it's asked, and unlike its neighbors'.
fn grain(x: u32, y: u32, salt: u32) -> u32 {
    let mut grain = x.wrapping_mul(0x9e37_79b1) ^ y.wrapping_mul(0x85eb_ca77) ^ salt.wrapping_mul(0xc2b2_ae3d);
    grain ^= grain >> 15;
    grain = grain.wrapping_mul(0x2c1b_3c6d);
    grain ^ grain >> 12
}

const fn rgb(color: u32) -> [u8; 4] {
    [(color >> 16) as u8, (color >> 8) as u8, color as u8, 255]
}

const fn shades(colors: [u32; 4]) -> [[u8; 4]; 4] {
    [rgb(colors[0]), rgb(colors[1]), rgb(colors[2]), rgb(colors[3])]
}

/// Four shades of each element, in the order of their numbers.
const COLORS: [[[u8; 4]; 4]; 10] = [
    shades([0x0b0b11, 0x0b0b11, 0x0b0b11, 0x0b0b11]),
    shades([0x8b8b98, 0x83838f, 0x9393a0, 0x7b7b87]),
    shades([0xe6c27a, 0xdcb468, 0xf0cf8c, 0xd4aa5c]),
    shades([0x2f7fe0, 0x3a8bea, 0x2874d4, 0x4595f0]),
    shades([0x3fae5a, 0x37a050, 0x49ba64, 0x2f9247]),
    shades([0xff7a1a, 0xffb02e, 0xff4d0d, 0xffd24a]),
    shades([0xe8420f, 0xf2600f, 0xd93a0c, 0xff7a1a]),
    shades([0x8fa3b8, 0x7f93a8, 0x9db1c6, 0x73879c]),
    shades([0x5d5d68, 0x55555f, 0x666672, 0x4e4e58]),
    shades([0xff2d20, 0xf52b1e, 0xff3a2d, 0xff2d20]),
];

#[cfg(test)]
mod tests {
    use super::*;

    const RIGHT: u16 = WIDTH as u16 - 1;
    const BOTTOM: u16 = HEIGHT as u16 - 1;

    fn count(world: &World, kind: u8) -> usize {
        (0..CELLS).filter(|at| world.at(at % WIDTH, at / WIDTH) == kind).count()
    }

    /// A bit of everything, poured all over, the same each time.
    fn strokes_at(tick: u32) -> Vec<Stroke> {
        let element = PAINTABLE[(tick / 45) as usize % PAINTABLE.len()];
        let (x, y) = ((tick * 7 % 190 + 10) as u16, (tick * 3 % 200 + 20) as u16);

        match tick % 9 {
            0 => vec![Stroke { element, radius: 1 + (tick % 3) as u16, from: (x, y), to: (x + 9, y + 4) }],
            4 => vec![Stroke { element: WATER, radius: 3, from: (x, 20), to: (x, 20) }],
            _ => Vec::new(),
        }
    }

    fn run(world: &mut World, ticks: u32) {
        for _ in 0..ticks {
            for stroke in strokes_at(world.tick) {
                world.paint(&stroke);
            }
            world.step();
        }
    }

    #[test]
    fn a_world_loaded_part_way_stays_in_step() {
        let mut whole = World::new();
        whole.tick = FLIP_TICKS - 901;
        run(&mut whole, 601);

        // People vote gravity over, which puts off its next turn by itself...
        whole.turn();
        let mut loaded = World::decode(whole.tick, &whole.encode()).expect("its own bytes load");
        assert_eq!(loaded.hash(), whole.hash());

        // Past when gravity would have turned back on the clock, with everything the rules do in play...
        run(&mut whole, 600);
        run(&mut loaded, 600);
        assert_eq!(whole.gravity(), -1);
        assert_eq!(loaded.hash(), whole.hash());
        assert!(loaded == whole);

        // And on through its next turn...
        run(&mut whole, 4800);
        run(&mut loaded, 4800);
        assert_eq!(whole.gravity(), 1);
        assert!(loaded == whole);
    }

    #[test]
    fn nothing_is_made_or_lost_when_sand_falls() {
        let mut world = World::blank();
        world.paint(&Stroke { element: SAND, radius: 3, from: (30, 30), to: (185, 30) });
        let poured = count(&world, SAND);

        for _ in 0..600 {
            world.step();
        }

        let fallen = (0..CELLS).filter(|at| at / WIDTH > HEIGHT - 40 && world.at(at % WIDTH, at / WIDTH) == SAND).count();
        assert!(poured > 400, "the stroke poured {poured} grains");
        assert_eq!(count(&world, SAND), poured);
        assert_eq!(fallen, poured, "every grain reached the floor");
    }

    #[test]
    fn water_finds_its_level() {
        let mut world = World::blank();
        world.paint(&Stroke { element: WATER, radius: 3, from: (10, 200), to: (150, 200) });
        let poured = count(&world, WATER);

        for _ in 0..3000 {
            world.step();
        }

        // Poured in one corner, it ends as full rows on the floor with one part row on top...
        let deep = poured / WIDTH;
        assert!(deep >= 1, "the stroke poured {poured} cells");
        assert_eq!(count(&world, WATER), poured);
        for x in 0..WIDTH {
            assert_eq!(world.at(x, HEIGHT - deep), WATER, "column {x} is short");
            assert_eq!(world.at(x, HEIGHT - deep - 2), EMPTY, "column {x} stands too high");
        }
    }

    #[test]
    fn gravity_turns_over_and_drawn_walls_crumble() {
        let mut world = World::new();
        let logo = count(&world, LOGO);
        world.paint(&Stroke { element: WALL, radius: 3, from: (20, 40), to: (60, 40) });
        world.tick = FLIP_TICKS - 1;
        assert_eq!(world.gravity(), 1);

        world.step();
        assert_eq!(world.gravity(), -1);
        assert_eq!(count(&world, WALL), 0);
        assert_eq!(count(&world, LOGO), logo);
    }

    #[test]
    fn a_stroke_never_touches_the_logo() {
        let mut world = World::new();
        let before = count(&world, LOGO);

        for element in PAINTABLE {
            world.paint(&Stroke { element, radius: MAX_RADIUS, from: (0, 0), to: (RIGHT, BOTTOM) });
            world.paint(&Stroke { element, radius: MAX_RADIUS, from: (RIGHT, 0), to: (0, BOTTOM) });
        }

        assert!(before > 500);
        assert_eq!(count(&world, LOGO), before);
    }

    #[test]
    fn a_stroke_off_the_world_is_not_allowed() {
        let stroke = Stroke { element: SAND, radius: 3, from: (0, 0), to: (RIGHT, BOTTOM) };

        assert!(stroke.is_allowed());
        assert!(!Stroke { to: (RIGHT + 1, BOTTOM), ..stroke }.is_allowed());
        assert!(!Stroke { from: (0, BOTTOM + 1), ..stroke }.is_allowed());
        assert!(!Stroke { radius: MAX_RADIUS + 1, ..stroke }.is_allowed());
        assert!(!Stroke { radius: 0, ..stroke }.is_allowed());
        assert!(!Stroke { element: LOGO, ..stroke }.is_allowed());
    }

    #[test]
    fn bytes_that_are_not_a_world_do_not_load() {
        let world = World::new();
        let bytes = world.encode();

        assert!(World::decode(0, &bytes[..bytes.len() - 1]).is_none());
        assert!(World::decode(0, &[bytes.as_slice(), &[0x11]].concat()).is_none());
        assert!(World::decode(0, &[0xa0]).is_none());
        assert!(World::decode(0, &vec![0xf1; CELLS]).is_none());
    }
}
