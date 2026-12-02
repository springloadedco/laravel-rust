//! The rules of the game. This module does no I/O and keeps its own clock, so a test can play
//! whole rounds in memory.
//!
//! Everyone starts a round as an artisan, except a few who hatch as crabs. A crab that touches an
//! artisan pinches them, and they become a crab too. The round ends when no artisans are left or
//! when time runs out. Bots fill the arena while few people are playing.

use std::collections::{HashMap, VecDeque};

use super::bots;

pub type Id = u16;

pub const TICKS_PER_SECOND: u32 = 60;
pub const DT: f32 = 1.0 / TICKS_PER_SECOND as f32;

/// A player's body, in arena units.
pub const RADIUS: f32 = 22.0;
pub const ARTISAN_SPEED: f32 = 300.0;
pub const CRAB_SPEED: f32 = 306.0;
/// How quickly a player's velocity reaches the way they steer, per second.
pub const ACCELERATION: f32 = 14.0;
/// A dash multiplies speed by this, in one direction, for DASH_SECONDS.
pub const DASH_BOOST: f32 = 2.3;
pub const DASH_SECONDS: f32 = 0.3;
pub const ARTISAN_DASH_COOLDOWN: f32 = 3.0;
pub const CRAB_DASH_COOLDOWN: f32 = 2.4;
/// How far apart a crab's and an artisan's centers are, across and up and down, when their
/// drawings touch. The crab's claws and the elephant's ears reach out sideways, so they touch from
/// further apart side by side than one above the other, and an ellipse between fits the diagonals.
pub const PINCH_REACH: (f32, f32) = (66.0, 48.0);
/// A player's screen shows everyone else as they were a moment ago, from the trip their snapshots
/// take and the time the page waits to draw between them. A crab's pinches are also judged by what
/// its screen showed, as long ago as this at most.
pub const MAX_REWIND_SECONDS: f32 = 0.3;
const REWIND_TICKS: usize = (MAX_REWIND_SECONDS * TICKS_PER_SECOND as f32) as usize;
/// How long the round's first crabs stay in their shells while everyone else scatters.
pub const HATCH_SECONDS: f32 = 3.0;
/// How long someone who was just pinched takes to turn into a crab.
pub const TURN_SECONDS: f32 = 1.0;
/// How long someone who joins during a round can't be pinched.
pub const SHIELD_SECONDS: f32 = 3.0;
pub const ROUND_SECONDS: f32 = 90.0;
pub const INTERMISSION_SECONDS: f32 = 10.0;
/// Bots keep at least this many players in the arena.
pub const MIN_POPULATION: usize = 12;
pub const MAX_PLAYERS: usize = 600;

pub const POINTS_PER_PINCH: u32 = 25;
pub const SURVIVAL_BONUS: u32 = 50;
/// Only an artisan who lasted this long gets the survival bonus, so joining late doesn't earn it.
const SURVIVAL_BONUS_AFTER: f32 = 45.0;

/// Arena units squared for each player, which keeps the arena as crowded at 300 players as at 12.
const AREA_PER_PLAYER: f32 = 360_000.0;

/// A small, fast random number generator (xorshift), seeded so tests can replay a game.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    /// A number from 0 up to, but not including, 1.
    pub fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn between(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.unit()
    }

    pub fn chance(&mut self, probability: f32) -> bool {
        self.unit() < probability
    }

    pub fn below(&mut self, count: usize) -> usize {
        (self.next() % count as u64) as usize
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pillar {
    pub x: f32,
    pub y: f32,
    pub r: f32,
}

#[derive(Clone, Debug)]
pub struct Arena {
    pub width: f32,
    pub height: f32,
    pub pillars: Vec<Pillar>,
}

impl Arena {
    /// An arena with room for `population` players, 4 wide for every 3 tall, with pillars to
    /// dodge around.
    fn for_population(population: usize, rng: &mut Rng) -> Self {
        let area = population.clamp(10, 400) as f32 * AREA_PER_PLAYER;
        let width = (area * 4.0 / 3.0).sqrt().round();
        let height = (area / width).round();

        let mut pillars: Vec<Pillar> = Vec::new();
        for _ in 0..(area / 420_000.0).round() as usize {
            // A pillar that doesn't fit after a few tries is left out...
            for _ in 0..30 {
                let r = rng.between(42.0, 84.0);
                let pillar = Pillar {
                    x: rng.between(r + 150.0, width - r - 150.0),
                    y: rng.between(r + 150.0, height - r - 150.0),
                    r,
                };
                let apart = |other: &Pillar| {
                    (other.x - pillar.x).hypot(other.y - pillar.y) >= other.r + pillar.r + 160.0
                };
                if pillars.iter().all(apart) {
                    pillars.push(pillar);
                    break;
                }
            }
        }

        Self { width, height, pillars }
    }

    /// Moves a body out of the walls and pillars, and stops it moving into them.
    pub fn contain(&self, x: &mut f32, y: &mut f32, vx: &mut f32, vy: &mut f32) {
        for pillar in &self.pillars {
            let (dx, dy) = (*x - pillar.x, *y - pillar.y);
            let reach = pillar.r + RADIUS;
            let distance_squared = dx * dx + dy * dy;
            if distance_squared >= reach * reach {
                continue;
            }
            let distance = distance_squared.sqrt().max(0.001);
            let (nx, ny) = (dx / distance, dy / distance);
            *x = pillar.x + nx * reach;
            *y = pillar.y + ny * reach;
            let inward = *vx * nx + *vy * ny;
            if inward < 0.0 {
                *vx -= inward * nx;
                *vy -= inward * ny;
            }
        }

        if *x < RADIUS || *x > self.width - RADIUS {
            *x = x.clamp(RADIUS, self.width - RADIUS);
            *vx = 0.0;
        }
        if *y < RADIUS || *y > self.height - RADIUS {
            *y = y.clamp(RADIUS, self.height - RADIUS);
            *vy = 0.0;
        }
    }

    /// A random spot that isn't inside a pillar.
    pub fn open_point(&self, rng: &mut Rng) -> (f32, f32) {
        loop {
            let x = rng.between(RADIUS * 2.0, self.width - RADIUS * 2.0);
            let y = rng.between(RADIUS * 2.0, self.height - RADIUS * 2.0);
            let clear = |pillar: &Pillar| (pillar.x - x).hypot(pillar.y - y) > pillar.r + RADIUS * 2.0;
            if self.pillars.iter().all(clear) {
                return (x, y);
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    /// Between rounds: the last round's result shows, and nobody can be pinched.
    Intermission { until: f64 },
    Running { started: f64, until: f64 },
}

pub struct Player {
    pub name: String,
    /// Who this player's points belong to. Bots have none.
    pub account: Option<String>,
    pub bot: Option<bots::Mind>,
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    /// The way the player wants to go, no longer than 1.
    steer: (f32, f32),
    /// The last way the player went, which a dash without steering follows.
    facing: (f32, f32),
    pub crab: bool,
    /// While hatching or turning into a crab, a player can't move or pinch.
    frozen_until: f64,
    shielded_until: f64,
    dash_until: f64,
    dash_ready_at: f64,
    dash_direction: (f32, f32),
    /// This round's pinches, and seconds spent as an artisan.
    pinches: u32,
    survived: f32,
    /// Where the player was at the end of each recent tick, latest last.
    trail: VecDeque<(f32, f32)>,
    /// How far behind the game's clock this player's screen shows everyone else, in seconds.
    sight_lag: f32,
}

impl Player {
    pub fn is_bot(&self) -> bool {
        self.bot.is_some()
    }

    /// The player's state as the bits each frame sends: crab, dashing, frozen, and shielded.
    pub fn flags(&self, now: f64) -> u8 {
        u8::from(self.crab)
            | u8::from(self.dash_until > now) << 1
            | u8::from(self.frozen_until > now) << 2
            | u8::from(self.shielded_until > now) << 3
    }

    /// Seconds until the player can dash again.
    pub fn dash_ready_in(&self, now: f64) -> f32 {
        (self.dash_ready_at - now).max(0.0) as f32
    }

    fn speed(&self) -> f32 {
        let pace = self.bot.as_ref().map_or(1.0, |mind| mind.pace(self.crab));
        pace * if self.crab { CRAB_SPEED } else { ARTISAN_SPEED }
    }
}

pub enum Event {
    Joined(Id),
    Left(Id),
    Pinched { by: Id, who: Id },
    /// Every crab left mid-round, so an artisan became one.
    Hatched(Id),
    RoundStarted,
    RoundEnded(Summary),
}

pub struct Summary {
    /// How long the round ran, without the hatching time.
    pub seconds: f32,
    pub survivors: Vec<Id>,
    /// The round's top pinchers and their pinches, best first.
    pub pinchers: Vec<(Id, u32)>,
    pub gains: Vec<Gain>,
}

/// What one person earned in a round.
pub struct Gain {
    pub id: Id,
    pub gained: u32,
    pub points: u32,
    pub pinches: u32,
    pub survived: bool,
}

struct Score {
    name: String,
    points: u32,
}

pub struct World {
    pub now: f64,
    pub tick: u32,
    pub arena: Arena,
    pub phase: Phase,
    players: Vec<Option<Player>>,
    free: Vec<Id>,
    scores: HashMap<String, Score>,
    events: Vec<Event>,
    rng: Rng,
    /// What the bots see each tick, kept between ticks to reuse its memory.
    sight: Vec<bots::Seen>,
}

impl World {
    pub fn new(seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        let mut world = Self {
            now: 0.0,
            tick: 0,
            arena: Arena::for_population(MIN_POPULATION, &mut rng),
            phase: Phase::Intermission { until: 3.0 },
            players: Vec::new(),
            free: Vec::new(),
            scores: HashMap::new(),
            events: Vec::new(),
            rng,
            sight: Vec::new(),
        };
        world.balance_bots();
        world
    }

    pub fn players(&self) -> impl Iterator<Item = (Id, &Player)> {
        self.players
            .iter()
            .enumerate()
            .filter_map(|(id, player)| Some((id as Id, player.as_ref()?)))
    }

    pub fn player(&self, id: Id) -> Option<&Player> {
        self.players.get(usize::from(id))?.as_ref()
    }

    pub fn population(&self) -> usize {
        self.players.len() - self.free.len()
    }

    /// How many crabs and how many artisans there are.
    pub fn sides(&self) -> (usize, usize) {
        let crabs = self.players().filter(|(_, player)| player.crab).count();
        (crabs, self.population() - crabs)
    }

    pub fn is_running(&self) -> bool {
        matches!(self.phase, Phase::Running { .. })
    }

    /// The people with the most points, best first, as their names and points.
    pub fn leaders(&self, count: usize) -> Vec<(&str, u32)> {
        let mut leaders: Vec<(&str, u32)> = self
            .scores
            .values()
            .filter(|score| score.points > 0)
            .map(|score| (score.name.as_str(), score.points))
            .collect();
        leaders.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        leaders.truncate(count);
        leaders
    }

    /// Everyone's points by the account they play for, as accounts, names and points.
    pub fn scores(&self) -> impl Iterator<Item = (&str, &str, u32)> {
        self.scores.iter().map(|(account, score)| (account.as_str(), score.name.as_str(), score.points))
    }

    /// Gives an account the points it earned before, on top of any it has earned since.
    pub fn restore_score(&mut self, account: String, name: String, points: u32) {
        self.scores.entry(account).or_insert(Score { name, points: 0 }).points += points;
    }

    pub fn drain_events(&mut self) -> std::vec::Drain<'_, Event> {
        self.events.drain(..)
    }

    /// Adds a person, who plays for the points of `account`. Returns `None` when the arena is full.
    pub fn join(&mut self, name: String, account: String) -> Option<Id> {
        if self.population() - self.bots() >= MAX_PLAYERS {
            return None;
        }
        let id = self.add(name, Some(account), None);
        self.balance_bots();
        Some(id)
    }

    pub fn leave(&mut self, id: Id) {
        self.remove(id);
        self.balance_bots();
    }

    /// Points a player the way they want to go. A vector longer than 1 counts as 1.
    pub fn steer(&mut self, id: Id, x: f32, y: f32) {
        let Some(player) = self.player_mut(id) else { return };
        let length = x.hypot(y);
        player.steer = if !length.is_finite() || length < 0.01 {
            (0.0, 0.0)
        } else {
            let scale = 1.0 / length.max(1.0);
            (x * scale, y * scale)
        };
    }

    /// Starts a dash, if the player's last one has recovered.
    pub fn dash(&mut self, id: Id) {
        let now = self.now;
        let Some(player) = self.player_mut(id) else { return };
        if player.dash_ready_at > now || player.frozen_until > now {
            return;
        }
        let (x, y) = player.steer;
        let length = x.hypot(y);
        player.dash_direction = if length > 0.01 { (x / length, y / length) } else { player.facing };
        player.dash_until = now + f64::from(DASH_SECONDS);
        let cooldown = if player.crab { CRAB_DASH_COOLDOWN } else { ARTISAN_DASH_COOLDOWN };
        player.dash_ready_at = now + f64::from(cooldown);
    }

    /// Notes that a player's screen shows everyone else as they were at `at` seconds on the game's
    /// clock, so that the player's pinches are judged by what they saw.
    pub fn sees(&mut self, id: Id, at: f64) {
        let now = self.now;
        let Some(player) = self.player_mut(id) else { return };
        if at.is_finite() {
            player.sight_lag = ((now - at) as f32).clamp(0.0, MAX_REWIND_SECONDS);
        }
    }

    /// Advances the game by one tick.
    pub fn step(&mut self) {
        self.now += f64::from(DT);
        self.tick = self.tick.wrapping_add(1);

        match self.phase {
            Phase::Intermission { until } if self.now >= until => self.start_round(),
            Phase::Running { until, .. } if self.now >= until => self.end_round(),
            _ => {}
        }

        self.think();
        self.walk();
        for player in self.players.iter_mut().flatten() {
            if player.trail.len() > REWIND_TICKS {
                player.trail.pop_front();
            }
            player.trail.push_back((player.x, player.y));
        }

        if let Phase::Running { started, .. } = self.phase {
            self.pinch();
            let hatched = self.now >= started + f64::from(HATCH_SECONDS);
            for player in self.players.iter_mut().flatten() {
                if hatched && !player.crab {
                    player.survived += DT;
                }
            }
            match self.sides() {
                (_, 0) => self.end_round(),
                (0, _) => self.hatch_another(),
                _ => {}
            }
        }
    }

    fn bots(&self) -> usize {
        self.players().filter(|(_, player)| player.is_bot()).count()
    }

    fn player_mut(&mut self, id: Id) -> Option<&mut Player> {
        self.players.get_mut(usize::from(id))?.as_mut()
    }

    fn add(&mut self, name: String, account: Option<String>, bot: Option<bots::Mind>) -> Id {
        let (x, y) = self.spawn_point();
        // Someone who arrives mid-round gets a moment to find their feet...
        let shielded_until = if self.is_running() { self.now + f64::from(SHIELD_SECONDS) } else { 0.0 };
        if let Some(account) = &account {
            let score = self
                .scores
                .entry(account.clone())
                .or_insert_with(|| Score { name: name.clone(), points: 0 });
            score.name.clone_from(&name);
        }

        let player = Player {
            name,
            account,
            bot,
            x,
            y,
            vx: 0.0,
            vy: 0.0,
            steer: (0.0, 0.0),
            facing: (0.0, 1.0),
            crab: false,
            frozen_until: 0.0,
            shielded_until,
            dash_until: 0.0,
            dash_ready_at: 0.0,
            dash_direction: (0.0, 1.0),
            pinches: 0,
            survived: 0.0,
            trail: VecDeque::with_capacity(REWIND_TICKS + 1),
            sight_lag: 0.0,
        };

        let id = match self.free.pop() {
            Some(id) => {
                self.players[usize::from(id)] = Some(player);
                id
            }
            None => {
                self.players.push(Some(player));
                (self.players.len() - 1) as Id
            }
        };
        self.events.push(Event::Joined(id));
        id
    }

    fn remove(&mut self, id: Id) {
        let Some(slot) = self.players.get_mut(usize::from(id)) else { return };
        if slot.take().is_some() {
            self.free.push(id);
            self.events.push(Event::Left(id));
        }
    }

    /// Adds bots while fewer than MIN_POPULATION are playing. Bots that are no longer needed
    /// leave between rounds, so nobody vanishes mid-chase.
    fn balance_bots(&mut self) {
        let bots = self.bots();
        let wanted = MIN_POPULATION.saturating_sub(self.population() - bots);

        for _ in bots..wanted {
            let taken = |name: &str| self.players.iter().flatten().any(|player| player.name == name);
            let name = bots::name(taken, &mut self.rng);
            let mind = bots::Mind::new(&mut self.rng);
            self.add(name, None, Some(mind));
        }

        if bots > wanted && !self.is_running() {
            let extra: Vec<Id> = self
                .players()
                .filter(|(_, player)| player.is_bot())
                .map(|(id, _)| id)
                .take(bots - wanted)
                .collect();
            for id in extra {
                self.remove(id);
            }
        }
    }

    /// A random open spot, away from the crabs when there is one.
    fn spawn_point(&mut self) -> (f32, f32) {
        let mut point = self.arena.open_point(&mut self.rng);
        for _ in 0..12 {
            let far = self
                .players()
                .all(|(_, player)| !player.crab || (player.x - point.0).hypot(player.y - point.1) > 420.0);
            if far {
                break;
            }
            point = self.arena.open_point(&mut self.rng);
        }
        point
    }

    fn start_round(&mut self) {
        self.balance_bots();
        self.arena = Arena::for_population(self.population(), &mut self.rng);

        let mut ids = Vec::new();
        for (id, player) in self.players.iter_mut().enumerate() {
            let Some(player) = player else { continue };
            (player.x, player.y) = self.arena.open_point(&mut self.rng);
            (player.vx, player.vy, player.steer) = (0.0, 0.0, (0.0, 0.0));
            (player.crab, player.pinches, player.survived) = (false, 0, 0.0);
            (player.frozen_until, player.shielded_until, player.dash_until) = (0.0, 0.0, 0.0);
            player.dash_ready_at = 0.0;
            player.trail.clear();
            ids.push(id);
        }

        // One player in ten hatches as a crab...
        let hatched_at = self.now + f64::from(HATCH_SECONDS);
        for _ in 0..ids.len().div_ceil(10) {
            let id = ids.swap_remove(self.rng.below(ids.len()));
            let crab = self.players[id].as_mut().expect("the id came from this list of players");
            (crab.crab, crab.frozen_until) = (true, hatched_at);
        }

        self.phase = Phase::Running { started: self.now, until: hatched_at + f64::from(ROUND_SECONDS) };
        self.events.push(Event::RoundStarted);
    }

    fn end_round(&mut self) {
        let Phase::Running { started, .. } = self.phase else { return };

        let mut summary = Summary {
            seconds: ((self.now - started) as f32 - HATCH_SECONDS).max(0.0),
            survivors: Vec::new(),
            pinchers: Vec::new(),
            gains: Vec::new(),
        };

        for (id, player) in self.players.iter().enumerate() {
            let Some(player) = player else { continue };
            let id = id as Id;
            if !player.crab {
                summary.survivors.push(id);
            }
            if player.pinches > 0 {
                summary.pinchers.push((id, player.pinches));
            }

            let Some(account) = &player.account else { continue };
            let survived = !player.crab && player.survived >= SURVIVAL_BONUS_AFTER;
            let gained = player.pinches * POINTS_PER_PINCH
                + player.survived as u32
                + if survived { SURVIVAL_BONUS } else { 0 };
            let Some(score) = self.scores.get_mut(account) else { continue };
            score.points += gained;
            summary.gains.push(Gain { id, gained, points: score.points, pinches: player.pinches, survived });
        }
        summary.pinchers.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        summary.pinchers.truncate(5);

        self.phase = Phase::Intermission { until: self.now + f64::from(INTERMISSION_SECONDS) };
        self.events.push(Event::RoundEnded(summary));
        self.balance_bots();
    }

    fn hatch_another(&mut self) {
        let artisans: Vec<Id> = self.players().map(|(id, _)| id).collect();
        let Some(&id) = artisans.get(self.rng.below(artisans.len().max(1))) else { return };
        let frozen_until = self.now + f64::from(HATCH_SECONDS);
        if let Some(player) = self.player_mut(id) {
            (player.crab, player.frozen_until) = (true, frozen_until);
            self.events.push(Event::Hatched(id));
        }
    }

    /// Lets each bot that is due look around and decide where to go.
    fn think(&mut self) {
        let mut sight = std::mem::take(&mut self.sight);
        sight.clear();
        let now = self.now;
        sight.extend(self.players().map(|(id, player)| bots::Seen {
            id,
            x: player.x,
            y: player.y,
            vx: player.vx,
            vy: player.vy,
            crab: player.crab,
            frozen: player.frozen_until > now,
            shielded: player.shielded_until > now,
        }));

        let running = self.is_running();
        for (index, seen) in sight.iter().enumerate() {
            let Some(player) = self.players[usize::from(seen.id)].as_mut() else { continue };
            let can_dash = player.dash_ready_at <= now;
            let Some(mind) = player.bot.as_mut() else { continue };
            if mind.think_at > now {
                continue;
            }

            let choice = mind.decide(index, &sight, &self.arena, running, can_dash, now, &mut self.rng);
            self.steer(seen.id, choice.steer.0, choice.steer.1);
            if choice.dash {
                self.dash(seen.id);
            }
        }

        self.sight = sight;
    }

    fn walk(&mut self) {
        let now = self.now;
        let ease = 1.0 - (-ACCELERATION * DT).exp();

        for player in self.players.iter_mut().flatten() {
            if player.frozen_until > now {
                (player.vx, player.vy) = (0.0, 0.0);
                continue;
            }

            let speed = player.speed();
            let (wanted_x, wanted_y) = if player.dash_until > now {
                (player.dash_direction.0 * speed * DASH_BOOST, player.dash_direction.1 * speed * DASH_BOOST)
            } else {
                (player.steer.0 * speed, player.steer.1 * speed)
            };
            player.vx += (wanted_x - player.vx) * ease;
            player.vy += (wanted_y - player.vy) * ease;
            player.x += player.vx * DT;
            player.y += player.vy * DT;
            self.arena.contain(&mut player.x, &mut player.y, &mut player.vx, &mut player.vy);

            let pace = player.vx.hypot(player.vy);
            if pace > 20.0 {
                player.facing = (player.vx / pace, player.vy / pace);
            }
        }
    }

    /// Turns every artisan that a crab touches into a crab.
    fn pinch(&mut self) {
        let now = self.now;
        // Each crab, and how many ticks ago its screen showed everyone else...
        let crabs: Vec<(Id, f32, f32, usize)> = self
            .players()
            .filter(|(_, player)| player.crab && player.frozen_until <= now)
            .map(|(id, player)| {
                let rewind = (player.sight_lag * TICKS_PER_SECOND as f32).round() as usize;
                (id, player.x, player.y, rewind)
            })
            .collect();
        let touches = |dx: f32, dy: f32| (dx / PINCH_REACH.0).powi(2) + (dy / PINCH_REACH.1).powi(2) <= 1.0;

        let mut pinched = Vec::new();
        for (who, player) in self.players.iter_mut().enumerate() {
            let Some(player) = player else { continue };
            if player.crab || player.shielded_until > now {
                continue;
            }
            // ...which touched the artisan where it is now, or where that screen showed it.
            let reaches = |&&(_, x, y, rewind): &&(Id, f32, f32, usize)| {
                let seen = player.trail.iter().rev().nth(rewind).or(player.trail.front());
                let (seen_x, seen_y) = seen.copied().unwrap_or((player.x, player.y));
                touches(x - player.x, y - player.y) || touches(x - seen_x, y - seen_y)
            };
            if let Some(&(by, ..)) = crabs.iter().find(reaches) {
                player.crab = true;
                player.frozen_until = now + f64::from(TURN_SECONDS);
                player.dash_until = 0.0;
                player.dash_ready_at = 0.0;
                pinched.push((by, who as Id));
            }
        }

        for (by, who) in pinched {
            if let Some(crab) = self.player_mut(by) {
                crab.pinches += 1;
            }
            self.events.push(Event::Pinched { by, who });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A world in the middle of a round, with its bots standing still and out of the way.
    fn running_world() -> World {
        let mut world = World::new(7);
        while !world.is_running() {
            world.step();
        }
        world.drain_events().for_each(drop);
        for player in world.players.iter_mut().flatten() {
            player.bot = None;
            (player.x, player.y, player.crab, player.frozen_until) = (30.0, 30.0, false, 0.0);
        }
        world
    }

    fn place(world: &mut World, id: Id, x: f32, y: f32, crab: bool) {
        let player = world.player_mut(id).unwrap();
        (player.x, player.y, player.crab, player.shielded_until) = (x, y, crab, 0.0);
    }

    fn open_spot(world: &World) -> (f32, f32) {
        let mut rng = Rng::new(99);
        loop {
            let (x, y) = world.arena.open_point(&mut rng);
            if x > 400.0 && y > 400.0 && x < world.arena.width - 400.0 {
                return (x, y);
            }
        }
    }

    #[test]
    fn a_crab_pinches_the_artisan_it_touches_but_not_one_just_out_of_reach() {
        let mut world = running_world();
        let (x, y) = open_spot(&world);
        let crab = world.join("Crab".into(), "crab".into()).unwrap();
        // Side by side, the claws and the ears touch from 66 apart...
        let near = world.join("Near".into(), "near".into()).unwrap();
        let far = world.join("Far".into(), "far".into()).unwrap();
        // ...but one above the other, the sprites are apart at 55.
        let above = world.join("Above".into(), "above".into()).unwrap();
        place(&mut world, crab, x, y, true);
        place(&mut world, near, x + 62.0, y, false);
        place(&mut world, far, x - 74.0, y, false);
        place(&mut world, above, x, y - 55.0, false);
        world.drain_events().for_each(drop);

        world.step();

        assert!(world.player(near).unwrap().crab);
        assert!(!world.player(far).unwrap().crab);
        assert!(!world.player(above).unwrap().crab);
        let pinches: Vec<(Id, Id)> = world
            .drain_events()
            .filter_map(|event| match event {
                Event::Pinched { by, who } => Some((by, who)),
                _ => None,
            })
            .collect();
        assert_eq!(pinches, [(crab, near)]);
    }

    #[test]
    fn a_crab_pinches_an_artisan_where_its_screen_showed_it() {
        // The artisan runs from beside the crab while the crab can't pinch, and is out of reach by
        // the time it can. Only a crab whose screen still shows it beside them pinches it.
        for (lag, pinched) in [(MAX_REWIND_SECONDS, true), (0.0, false)] {
            let mut world = running_world();
            let (x, y) = open_spot(&world);
            let crab = world.join("Crab".into(), "crab".into()).unwrap();
            let runner = world.join("Runner".into(), "runner".into()).unwrap();
            place(&mut world, crab, x, y, true);
            place(&mut world, runner, x + 60.0, y, false);
            world.player_mut(crab).unwrap().frozen_until = world.now + 0.25;
            world.steer(runner, 1.0, 0.0);
            world.sees(crab, world.now - f64::from(lag));

            for _ in 0..(0.3 * TICKS_PER_SECOND as f32) as usize {
                world.step();
            }

            let runner = world.player(runner).unwrap();
            assert!(runner.x - x > PINCH_REACH.0 + 20.0, "the runner got away");
            assert_eq!(runner.crab, pinched, "a crab whose screen lags {lag}s");
        }
    }

    #[test]
    fn a_new_crab_cant_pinch_until_it_has_turned() {
        let mut world = running_world();
        let (x, y) = open_spot(&world);
        let crab = world.join("Crab".into(), "crab".into()).unwrap();
        let first = world.join("First".into(), "first".into()).unwrap();
        let second = world.join("Second".into(), "second".into()).unwrap();
        place(&mut world, crab, x, y, true);
        place(&mut world, first, x + 40.0, y, false);
        // Within reach of `first`, but not of the crab.
        place(&mut world, second, x + 80.0, y, false);

        world.step();
        assert!(world.player(first).unwrap().crab);
        assert!(!world.player(second).unwrap().crab);

        for _ in 0..(TURN_SECONDS * TICKS_PER_SECOND as f32) as usize + 2 {
            world.step();
        }
        assert!(world.player(second).unwrap().crab);
    }

    #[test]
    fn someone_who_joins_mid_round_is_shielded_for_a_moment() {
        let mut world = running_world();
        let (x, y) = open_spot(&world);
        let crab = world.join("Crab".into(), "crab".into()).unwrap();
        let late = world.join("Late".into(), "late".into()).unwrap();
        place(&mut world, crab, x, y, true);
        let shielded_until = world.now + f64::from(SHIELD_SECONDS);
        let player = world.player_mut(late).unwrap();
        (player.x, player.y, player.shielded_until) = (x + 30.0, y, shielded_until);

        world.step();
        assert!(!world.player(late).unwrap().crab);

        for _ in 0..(SHIELD_SECONDS * TICKS_PER_SECOND as f32) as usize + 2 {
            world.step();
        }
        assert!(world.player(late).unwrap().crab);
    }

    #[test]
    fn the_round_ends_when_the_last_artisan_is_pinched_and_pays_the_pincher() {
        let mut world = running_world();
        let (x, y) = open_spot(&world);
        let crab = world.join("Crab".into(), "crab".into()).unwrap();
        let ids: Vec<Id> = world.players().map(|(id, _)| id).collect();
        for id in ids {
            place(&mut world, id, 30.0, 30.0, true);
        }
        let last = world.join("Last".into(), "last".into()).unwrap();
        place(&mut world, crab, x, y, true);
        place(&mut world, last, x + 30.0, y, false);
        world.drain_events().for_each(drop);

        world.step();

        assert!(matches!(world.phase, Phase::Intermission { .. }));
        let summary = world
            .drain_events()
            .find_map(|event| match event {
                Event::RoundEnded(summary) => Some(summary),
                _ => None,
            })
            .expect("the round ended");
        assert!(summary.survivors.is_empty());
        assert_eq!(summary.pinchers, [(crab, 1)]);
        assert_eq!(world.leaders(10)[0], ("Crab", POINTS_PER_PINCH));
    }

    #[test]
    fn bots_play_round_after_round_on_their_own() {
        let mut world = World::new(42);
        let (mut rounds, mut pinches) = (0, 0);

        for _ in 0..(TICKS_PER_SECOND as usize * 60 * 12) {
            world.step();
            for event in world.drain_events() {
                match event {
                    Event::RoundEnded(_) => rounds += 1,
                    Event::Pinched { .. } => pinches += 1,
                    _ => {}
                }
            }
            for (_, player) in world.players() {
                assert!(player.x >= 0.0 && player.x <= world.arena.width);
                assert!(player.y >= 0.0 && player.y <= world.arena.height);
            }
        }

        assert_eq!(world.population(), MIN_POPULATION);
        assert!(rounds >= 6, "only {rounds} rounds ended in 12 minutes");
        assert!(pinches >= rounds, "only {pinches} pinches in {rounds} rounds");
    }
}
