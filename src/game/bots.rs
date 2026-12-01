//! The bots that fill the arena while few people are playing.
//!
//! A bot sees what a person sees and steers the same way, a little slower and with a reaction
//! time, so a person who plays well beats it.

use super::sim::{Arena, CRAB_SPEED, Id, RADIUS, Rng};

/// Bots are named after Laravel's packages.
const NAMES: &[&str] = &[
    "Breeze", "Cashier", "Dusk", "Echo", "Envoyer", "Folio", "Forge", "Herd", "Horizon", "Jetstream", "Nova",
    "Octane", "Pail", "Passport", "Pennant", "Pint", "Prompts", "Pulse", "Reverb", "Sail", "Sanctum", "Scout",
    "Socialite", "Telescope", "Tinker", "Valet", "Vapor", "Volt",
];

/// How far a crab looks for someone to chase.
const CHASE_SIGHT: f32 = 900.0;
/// How close a crab must be before an artisan runs from it.
const FLEE_SIGHT: f32 = 520.0;
/// How close to a wall a bot starts to turn away from it.
const WALL_MARGIN: f32 = 200.0;

/// A name no player has yet, such as "Forge", or "Forge 2" once every name is taken.
pub fn name(taken: impl Fn(&str) -> bool, rng: &mut Rng) -> String {
    let start = rng.below(NAMES.len());
    let mut round = 1;
    loop {
        for offset in 0..NAMES.len() {
            let name = NAMES[(start + offset) % NAMES.len()];
            let name = if round == 1 { name.to_owned() } else { format!("{name} {round}") };
            if !taken(&name) {
                return name;
            }
        }
        round += 1;
    }
}

/// What a bot sees of one player, itself included.
pub struct Seen {
    pub id: Id,
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub crab: bool,
    pub frozen: bool,
    pub shielded: bool,
}

pub struct Choice {
    /// The way to go, no longer than 1. A shorter vector walks slower.
    pub steer: (f32, f32),
    pub dash: bool,
}

pub struct Mind {
    /// When the bot next looks around. Until then it keeps going the way it chose.
    pub think_at: f64,
    /// How fast this bot moves compared with a person.
    pace: f32,
    /// Where the bot is strolling to while it has nobody to chase or run from.
    stroll: Option<(f32, f32)>,
}

impl Mind {
    pub fn new(rng: &mut Rng) -> Self {
        Self { think_at: 0.0, pace: rng.between(0.8, 0.93), stroll: None }
    }

    /// The share of a person's speed this bot moves at. Bots run away a little better than they
    /// chase, so a round lasts.
    pub fn pace(&self, crab: bool) -> f32 {
        if crab { self.pace } else { self.pace + 0.08 }
    }

    /// Looks around and chooses where to go. `me` is the bot's own index in `sight`.
    #[allow(clippy::too_many_arguments)]
    pub fn decide(
        &mut self,
        me: usize,
        sight: &[Seen],
        arena: &Arena,
        running: bool,
        can_dash: bool,
        now: f64,
        rng: &mut Rng,
    ) -> Choice {
        self.think_at = now + f64::from(rng.between(0.1, 0.28));
        let own = &sight[me];
        let mut dash = false;

        let (mut x, mut y) = if !running || own.frozen {
            self.stroll(own, arena, rng)
        } else if own.crab {
            let prey = sight
                .iter()
                .filter(|other| !other.crab && !other.shielded)
                .map(|other| (other, (other.x - own.x).hypot(other.y - own.y)))
                .filter(|(_, distance)| *distance <= CHASE_SIGHT)
                .min_by(|a, b| a.1.total_cmp(&b.1));

            match prey {
                Some((prey, distance)) => {
                    // Aim at where the artisan is heading, not where it is...
                    let lead = (distance / CRAB_SPEED).min(0.6);
                    dash = can_dash && distance < 190.0 && rng.chance(0.5);
                    unit(prey.x + prey.vx * lead - own.x, prey.y + prey.vy * lead - own.y)
                }
                None => self.stroll(own, arena, rng),
            }
        } else {
            // Every crab nearby pushes the artisan away, and a closer crab pushes harder...
            let (mut away_x, mut away_y, mut closest) = (0.0, 0.0, f32::MAX);
            for crab in sight.iter().filter(|other| other.crab) {
                let (dx, dy) = (own.x - crab.x, own.y - crab.y);
                let distance = dx.hypot(dy).max(1.0);
                if distance > FLEE_SIGHT {
                    continue;
                }
                let push = (FLEE_SIGHT / distance).powi(2);
                away_x += dx / distance * push;
                away_y += dy / distance * push;
                closest = closest.min(distance);
            }

            if closest == f32::MAX {
                self.stroll(own, arena, rng)
            } else {
                dash = can_dash && closest < 130.0 && rng.chance(0.6);
                let (x, y) = unit(away_x, away_y);
                let (wall_x, wall_y) = off_walls(own, arena);
                unit(x + wall_x * 1.2, y + wall_y * 1.2)
            }
        };

        // Lean away from any pillar in the way, so the bot goes around it...
        for pillar in &arena.pillars {
            let (dx, dy) = (own.x - pillar.x, own.y - pillar.y);
            let distance = dx.hypot(dy).max(1.0);
            let gap = distance - pillar.r - RADIUS;
            if gap < 70.0 {
                let push = 1.0 - (gap / 70.0).max(0.0);
                x += dx / distance * push;
                y += dy / distance * push;
            }
        }

        let length = x.hypot(y);
        if length > 1.0 {
            (x, y) = (x / length, y / length);
        }

        Choice { steer: (x, y), dash }
    }

    /// Walks, at an easy pace, toward a spot the bot picked, and picks another on reaching it.
    fn stroll(&mut self, own: &Seen, arena: &Arena, rng: &mut Rng) -> (f32, f32) {
        let arrived = |&(x, y): &(f32, f32)| (x - own.x).hypot(y - own.y) < 90.0;
        let outside = |&(x, y): &(f32, f32)| x > arena.width || y > arena.height;
        if self.stroll.as_ref().is_none_or(|spot| arrived(spot) || outside(spot)) {
            self.stroll = Some(arena.open_point(rng));
        }

        let (x, y) = self.stroll.expect("the bot just picked a spot");
        let (x, y) = unit(x - own.x, y - own.y);
        (x * 0.55, y * 0.55)
    }
}

/// A push away from each wall the bot is near, stronger the nearer it is.
fn off_walls(own: &Seen, arena: &Arena) -> (f32, f32) {
    let near = |distance: f32| (1.0 - distance / WALL_MARGIN).max(0.0);

    (near(own.x) - near(arena.width - own.x), near(own.y) - near(arena.height - own.y))
}

fn unit(x: f32, y: f32) -> (f32, f32) {
    let length = x.hypot(y);
    if length < 0.001 { (0.0, 0.0) } else { (x / length, y / length) }
}
