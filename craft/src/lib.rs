//! The rules of Cratecraft's world, at /cratecraft: blocks people build with, and sand and water
//! that fall and flow through what they build.
//!
//! The server steps one world, and every page steps its own copy of it with this same code, built
//! as WebAssembly. Only edits cross the network, so a step must come out the same everywhere: the
//! rules use whole numbers only, and their randomness comes from a cell's place and the tick.
//!
//! A step only visits the chunks where something changed lately. That is safe because the rules
//! only move a cell when it has somewhere to go, whatever the tick: a cell that couldn't move the
//! last time it was visited, with nothing near it changed since, can't move now either. So a page
//! that loads a world and visits every chunk comes out the same as the server, which visits a few.

#[cfg(target_arch = "wasm32")]
mod wasm;

/// The world is WIDTH across (x), HEIGHT tall (y, up) and DEPTH deep (z), in cells.
pub const WIDTH: usize = 128;
pub const HEIGHT: usize = 64;
pub const DEPTH: usize = 128;
pub const CELLS: usize = WIDTH * HEIGHT * DEPTH;
pub const TICKS_PER_SECOND: u32 = 30;
/// Edits land on every tick that this divides, and at no other time. A page that has heard about
/// one of those ticks knows everything that happens before the next.
pub const TICKS_PER_BEAT: u32 = 2;
/// A step visits the world a chunk of CHUNK × CHUNK × CHUNK cells at a time.
pub const CHUNK: usize = 16;

pub const EMPTY: u8 = 0;
/// Blocks people build with, in the brand's colours. They stay where they're put.
pub const CHARCOAL: u8 = 1;
pub const SLATE: u8 = 2;
pub const TECH_GRAY: u8 = 3;
pub const WHITE: u8 = 4;
pub const BLOSSOM: u8 = 5;
pub const ENERGY: u8 = 6;
pub const RED: u8 = 7;
/// Sand falls and slides off piles, and sinks through water.
pub const SAND: u8 = 8;
/// Water falls, and runs toward the nearest edge it can fall off.
pub const WATER: u8 = 9;
/// The floor, and the Laravel logo and Springloaded's marks standing on it, which nothing moves or erases.
pub const FLOOR: u8 = 10;
pub const LOGO: u8 = 11;
pub const SPRINGLOADED: u8 = 12;
const KINDS: u8 = 13;

/// What a page may place. `EMPTY` erases.
pub const PLACEABLE: [u8; 10] = [EMPTY, CHARCOAL, SLATE, TECH_GRAY, WHITE, BLOSSOM, ENERGY, RED, SAND, WATER];
/// Set on an edit's kind, it replaces whatever is there, the floor and logo too. Only the server
/// sends these, to roll edits back.
pub const FORCE: u8 = 0x80;
/// No more sand or water can be placed once this much is in the world.
pub const MAX_LOOSE: usize = CELLS / 8;

/// How far water looks for an edge to run to.
const REACH: usize = 4;
/// How far a change reaches: what a cell's rules read.
const WAKE: usize = REACH + 1;

/// The bytes before the cells: a mark no rules from before had, then the world's size. A page with
/// other rules can't read a world, and loads afresh, and a server can't read a world it kept with
/// other rules, and starts a new one. The mark changes when a new world should replace kept ones.
const MARK: u8 = 0xc4;
const HEADER: usize = 4;

const SIDES: [(i32, i32); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];

/// One cell changed by a person, or by the server rolling edits back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edit {
    pub kind: u8,
    pub x: u16,
    pub y: u16,
    pub z: u16,
}

impl Edit {
    /// Whether a page may send this edit: something it may place, above the floor.
    pub fn is_allowed(&self) -> bool {
        PLACEABLE.contains(&self.kind)
            && usize::from(self.x) < WIDTH
            && (1..HEIGHT).contains(&usize::from(self.y))
            && usize::from(self.z) < DEPTH
    }
}

#[derive(Clone)]
pub struct World {
    /// How many steps the world has taken.
    pub tick: u32,
    width: usize,
    height: usize,
    depth: usize,
    /// Each cell's kind, x fastest, then z, then y from the floor up.
    cells: Vec<u8>,
    /// The tick after the one each cell last moved on, so a cell moves once a step.
    moved: Vec<u32>,
    /// For each chunk, the last tick it is visited on, which a change near it pushes on.
    awake: Vec<u32>,
    /// For each chunk, whether it changed since the page last drew it.
    dirty: Vec<u8>,
    /// How much sand and water there is.
    loose: usize,
}

impl World {
    /// A world of this size with nothing but the floor in it.
    pub fn sized(width: usize, height: usize, depth: usize) -> Self {
        assert!(width % CHUNK == 0 && height % CHUNK == 0 && depth % CHUNK == 0);
        let cells = width * height * depth;
        let chunks = cells / (CHUNK * CHUNK * CHUNK);
        let mut cells = vec![EMPTY; cells];
        cells[..width * depth].fill(FLOOR);

        Self { tick: 0, width, height, depth, cells, moved: vec![0; width * height * depth], awake: vec![1; chunks], dirty: vec![1; chunks], loose: 0 }
    }

    /// An empty world of the game's size.
    pub fn blank() -> Self {
        Self::sized(WIDTH, HEIGHT, DEPTH)
    }

    /// A new world: the Laravel logo standing in the middle, drawn as `#`s in resources/logo.txt at
    /// half size, with a dune of sand against it, a pool of water in front, and Springloaded's mark,
    /// from resources/springloaded.txt, standing on either side of the pool.
    pub fn new() -> Self {
        let mut world = Self::blank();
        let rows: Vec<&[u8]> = include_str!("../../resources/logo.txt").lines().map(str::as_bytes).collect();
        let (tall, wide) = (rows.len() / 2, rows[0].len() / 2);
        let (left, back) = ((WIDTH - wide) / 2, DEPTH / 2 + 8);

        for y in 0..tall {
            for x in 0..wide {
                // A cell is drawn when most of the four it stands for are, so the strokes stay crisp...
                let drawn = (0..4).filter(|corner| rows[2 * y + corner / 2][2 * x + corner % 2] == b'#').count() >= 2;
                if drawn {
                    // The camera starts in front, looking toward +z, where +x is on its left...
                    for z in back..back + 3 {
                        world.set(left + wide - 1 - x, tall - y, z, LOGO);
                    }
                }
            }
        }

        let mark: Vec<&[u8]> = include_str!("../../resources/springloaded.txt").lines().map(str::as_bytes).collect();
        for left in [6, WIDTH - 6 - mark[0].len()] {
            for (y, row) in mark.iter().enumerate() {
                for (x, &cell) in row.iter().enumerate() {
                    if cell == b'#' {
                        for z in 30..33 {
                            world.set(left + row.len() - 1 - x, mark.len() - y, z, SPRINGLOADED);
                        }
                    }
                }
            }
        }

        for z in 0..DEPTH {
            for x in 0..WIDTH {
                // A dune behind the logo, highest in the middle...
                let behind = z as i32 - (back as i32 + 3);
                let across = (x as i32 - WIDTH as i32 / 2).abs();
                let dune = (12 - behind.abs() / 2 - across / 5).max(0) as usize;
                for y in 1..=dune {
                    world.set(x, y, z, SAND);
                }

                // ...and a pool in front of it, in a low wall of Tech Gray.
                let (dx, dz) = (x as i32 - WIDTH as i32 / 2, z as i32 - 26);
                let round = dx * dx + 4 * dz * dz;
                if round < 26 * 26 {
                    world.set(x, 1, z, WATER);
                    world.set(x, 2, z, WATER);
                } else if round < 28 * 28 {
                    for y in 1..=3 {
                        world.set(x, y, z, TECH_GRAY);
                    }
                }
            }
        }

        world
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    pub fn depth(&self) -> usize {
        self.depth
    }

    /// What is in a cell.
    pub fn at(&self, x: usize, y: usize, z: usize) -> u8 {
        self.cells[self.index(x, y, z)]
    }

    /// How much sand and water there is.
    pub fn loose(&self) -> usize {
        self.loose
    }

    /// How many chunks the next step will visit.
    pub fn awake(&self) -> usize {
        self.awake.iter().filter(|&&until| until >= self.tick).count()
    }

    /// A number that differs when two worlds do.
    pub fn hash(&self) -> u32 {
        let mut hash = 0x811c_9dc5 ^ self.tick;
        for &cell in &self.cells {
            hash = (hash ^ u32::from(cell)).wrapping_mul(0x0100_0193);
        }

        hash
    }

    /// Change one cell, if the edit may. Returns what was there before when it changed.
    pub fn edit(&mut self, edit: &Edit) -> Option<u8> {
        let force = edit.kind & FORCE != 0;
        let kind = edit.kind & !FORCE;
        let (x, y, z) = (usize::from(edit.x), usize::from(edit.y), usize::from(edit.z));
        if kind >= KINDS || x >= self.width || y >= self.height || z >= self.depth || (!force && y == 0) {
            return None;
        }

        let there = self.at(x, y, z);
        let may = force
            || match kind {
                EMPTY => !matches!(there, EMPTY | FLOOR | LOGO | SPRINGLOADED),
                WATER => there == EMPTY,
                _ => matches!(there, EMPTY | WATER),
            };
        let full = !force && is_loose(kind) && !is_loose(there) && self.loose >= self.max_loose();
        if !may || full || there == kind {
            return None;
        }

        self.set(x, y, z, kind);
        Some(there)
    }

    /// The most sand and water a world of this size takes.
    fn max_loose(&self) -> usize {
        self.cells.len() / 8
    }

    /// Advance the world by one tick.
    pub fn step(&mut self) {
        let tick = self.tick;
        let stamp = tick.wrapping_add(1);
        let (across, deep) = (self.width / CHUNK, self.depth / CHUNK);

        // From the floor up, so that a column falls together, and from alternating sides, so that nothing leans...
        for y in 1..self.height {
            let flip_x = (tick as usize + y) & 1 == 1;
            let flip_z = (tick >> 1) & 1 == 1;
            let layer = y / CHUNK * deep;

            for row in 0..self.depth {
                let z = if flip_z { self.depth - 1 - row } else { row };
                let line = (layer + z / CHUNK) * across;

                for column in 0..across {
                    let cx = if flip_x { across - 1 - column } else { column };
                    if self.awake[line + cx] < tick {
                        continue;
                    }

                    for offset in 0..CHUNK {
                        let x = cx * CHUNK + if flip_x { CHUNK - 1 - offset } else { offset };
                        let at = self.index(x, y, z);
                        let kind = self.cells[at];
                        if !is_loose(kind) || self.moved[at] == stamp {
                            continue;
                        }

                        if kind == SAND {
                            self.sand(x, y, z, stamp);
                        } else {
                            self.water(x, y, z, stamp);
                        }
                    }
                }
            }
        }

        self.tick = stamp;
    }

    /// Sand falls, sinks through water, and slides off a pile down one of its four sides.
    fn sand(&mut self, x: usize, y: usize, z: usize, stamp: u32) {
        if is_open(self.at(x, y - 1, z)) {
            return self.swap((x, y, z), (x, y - 1, z), stamp);
        }

        for (dx, dz) in self.sides(x, y, z) {
            let Some((sx, sz)) = self.beside(x, z, dx, dz, 1) else { continue };
            if is_open(self.at(sx, y, sz)) && is_open(self.at(sx, y - 1, sz)) {
                return self.swap((x, y, z), (sx, y - 1, sz), stamp);
            }
        }
    }

    /// Water falls, and where it can't, runs a cell toward the nearest edge it could fall off.
    fn water(&mut self, x: usize, y: usize, z: usize, stamp: u32) {
        if self.at(x, y - 1, z) == EMPTY {
            return self.swap((x, y, z), (x, y - 1, z), stamp);
        }

        let mut nearest: Option<(usize, usize, usize)> = None;
        for (dx, dz) in self.sides(x, y, z) {
            for far in 1..=REACH {
                if nearest.is_some_and(|(_, _, near)| near <= far) {
                    break;
                }
                let Some((sx, sz)) = self.beside(x, z, dx, dz, far) else { break };
                if self.at(sx, y, sz) != EMPTY {
                    break;
                }
                if self.at(sx, y - 1, sz) == EMPTY {
                    let (nx, nz) = self.beside(x, z, dx, dz, 1).unwrap();
                    nearest = Some((nx, nz, far));
                    break;
                }
            }
        }

        if let Some((nx, nz, far)) = nearest {
            let to = if far == 1 { (nx, y - 1, nz) } else { (nx, y, nz) };
            self.swap((x, y, z), to, stamp);
        }
    }

    /// The four sides in an order that is random, the same for a cell on a tick everywhere.
    fn sides(&self, x: usize, y: usize, z: usize) -> [(i32, i32); 4] {
        let roll = roll(x as u32, y as u32, z as u32, self.tick);
        let (first, turn) = ((roll & 3) as usize, if roll & 4 == 0 { 1 } else { 3 });

        std::array::from_fn(|n| SIDES[(first + n * turn) % 4])
    }

    /// The cell `far` cells to one side, unless that is past the edge of the world.
    fn beside(&self, x: usize, z: usize, dx: i32, dz: i32, far: usize) -> Option<(usize, usize)> {
        let x = x.checked_add_signed(dx as isize * far as isize).filter(|&x| x < self.width)?;
        let z = z.checked_add_signed(dz as isize * far as isize).filter(|&z| z < self.depth)?;

        Some((x, z))
    }

    /// Move a cell into another, and what was there into the cell it left.
    fn swap(&mut self, from: (usize, usize, usize), to: (usize, usize, usize), stamp: u32) {
        let (a, b) = (self.index(from.0, from.1, from.2), self.index(to.0, to.1, to.2));
        self.cells.swap(a, b);
        self.moved[a] = stamp;
        self.moved[b] = stamp;
        self.wake(from);
        self.wake(to);
    }

    /// Put a kind in a cell, outside of a step's rules.
    fn set(&mut self, x: usize, y: usize, z: usize, kind: u8) {
        let at = self.index(x, y, z);
        self.loose = self.loose + usize::from(is_loose(kind)) - usize::from(is_loose(self.cells[at]));
        self.cells[at] = kind;
        self.wake((x, y, z));
    }

    /// A cell changed: visit every chunk its change could reach, for the rest of this step and the
    /// next, and draw its own again.
    fn wake(&mut self, (x, y, z): (usize, usize, usize)) {
        let (across, deep) = (self.width / CHUNK, self.depth / CHUNK);
        let span = |at: usize, size: usize| at.saturating_sub(WAKE) / CHUNK..=(at + WAKE).min(size - 1) / CHUNK;
        let until = self.tick.wrapping_add(1);

        for cy in span(y, self.height) {
            for cz in span(z, self.depth) {
                for cx in span(x, self.width) {
                    self.awake[(cy * deep + cz) * across + cx] = until;
                }
            }
        }
        self.dirty[(y / CHUNK * deep + z / CHUNK) * across + x / CHUNK] = 1;
    }

    fn index(&self, x: usize, y: usize, z: usize) -> usize {
        (y * self.depth + z) * self.width + x
    }

    /// The world as bytes for a page or the bucket: its size, then runs of one kind of cell.
    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = vec![MARK, (self.width / CHUNK) as u8, (self.height / CHUNK) as u8, (self.depth / CHUNK) as u8];
        let mut cells = self.cells.iter().peekable();

        while let Some(&kind) = cells.next() {
            let mut run = 1usize;
            while run < 0xffff + 16 && cells.next_if_eq(&&kind).is_some() {
                run += 1;
            }

            if run < 16 {
                bytes.push(kind << 4 | run as u8);
            } else {
                bytes.push(kind << 4);
                bytes.extend(((run - 16) as u16).to_le_bytes());
            }
        }

        bytes
    }

    /// The world that [`encode`](Self::encode) wrote at this tick, if the bytes are one. Every
    /// chunk is visited on its first steps.
    pub fn decode(tick: u32, bytes: &[u8]) -> Option<Self> {
        let [MARK, across @ 1..=255, tall @ 1..=255, deep @ 1..=255, ..] = *bytes else { return None };
        let (width, height, depth) = (usize::from(across) * CHUNK, usize::from(tall) * CHUNK, usize::from(deep) * CHUNK);
        let mut world = Self::sized(width, height, depth);
        world.tick = tick;
        world.awake.fill(tick.wrapping_add(1));
        world.cells.clear();
        let mut bytes = bytes[HEADER..].iter();

        while let Some(&byte) = bytes.next() {
            let run = match byte & 0x0f {
                0 => usize::from(u16::from_le_bytes([*bytes.next()?, *bytes.next()?])) + 16,
                run => usize::from(run),
            };
            if byte >> 4 >= KINDS || world.cells.len() + run > world.moved.len() {
                return None;
            }
            world.cells.extend(std::iter::repeat_n(byte >> 4, run));
        }

        if world.cells.len() != world.moved.len() {
            return None;
        }
        world.loose = world.cells.iter().filter(|&&kind| is_loose(kind)).count();

        Some(world)
    }

    /// The cells, x fastest, then z, then y from the floor up.
    pub fn cells(&self) -> &[u8] {
        &self.cells
    }

    /// Which chunks changed since [`drawn`](Self::drawn), one byte each.
    pub fn dirty(&self) -> &[u8] {
        &self.dirty
    }

    /// The page has drawn every chunk as it is now.
    pub fn drawn(&mut self) {
        self.dirty.fill(0);
    }
}

impl Default for World {
    fn default() -> Self {
        Self::new()
    }
}

fn is_loose(kind: u8) -> bool {
    kind == SAND || kind == WATER
}

/// What sand can fall into.
fn is_open(kind: u8) -> bool {
    kind == EMPTY || kind == WATER
}

/// A number from a cell's place and the tick, the same everywhere and unlike its neighbours'.
fn roll(x: u32, y: u32, z: u32, tick: u32) -> u32 {
    let mut hash = x.wrapping_mul(0x9e37_79b1) ^ y.wrapping_mul(0x85eb_ca77) ^ z.wrapping_mul(0xc2b2_ae3d) ^ tick.wrapping_mul(0x27d4_eb2f);
    hash ^= hash >> 15;
    hash = hash.wrapping_mul(0x2c1b_3c6d);
    hash ^= hash >> 12;
    hash = hash.wrapping_mul(0x297a_2d39);
    hash ^ hash >> 15
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(world: &mut World, kind: u8, x: usize, y: usize, z: usize) {
        world.edit(&Edit { kind, x: x as u16, y: y as u16, z: z as u16 });
    }

    #[test]
    fn sand_falls_and_piles_up() {
        let mut world = World::sized(16, 16, 16);
        for _ in 0..9 {
            place(&mut world, SAND, 8, 12, 8);
            for _ in 0..20 {
                world.step();
            }
        }

        // Nine grains dropped on one spot make a low pile, not a column, and every grain rests on something...
        let grains: Vec<_> = (1..16)
            .flat_map(|y| (0..16).flat_map(move |z| (0..16).map(move |x| (x, y, z))))
            .filter(|&(x, y, z)| world.at(x, y, z) == SAND)
            .collect();
        assert_eq!((grains.len(), world.loose()), (9, 9));
        assert_eq!(world.at(8, 1, 8), SAND);
        assert!(grains.iter().all(|&(_, y, _)| y <= 2));
        assert!(grains.iter().all(|&(x, y, z)| world.at(x, y - 1, z) != EMPTY));
    }

    #[test]
    fn water_runs_off_an_edge_and_sand_sinks_through_it() {
        let mut world = World::sized(16, 16, 16);
        // A shelf at y 4 from x 2 to 6, with water on its middle and its edge three cells away...
        for x in 2..=6 {
            place(&mut world, CHARCOAL, x, 4, 8);
        }
        place(&mut world, WATER, 4, 5, 8);
        for _ in 0..30 {
            world.step();
        }
        assert_eq!(world.at(4, 5, 8), EMPTY);
        assert_eq!(world.at(4, 4, 8), CHARCOAL);
        assert_eq!((1..16).filter(|&y| (0..16).any(|x| (0..16).any(|z| world.at(x, y, z) == WATER))).collect::<Vec<_>>(), vec![1]);

        // Sand dropped into a pool ends up under its water.
        let mut world = World::sized(16, 16, 16);
        place(&mut world, WATER, 8, 1, 8);
        for (dx, dz) in SIDES {
            for y in 1..=2 {
                place(&mut world, SLATE, (8 + dx) as usize, y, (8 + dz) as usize);
            }
        }
        place(&mut world, SAND, 8, 10, 8);
        for _ in 0..30 {
            world.step();
        }
        assert_eq!((world.at(8, 1, 8), world.at(8, 2, 8)), (SAND, WATER));
    }

    #[test]
    fn people_cant_erase_the_floor_or_the_logos_and_the_server_can() {
        let mut world = World::new();
        let logo = (0..world.cells.len()).find(|&at| world.cells[at] == LOGO).unwrap();
        let (x, rest) = (logo % WIDTH, logo / WIDTH);
        let (z, y) = (rest % DEPTH, rest / DEPTH);
        let erase = |kind| Edit { kind, x: x as u16, y: y as u16, z: z as u16 };

        assert_eq!(world.clone().edit(&erase(EMPTY)), None);
        assert_eq!(world.edit(&Edit { kind: EMPTY, x: 3, y: 0, z: 3 }), None);
        assert_eq!(world.edit(&erase(EMPTY | FORCE)), Some(LOGO));
        assert_eq!(world.at(x, y, z), EMPTY);

        let mark = (0..world.cells.len()).find(|&at| world.cells[at] == SPRINGLOADED).unwrap();
        let (x, rest) = (mark % WIDTH, mark / WIDTH);
        let (z, y) = (rest % DEPTH, rest / DEPTH);
        assert_eq!(world.edit(&Edit { kind: EMPTY, x: x as u16, y: y as u16, z: z as u16 }), None);
        assert_eq!(world.at(x, y, z), SPRINGLOADED);
    }

    /// A step of a world that visits every chunk, which is what skipping the quiet ones must match.
    fn step_everywhere(world: &mut World) {
        world.awake.fill(world.tick.wrapping_add(1));
        world.step();
    }

    /// The server's world, which visits only the chunks where something changed, stays the same
    /// as one that visits every chunk, and as a page's that loaded it partway, through bursts of
    /// edits with quiet spells between them.
    #[test]
    fn skipping_quiet_chunks_changes_nothing() {
        let mut server = World::new();
        let mut everywhere = server.clone();
        let mut page: Option<World> = None;
        let mut seed = 7u32;

        for tick in 0..1600u32 {
            // Edits gather where four chunks meet, so that what one does reaches into the others...
            if tick % TICKS_PER_BEAT == 0 && tick % 200 < 60 {
                for _ in 0..4 {
                    seed = roll(seed, 1, 2, 3);
                    let kinds = [SAND, WATER, WATER, CHARCOAL, SLATE, EMPTY, EMPTY];
                    let edit = Edit {
                        kind: kinds[(seed % 7) as usize],
                        x: 40 + (seed >> 4) as u16 % 16,
                        y: 1 + (seed >> 12) as u16 % 8,
                        z: 40 + (seed >> 20) as u16 % 16,
                    };
                    for world in [&mut server, &mut everywhere].into_iter().chain(page.as_mut()) {
                        world.edit(&edit);
                    }
                }
            }
            if tick == 500 {
                page = World::decode(server.tick, &server.encode());
            }

            server.step();
            step_everywhere(&mut everywhere);
            assert_eq!(server.hash(), everywhere.hash(), "on tick {tick}");
            if let Some(page) = &mut page {
                page.step();
                assert_eq!(page.hash(), server.hash(), "on tick {tick}");
            }
        }

        assert!(server.awake() < server.awake.len() / 4);
    }

    /// Water three cells from the edge of its chunk notices a drop opening in the next chunk,
    /// even after everything near it has gone quiet.
    #[test]
    fn a_change_wakes_the_chunk_next_door() {
        let mut server = World::sized(32, 16, 16);
        // A table top more than REACH from its edges all round...
        for x in 10..=20 {
            for z in 3..=13 {
                place(&mut server, CHARCOAL, x, 1, z);
            }
        }
        place(&mut server, WATER, 15, 2, 8);
        for _ in 0..10 {
            server.step();
        }
        assert_eq!((server.awake(), server.at(15, 2, 8)), (0, WATER));

        let mut everywhere = server.clone();
        for world in [&mut server, &mut everywhere] {
            place(world, EMPTY, 18, 1, 8);
        }
        for _ in 0..10 {
            server.step();
            step_everywhere(&mut everywhere);
        }
        assert_eq!(server.cells, everywhere.cells);
        assert_eq!(server.at(15, 2, 8), EMPTY);
    }

    #[test]
    fn a_world_reads_back_as_it_was_written() {
        let world = World::new();
        let read = World::decode(world.tick, &world.encode()).unwrap();

        assert_eq!(read.cells, world.cells);
        assert_eq!(read.loose(), world.loose());
        assert!(World::decode(0, &[MARK, 1, 1, 1, 0x05]).is_none());
        assert!(world.encode().len() < 64 * 1024);
    }
}
