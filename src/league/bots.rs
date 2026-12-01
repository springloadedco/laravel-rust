//! The bots that drive every seat nobody has taken, so a match is always three a side.

use league_sim::{
    BALL_RADIUS, CAR_HALF, CAR_RADIUS, Car, GOAL_HALF, HEIGHT, Input, Phase, SEATS, Vec2, WIDTH, World, target_of,
    team_of, wrap,
};

/// Team 0's bots are Laravel's PHP packages, and team 1's are Rust crates.
const PHP: &[&str] = &[
    "Horizon", "Forge", "Vapor", "Nova", "Pint", "Pulse", "Octane", "Sail", "Dusk", "Scout", "Cashier", "Pennant",
    "Reverb", "Folio", "Volt", "Envoyer",
];
const RUST: &[&str] = &[
    "Tokio", "Serde", "Axum", "Hyper", "Tower", "Rayon", "Clap", "Tonic", "Sqlx", "Bevy", "Nom", "Anyhow", "Reqwest",
    "Tracing",
];

/// How often a bot looks at the pitch, in ticks. A person's reactions take about as long.
const THINK_EVERY: u32 = 6;

/// A small, fast random number generator (xorshift).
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

    pub fn between(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * ((self.next() >> 40) as f32 / (1u64 << 24) as f32)
    }

    pub fn below(&mut self, count: usize) -> usize {
        (self.next() % count as u64) as usize
    }
}

fn names(team: usize) -> &'static [&'static str] {
    if team == 0 { PHP } else { RUST }
}

/// Six bot names for a new match, no two the same.
pub fn lineup(rng: &mut Rng) -> [String; SEATS] {
    let starts = [rng.below(PHP.len()), rng.below(RUST.len())];

    std::array::from_fn(|seat| {
        let names = names(team_of(seat));
        names[(starts[team_of(seat)] + seat / 2) % names.len()].to_owned()
    })
}

/// A bot name for a seat someone left, which nobody else in the match has.
pub fn substitute(team: usize, taken: &[&str], rng: &mut Rng) -> String {
    let names = names(team);
    let start = rng.below(names.len());

    (0..names.len())
        .map(|offset| names[(start + offset) % names.len()])
        .find(|name| !taken.contains(name))
        .unwrap_or(names[start])
        .to_owned()
}

/// How one bot plays.
pub struct Mind {
    /// How hard it drives, as a share of flat out.
    pace: f32,
    /// Where in the goal's mouth it is shooting, from -1 at one post to 1 at the other.
    aim: f32,
    /// Which tick of every THINK_EVERY it thinks on, so the bots don't all think at once.
    turn: u32,
}

impl Mind {
    pub fn new(rng: &mut Rng) -> Self {
        Self { pace: rng.between(0.78, 1.0), aim: 0.0, turn: rng.below(THINK_EVERY as usize) as u32 }
    }

    /// What the bot in a seat does next, or None while it is still acting on its last thought.
    ///
    /// The teammate best placed to hit the ball goes for it, the next one waits behind the ball
    /// for a pass or a rebound, and the last one minds the goal.
    pub fn drive(&mut self, world: &World, seat: usize, rng: &mut Rng) -> Option<Input> {
        if world.tick % THINK_EVERY != self.turn {
            return None;
        }
        if world.tick % 90 < THINK_EVERY {
            self.aim = rng.between(-0.8, 0.8);
        }

        let team = team_of(seat);
        match world.phase {
            Phase::Play | Phase::Kickoff => {}
            // The side that scored, or won, does doughnuts.
            Phase::Goal | Phase::Over => {
                let won = match world.phase {
                    Phase::Goal => usize::from(world.scored) == team,
                    _ => world.score[team] > world.score[1 - team],
                };
                return Some(if won { Input::pedals(0.7, 1.0, false) } else { Input::default() });
            }
        }

        let me = world.cars[seat];
        let (attacking, defending) = (target_of(team), target_of(1 - team));

        // Where the ball will be, roughly, by the time this car reaches it...
        let away = (world.ball.at - me.at).length();
        let mut spot = world.ball.at + world.ball.velocity * (away / 650.0).min(0.6);
        spot.x = spot.x.clamp(BALL_RADIUS, WIDTH - BALL_RADIUS);
        spot.y = spot.y.clamp(BALL_RADIUS, HEIGHT - BALL_RADIUS);
        let shot = (attacking + Vec2::new(0.0, self.aim * GOAL_HALF) - spot).unit_or(Vec2::new(1.0, 0.0));

        // ...and how many teammates are better placed to hit it. A car on the far side of the
        // ball has to go around it first.
        let reach = |car: &Car| (spot - car.at).length() + if (car.at - spot).dot(shot) > 0.0 { 260.0 } else { 0.0 };
        let mine = reach(&me);
        let better_placed = (0..SEATS)
            .filter(|other| *other != seat && team_of(*other) == team)
            .filter(|other| {
                let theirs = reach(&world.cars[*other]);
                theirs < mine || (theirs == mine && *other < seat)
            })
            .count();
        let in_danger = (spot - defending).length() < 420.0;

        let to_ball = (spot - me.at).unit_or(shot);
        let lined_up = to_ball.dot(shot) > 0.82;
        let chasing = better_placed == 0 || (better_placed == 1 && in_danger);
        let target = if !chasing {
            let back = (defending - spot).unit_or(shot * -1.0);
            let stand = if better_placed == 1 {
                spot + back * 400.0 + Vec2::new(0.0, if seat / 2 % 2 == 0 { 140.0 } else { -140.0 })
            } else {
                defending - back * 190.0
            };
            Vec2::new(stand.x.clamp(60.0, WIDTH - 60.0), stand.y.clamp(60.0, HEIGHT - 60.0))
        } else if lined_up {
            // Through the ball, toward the goal.
            spot + shot * 40.0
        } else if (me.at - spot).dot(shot) > -40.0 {
            // Around the ball, on the side the car is already on.
            let side = Vec2::new(-shot.y, shot.x);
            let sign = if (me.at - spot).dot(side) >= 0.0 { 1.0 } else { -1.0 };
            spot - shot * 150.0 + side * (130.0 * sign)
        } else {
            spot - shot * (BALL_RADIUS + CAR_HALF + CAR_RADIUS + 30.0)
        };

        let path = target - me.at;
        let distance = path.length();
        if !chasing && distance < 45.0 {
            return Some(Input::default());
        }
        let pace = if chasing { self.pace } else { self.pace * (distance / 220.0).clamp(0.35, 1.0) };
        let way = path.unit_or(me.forward());
        let off_line = wrap(way.y.atan2(way.x) - me.heading).abs();
        let boost = chasing && lined_up && off_line < 0.25 && away > 220.0 && me.boost > 8.0;

        Some(Input::toward(way.x * pace, way.y * pace, boost))
    }
}

#[cfg(test)]
mod tests {
    use league_sim::event;

    use super::*;

    /// Six bots play whole matches. They must score, and no side may win nearly every goal.
    #[test]
    fn bots_play_matches_that_both_sides_score_in() {
        let mut rng = Rng::new(42);
        let mut world = World::new();
        let mut minds: Vec<Mind> = (0..SEATS).map(|_| Mind::new(&mut rng)).collect();
        let (mut goals, mut matches, mut overtimes) = ([0u32; 2], 0, 0);

        while matches < 12 {
            for (seat, mind) in minds.iter_mut().enumerate() {
                if let Some(input) = mind.drive(&world, seat, &mut rng) {
                    world.cars[seat].input = input;
                }
            }
            let events = world.step();
            for team in 0..2 {
                goals[team] += u32::from(events.has(event::GOAL << team));
            }
            overtimes += u32::from(events.has(event::OVERTIME));
            matches += u32::from(events.has(event::OVER));
        }

        println!("{matches} matches: goals {goals:?}, {overtimes} went to overtime");
        let total = goals[0] + goals[1];
        assert!(total >= 24, "bots should average two goals a match or more: {goals:?}");
        assert!(total <= 180, "bots should not score at will: {goals:?}");
        assert!(goals[0] * 4 >= total && goals[1] * 4 >= total, "neither side should dominate: {goals:?}");
    }
}
