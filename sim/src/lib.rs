//! The rules of Crate League: car soccer, three a side, seen from above.
//!
//! Nothing here does I/O or allocates. The server steps a [`World`] 60 times a second. Each page
//! steps a copy of it, built from this same crate as WebAssembly, to show its own car's moves
//! before the server confirms them.

use std::f32::consts::{PI, TAU};
use std::ops::{Add, AddAssign, Mul, Sub, SubAssign};

#[cfg(target_arch = "wasm32")]
mod wasm;

pub const TICKS_PER_SECOND: u32 = 60;
pub const DT: f32 = 1.0 / TICKS_PER_SECOND as f32;

/// The pitch runs from 0 to WIDTH between the goals, and from 0 to HEIGHT across.
pub const WIDTH: f32 = 1800.0;
pub const HEIGHT: f32 = 1000.0;
/// The pitch's corners are rounded, so the ball never gets stuck in one.
pub const CORNER: f32 = 170.0;
/// Half the width of a goal's mouth, and how far back its net is.
pub const GOAL_HALF: f32 = 120.0;
pub const GOAL_DEPTH: f32 = 90.0;

pub const BALL_RADIUS: f32 = 30.0;
/// A car is a capsule: a line CAR_HALF long each way from its center, CAR_RADIUS thick.
pub const CAR_RADIUS: f32 = 17.0;
pub const CAR_HALF: f32 = 15.0;

/// Three a side. Even seats play for team 0, which attacks toward WIDTH, and odd seats for team 1.
pub const SEATS: usize = 6;

pub const MAX_SPEED: f32 = 520.0;
pub const BOOST_SPEED: f32 = 800.0;
pub const REVERSE_SPEED: f32 = 300.0;
pub const ACCELERATION: f32 = 950.0;
pub const BOOST_ACCELERATION: f32 = 1100.0;
pub const BRAKING: f32 = 1800.0;
pub const COASTING: f32 = 320.0;
/// Radians a second at full lock.
pub const TURN_RATE: f32 = 3.7;
/// The share of its sideways speed a car keeps each tick. The rest is the tires gripping.
const GRIP: f32 = 1.0 - 14.0 * DT;

/// Boost runs from 0 to 100.
pub const KICKOFF_BOOST: f32 = 34.0;
pub const BOOST_BURN: f32 = 33.0;
pub const BOOST_REGEN: f32 = 4.0;
pub const SMALL_PAD: f32 = 30.0;
pub const SMALL_PAD_TICKS: u16 = 4 * TICKS_PER_SECOND as u16;
pub const BIG_PAD_TICKS: u16 = 8 * TICKS_PER_SECOND as u16;

/// The share of its speed the ball keeps each tick, and of its speed into a wall it keeps.
const BALL_ROLL: f32 = 1.0 - 0.55 * DT;
const BALL_BOUNCE: f32 = 0.8;
pub const BALL_MAX_SPEED: f32 = 1500.0;
/// A car weighs this many balls.
const CAR_MASS: f32 = 6.0;
const KICK_BOUNCE: f32 = 0.7;
const BUMP_BOUNCE: f32 = 0.35;

pub const MATCH_TICKS: u16 = 150 * TICKS_PER_SECOND as u16;
pub const OVERTIME_TICKS: u16 = 60 * TICKS_PER_SECOND as u16;
pub const KICKOFF_TICKS: u16 = 90;
pub const GOAL_TICKS: u16 = 130;
pub const OVER_TICKS: u16 = 9 * TICKS_PER_SECOND as u16;

pub const PADS: usize = 12;
/// Where the boost pads are, and whether each is a big one that fills the tank.
pub const PAD_SPOTS: [(f32, f32, bool); PADS] = [
    (230.0, 150.0, true),
    (230.0, 850.0, true),
    (1570.0, 150.0, true),
    (1570.0, 850.0, true),
    (900.0, 120.0, false),
    (900.0, 880.0, false),
    (560.0, 500.0, false),
    (1240.0, 500.0, false),
    (680.0, 280.0, false),
    (680.0, 720.0, false),
    (1120.0, 280.0, false),
    (1120.0, 720.0, false),
];
const PAD_REACH: f32 = 30.0 + CAR_RADIUS;

/// Nobody: the seat number that means no seat.
const NOBODY: u8 = u8::MAX;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    /// One unit long, pointing along a heading.
    pub fn facing(heading: f32) -> Self {
        Self::new(heading.cos(), heading.sin())
    }

    pub fn dot(self, other: Self) -> f32 {
        self.x * other.x + self.y * other.y
    }

    pub fn cross(self, other: Self) -> f32 {
        self.x * other.y - self.y * other.x
    }

    pub fn length(self) -> f32 {
        self.x.hypot(self.y)
    }

    /// One unit long in the same direction, or `otherwise` for a vector with no direction.
    pub fn unit_or(self, otherwise: Self) -> Self {
        let length = self.length();
        if length > 0.0001 { self * (1.0 / length) } else { otherwise }
    }
}

impl Add for Vec2 {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y)
    }
}

impl Sub for Vec2 {
    type Output = Self;
    fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y)
    }
}

impl Mul<f32> for Vec2 {
    type Output = Self;
    fn mul(self, by: f32) -> Self {
        Self::new(self.x * by, self.y * by)
    }
}

impl AddAssign for Vec2 {
    fn add_assign(&mut self, other: Self) {
        *self = *self + other;
    }
}

impl SubAssign for Vec2 {
    fn sub_assign(&mut self, other: Self) {
        *self = *self - other;
    }
}

/// An angle as the same direction between -PI and PI.
pub fn wrap(angle: f32) -> f32 {
    let angle = angle % TAU;
    if angle > PI {
        angle - TAU
    } else if angle < -PI {
        angle + TAU
    } else {
        angle
    }
}

fn approach(value: f32, target: f32, step: f32) -> f32 {
    if value < target { (value + step).min(target) } else { (value - step).max(target) }
}

pub const fn team_of(seat: usize) -> usize {
    seat % 2
}

/// The middle of the goal a team shoots at.
pub const fn target_of(team: usize) -> Vec2 {
    Vec2::new(if team == 0 { WIDTH } else { 0.0 }, HEIGHT / 2.0)
}

/// What a driver is doing: either pedals and a wheel, or a direction to go.
///
/// With `toward` unset, `a` is the throttle and `b` the steering. With it set, `a` and `b` are
/// the x and y of the way to go, and the car steers itself there. Each runs from -127 to 127.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Input {
    pub toward: bool,
    pub boost: bool,
    pub a: i8,
    pub b: i8,
}

impl Input {
    pub fn pedals(throttle: f32, steer: f32, boost: bool) -> Self {
        Self { toward: false, boost, a: scaled(throttle), b: scaled(steer) }
    }

    pub fn toward(x: f32, y: f32, boost: bool) -> Self {
        Self { toward: true, boost, a: scaled(x), b: scaled(y) }
    }

    pub fn to_bytes(self) -> [u8; 3] {
        [u8::from(self.toward) | u8::from(self.boost) << 1, self.a as u8, self.b as u8]
    }

    pub fn from_bytes([flags, a, b]: [u8; 3]) -> Self {
        Self { toward: flags & 1 != 0, boost: flags & 2 != 0, a: a as i8, b: b as i8 }
    }
}

fn scaled(value: f32) -> i8 {
    (value.clamp(-1.0, 1.0) * 127.0).round() as i8
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Car {
    pub at: Vec2,
    pub velocity: Vec2,
    pub heading: f32,
    pub boost: f32,
    pub input: Input,
    /// Whether the car burned boost in the last tick.
    pub boosting: bool,
}

impl Car {
    pub fn forward(&self) -> Vec2 {
        Vec2::facing(self.heading)
    }

    /// The throttle and the steering the input asks for, each from -1 to 1.
    fn controls(&self) -> (f32, f32) {
        let a = (f32::from(self.input.a) / 127.0).clamp(-1.0, 1.0);
        let b = (f32::from(self.input.b) / 127.0).clamp(-1.0, 1.0);
        if !self.input.toward {
            return (a, b);
        }

        let pace = a.hypot(b).min(1.0);
        if pace < 0.08 {
            return (0.0, 0.0);
        }
        let error = wrap(b.atan2(a) - self.heading);
        // A car facing the wrong way eases off, which tightens its turn...
        let throttle = if error.abs() > 1.7 { pace * 0.6 } else { pace };

        (throttle, (error * 3.0).clamp(-1.0, 1.0))
    }

    fn drive(&mut self) {
        let (mut throttle, steer) = self.controls();

        self.boosting = self.input.boost && self.boost > 0.0;
        if self.boosting {
            throttle = 1.0;
            self.boost = (self.boost - BOOST_BURN * DT).max(0.0);
        } else if !self.input.boost {
            self.boost = (self.boost + BOOST_REGEN * DT).min(100.0);
        }

        let forward = self.forward();
        let side = Vec2::new(-forward.y, forward.x);
        let mut along = self.velocity.dot(forward);
        let across = self.velocity.dot(side) * GRIP;

        let top = if self.boosting { BOOST_SPEED } else { MAX_SPEED };
        along = if throttle > 0.0 {
            let rate = if along < 0.0 {
                BRAKING
            } else if along > top * throttle {
                COASTING
            } else if self.boosting {
                ACCELERATION + BOOST_ACCELERATION
            } else {
                ACCELERATION
            };
            approach(along, top * throttle, rate * DT)
        } else if throttle < 0.0 {
            let rate = if along > 0.0 { BRAKING } else { ACCELERATION * 0.7 };
            approach(along, REVERSE_SPEED * throttle, rate * DT)
        } else {
            approach(along, 0.0, COASTING * DT)
        };

        // The wheel does more the faster the car rolls, a little less at top speed, and turns the
        // other way in reverse. A car on the throttle can always turn, so none gets stuck on a wall.
        let pace = along.abs();
        let authority = (pace / 160.0).min(1.0).max(if throttle != 0.0 { 0.45 } else { 0.0 });
        let stability = 1.0 - 0.3 * (pace / BOOST_SPEED).min(1.0);
        let gear = if along < -20.0 { -1.0 } else { 1.0 };
        self.heading = wrap(self.heading + steer * TURN_RATE * authority * stability * gear * DT);

        // The speed keeps its old direction, so a turning car slides until its tires catch up...
        self.velocity = forward * along + side * across;
        self.at += self.velocity * DT;
    }

    /// Keeps both ends of the car inside the pitch. An end that hits a wall turns the car along it.
    fn stay_inside(&mut self) {
        // Twice, because moving one end can push the other back out...
        for end in [1.0, -1.0, 1.0, -1.0] {
            let arm = self.forward() * (CAR_HALF * end);
            let mut point = self.at + arm;
            let before = point;
            contain(&mut point, &mut self.velocity, CAR_RADIUS, 0.15);

            let moved = point - before;
            self.at += moved;
            self.heading = wrap(self.heading + arm.cross(moved) / (CAR_HALF * CAR_HALF) * 0.6);
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ball {
    pub at: Vec2,
    pub velocity: Vec2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Everyone waits in place for `phase_ticks`, then play starts.
    Kickoff,
    Play,
    /// A team just scored. Cars drive on for `phase_ticks`, then line up again.
    Goal,
    /// The match is over. After `phase_ticks`, a new one starts.
    Over,
}

/// What happened in a tick, as bits.
pub mod event {
    /// Shifted left by a seat: that seat's car hit the ball hard.
    pub const KICK: u32 = 1;
    /// The ball hit a wall or a post hard.
    pub const BOUNCE: u32 = 1 << 6;
    /// Shifted left by a seat: that seat's car picked up a boost pad.
    pub const PAD: u32 = 1 << 8;
    /// Shifted left by a team: that team scored.
    pub const GOAL: u32 = 1 << 16;
    /// Play started.
    pub const KICKOFF: u32 = 1 << 18;
    pub const OVER: u32 = 1 << 19;
    pub const NEW_MATCH: u32 = 1 << 20;
    /// Two cars hit each other hard.
    pub const BUMP: u32 = 1 << 21;
    pub const OVERTIME: u32 = 1 << 22;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Events {
    pub bits: u32,
    /// The seats that scored and set up a goal in this tick. An own goal has no scorer.
    pub scorer: Option<usize>,
    pub assist: Option<usize>,
}

impl Events {
    pub fn has(&self, bit: u32) -> bool {
        self.bits & bit != 0
    }
}

/// One match: six cars, a ball, the boost pads, the score, and the clock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct World {
    pub tick: u32,
    pub phase: Phase,
    /// Ticks left in a kickoff, a goal celebration, or the wait after a match.
    pub phase_ticks: u16,
    /// The team that scored last.
    pub scored: u8,
    /// Ticks of play left.
    pub clock: u16,
    /// Whether the match went past its time, level. The next goal wins.
    pub overtime: bool,
    pub score: [u8; 2],
    /// The seats that touched the ball last and before that, or NOBODY.
    last_touch: [u8; 2],
    pub ball: Ball,
    pub cars: [Car; SEATS],
    /// Ticks until each boost pad is back. 0 is ready.
    pub pads: [u16; PADS],
}

/// A world as bytes: the header, the ball, each car, and the pads.
pub const WIRE_SIZE: usize = 15 + 16 + SEATS * 28 + PADS * 2;

impl Default for World {
    fn default() -> Self {
        Self::new()
    }
}

impl World {
    pub fn new() -> Self {
        let car = Car {
            at: Vec2::default(),
            velocity: Vec2::default(),
            heading: 0.0,
            boost: KICKOFF_BOOST,
            input: Input::default(),
            boosting: false,
        };
        let mut world = Self {
            tick: 0,
            phase: Phase::Kickoff,
            phase_ticks: KICKOFF_TICKS,
            scored: 0,
            clock: MATCH_TICKS,
            overtime: false,
            score: [0, 0],
            last_touch: [NOBODY; 2],
            ball: Ball::default(),
            cars: [car; SEATS],
            pads: [0; PADS],
        };
        world.kick_off();
        world
    }

    /// Lines everyone up, puts the ball on the center spot, and starts the countdown.
    fn kick_off(&mut self) {
        const SPOTS: [(f32, f32); SEATS / 2] = [(-400.0, 0.0), (-600.0, -260.0), (-600.0, 260.0)];

        for (seat, car) in self.cars.iter_mut().enumerate() {
            let (x, y) = SPOTS[seat / 2];
            // Team 1 lines up as team 0 does, turned half way around the center spot...
            let side = if team_of(seat) == 0 { 1.0 } else { -1.0 };
            car.at = Vec2::new(WIDTH / 2.0 + x * side, HEIGHT / 2.0 + y * side);
            car.velocity = Vec2::default();
            car.heading = if team_of(seat) == 0 { 0.0 } else { PI };
            car.boost = KICKOFF_BOOST;
            car.boosting = false;
        }
        self.ball = Ball { at: Vec2::new(WIDTH / 2.0, HEIGHT / 2.0), velocity: Vec2::default() };
        self.last_touch = [NOBODY; 2];
        self.phase = Phase::Kickoff;
        self.phase_ticks = KICKOFF_TICKS;
    }

    /// Advances the match by one tick.
    pub fn step(&mut self) -> Events {
        let mut events = Events::default();
        self.tick = self.tick.wrapping_add(1);

        if self.phase == Phase::Kickoff {
            self.phase_ticks = self.phase_ticks.saturating_sub(1);
            if self.phase_ticks == 0 {
                self.phase = Phase::Play;
                events.bits |= event::KICKOFF;
            }
            return events;
        }

        for car in &mut self.cars {
            car.drive();
        }
        self.ball.at += self.ball.velocity * DT;
        self.ball.velocity = self.ball.velocity * BALL_ROLL;

        for seat in 0..SEATS {
            if self.kick(seat) {
                events.bits |= event::KICK << seat;
            }
        }
        for second in 1..SEATS {
            let (before, after) = self.cars.split_at_mut(second);
            for first in before {
                if bump(first, &mut after[0]) {
                    events.bits |= event::BUMP;
                }
            }
        }

        // The walls go last, so nothing a car pushed ends the tick outside them...
        for car in &mut self.cars {
            car.stay_inside();
        }
        let speed = self.ball.velocity.length();
        if speed > BALL_MAX_SPEED {
            self.ball.velocity = self.ball.velocity * (BALL_MAX_SPEED / speed);
        }
        if contain(&mut self.ball.at, &mut self.ball.velocity, BALL_RADIUS, BALL_BOUNCE) > 140.0 {
            events.bits |= event::BOUNCE;
        }

        self.refill(&mut events);
        match self.phase {
            Phase::Play => self.referee(&mut events),
            _ => self.wait(&mut events),
        }

        events
    }

    /// Bounces the ball off a seat's car. Returns whether the car hit it hard.
    fn kick(&mut self, seat: usize) -> bool {
        let car = &mut self.cars[seat];
        let ball = &mut self.ball;

        let forward = car.forward();
        let along = (ball.at - car.at).dot(forward).clamp(-CAR_HALF, CAR_HALF);
        let gap = ball.at - (car.at + forward * along);
        let overlap = BALL_RADIUS + CAR_RADIUS - gap.length();
        if overlap <= 0.0 {
            return false;
        }

        let normal = gap.unit_or(forward);
        ball.at += normal * (overlap * 0.85);
        car.at -= normal * (overlap * 0.15);
        if self.last_touch[0] != seat as u8 {
            self.last_touch = [seat as u8, self.last_touch[0]];
        }

        let closing = -(ball.velocity - car.velocity).dot(normal);
        if closing <= 0.0 {
            return false;
        }
        let impulse = (1.0 + KICK_BOUNCE) * closing / (1.0 + 1.0 / CAR_MASS);
        ball.velocity += normal * impulse;
        car.velocity -= normal * (impulse / CAR_MASS);

        closing > 120.0
    }

    /// Hands boost to cars on ready pads, and counts down the pads that are away.
    fn refill(&mut self, events: &mut Events) {
        for (ticks, &(x, y, big)) in self.pads.iter_mut().zip(&PAD_SPOTS) {
            if *ticks > 0 {
                *ticks -= 1;
                continue;
            }
            let spot = Vec2::new(x, y);
            let taker = self
                .cars
                .iter_mut()
                .enumerate()
                .find(|(_, car)| car.boost < 100.0 && (car.at - spot).length() < PAD_REACH);
            if let Some((seat, car)) = taker {
                car.boost = if big { 100.0 } else { (car.boost + SMALL_PAD).min(100.0) };
                *ticks = if big { BIG_PAD_TICKS } else { SMALL_PAD_TICKS };
                events.bits |= event::PAD << seat;
            }
        }
    }

    /// Counts goals and runs the clock.
    fn referee(&mut self, events: &mut Events) {
        let scored = if self.ball.at.x < -BALL_RADIUS {
            Some(1)
        } else if self.ball.at.x > WIDTH + BALL_RADIUS {
            Some(0)
        } else {
            None
        };

        if let Some(team) = scored {
            self.score[team] = self.score[team].saturating_add(1);
            self.scored = team as u8;
            self.phase = Phase::Goal;
            self.phase_ticks = GOAL_TICKS;
            events.bits |= event::GOAL << team;

            let on_team = |seat: u8| Some(usize::from(seat)).filter(|seat| *seat < SEATS && team_of(*seat) == team);
            events.scorer = on_team(self.last_touch[0]);
            events.assist = events.scorer.and(on_team(self.last_touch[1]));
            return;
        }

        self.clock = self.clock.saturating_sub(1);
        if self.clock > 0 {
            return;
        }
        if self.score[0] == self.score[1] && !self.overtime {
            self.overtime = true;
            self.clock = OVERTIME_TICKS;
            self.kick_off();
            events.bits |= event::OVERTIME;
        } else {
            self.finish(events);
        }
    }

    fn finish(&mut self, events: &mut Events) {
        self.phase = Phase::Over;
        self.phase_ticks = OVER_TICKS;
        events.bits |= event::OVER;
    }

    /// Counts down a goal celebration or the wait after a match.
    fn wait(&mut self, events: &mut Events) {
        self.phase_ticks = self.phase_ticks.saturating_sub(1);
        if self.phase_ticks > 0 {
            return;
        }

        match self.phase {
            // A goal in overtime wins the match...
            Phase::Goal if self.overtime => self.finish(events),
            Phase::Goal => self.kick_off(),
            _ => {
                let inputs = self.cars.map(|car| car.input);
                *self = Self { tick: self.tick, ..Self::new() };
                for (car, input) in self.cars.iter_mut().zip(inputs) {
                    car.input = input;
                }
                events.bits |= event::NEW_MATCH;
            }
        }
    }

    pub fn to_bytes(&self) -> [u8; WIRE_SIZE] {
        let mut bytes = [0; WIRE_SIZE];
        let mut out = Writer { bytes: &mut bytes, at: 0 };

        out.put(self.tick.to_le_bytes());
        out.put([self.phase as u8]);
        out.put(self.phase_ticks.to_le_bytes());
        out.put([self.scored]);
        out.put(self.clock.to_le_bytes());
        out.put([u8::from(self.overtime)]);
        out.put(self.score);
        out.put(self.last_touch);
        out.vec(self.ball.at);
        out.vec(self.ball.velocity);
        for car in &self.cars {
            out.vec(car.at);
            out.vec(car.velocity);
            out.put(car.heading.to_le_bytes());
            out.put(car.boost.to_le_bytes());
            out.put(car.input.to_bytes());
            out.put([u8::from(car.boosting)]);
        }
        for ticks in self.pads {
            out.put(ticks.to_le_bytes());
        }
        debug_assert_eq!(out.at, WIRE_SIZE);

        bytes
    }

    /// Reads what [`to_bytes`](Self::to_bytes) wrote.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != WIRE_SIZE {
            return None;
        }
        let mut read = Reader { bytes, at: 0 };

        let tick = u32::from_le_bytes(read.take());
        let phase = match read.take::<1>()[0] {
            0 => Phase::Kickoff,
            1 => Phase::Play,
            2 => Phase::Goal,
            3 => Phase::Over,
            _ => return None,
        };
        let phase_ticks = u16::from_le_bytes(read.take());
        let scored = read.take::<1>()[0] & 1;
        let clock = u16::from_le_bytes(read.take());
        let overtime = read.take::<1>()[0] != 0;
        let score = read.take();
        let last_touch = read.take();
        let ball = Ball { at: read.vec(), velocity: read.vec() };
        let cars = [(); SEATS].map(|()| Car {
            at: read.vec(),
            velocity: read.vec(),
            heading: f32::from_le_bytes(read.take()),
            boost: f32::from_le_bytes(read.take()),
            input: Input::from_bytes(read.take()),
            boosting: read.take::<1>()[0] != 0,
        });
        let pads = [(); PADS].map(|()| u16::from_le_bytes(read.take()));

        Some(Self { tick, phase, phase_ticks, scored, clock, overtime, score, last_touch, ball, cars, pads })
    }
}

struct Writer<'a> {
    bytes: &'a mut [u8],
    at: usize,
}

impl Writer<'_> {
    fn put<const N: usize>(&mut self, bytes: [u8; N]) {
        self.bytes[self.at..self.at + N].copy_from_slice(&bytes);
        self.at += N;
    }

    fn vec(&mut self, value: Vec2) {
        self.put(value.x.to_le_bytes());
        self.put(value.y.to_le_bytes());
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> [u8; N] {
        let mut taken = [0; N];
        taken.copy_from_slice(&self.bytes[self.at..self.at + N]);
        self.at += N;
        taken
    }

    fn vec(&mut self) -> Vec2 {
        Vec2::new(f32::from_le_bytes(self.take()), f32::from_le_bytes(self.take()))
    }
}

/// Pushes two overlapping cars apart and bounces them off each other. Returns whether they hit hard.
fn bump(first: &mut Car, second: &mut Car) -> bool {
    let (reach_first, reach_second) = (first.forward() * CAR_HALF, second.forward() * CAR_HALF);
    let (on_first, on_second) = closest_between(
        first.at - reach_first,
        first.at + reach_first,
        second.at - reach_second,
        second.at + reach_second,
    );
    let gap = on_first - on_second;
    let overlap = CAR_RADIUS * 2.0 - gap.length();
    if overlap <= 0.0 {
        return false;
    }

    let normal = gap.unit_or((first.at - second.at).unit_or(Vec2::new(1.0, 0.0)));
    first.at += normal * (overlap / 2.0);
    second.at -= normal * (overlap / 2.0);

    let closing = -(first.velocity - second.velocity).dot(normal);
    if closing <= 0.0 {
        return false;
    }
    let impulse = (1.0 + BUMP_BOUNCE) * closing / 2.0;
    first.velocity += normal * impulse;
    second.velocity -= normal * impulse;

    closing > 220.0
}

/// The closest points of two line segments, the first on `a` to `b` and the second on `c` to `d`.
fn closest_between(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> (Vec2, Vec2) {
    let (first, second, apart) = (b - a, d - c, a - c);
    let (first_squared, second_squared) = (first.dot(first), second.dot(second));
    let (lean, toward_first, toward_second) = (first.dot(second), first.dot(apart), second.dot(apart));

    // Along the first segment, as if both went on forever. Parallel segments start from the middle.
    let spread = first_squared * second_squared - lean * lean;
    let mut s = if spread > 0.0001 {
        ((lean * toward_second - toward_first * second_squared) / spread).clamp(0.0, 1.0)
    } else {
        0.5
    };

    // Then along the second, and back along the first when the second ran out...
    let mut t = (lean * s + toward_second) / second_squared;
    if t < 0.0 {
        t = 0.0;
        s = (-toward_first / first_squared).clamp(0.0, 1.0);
    } else if t > 1.0 {
        t = 1.0;
        s = ((lean - toward_first) / first_squared).clamp(0.0, 1.0);
    }

    (a + first * s, c + second * t)
}

/// Keeps a circle inside the pitch and its goals, and bounces its velocity off what it hit.
/// Returns how fast it hit.
fn contain(at: &mut Vec2, velocity: &mut Vec2, radius: f32, bounce: f32) -> f32 {
    let mut impact: f32 = 0.0;
    let mut push = |at: &mut Vec2, normal: Vec2, depth: f32| {
        *at += normal * depth;
        let into = -velocity.dot(normal);
        if into > 0.0 {
            *velocity += normal * (into * (1.0 + bounce));
            impact = impact.max(into);
        }
    };

    // The two ends, each a wall with a goal in the middle...
    let middle = HEIGHT / 2.0;
    for (line, out) in [(0.0, -1.0), (WIDTH, 1.0)] {
        let past = (at.x - line) * out;
        if past <= -radius {
            continue;
        }
        let inward = Vec2::new(-out, 0.0);
        let off_center = at.y - middle;

        if off_center.abs() >= GOAL_HALF {
            push(at, inward, past + radius);
        } else if past < 0.0 {
            // In front of the goal's mouth, only the posts are in the way.
            for side in [-1.0, 1.0] {
                let from_post = *at - Vec2::new(line, middle + GOAL_HALF * side);
                let distance = from_post.length();
                if distance < radius {
                    push(at, from_post.unit_or(inward), radius - distance);
                }
            }
        } else {
            // Inside the goal, there are its sides and its net.
            let room = GOAL_HALF - radius;
            if off_center > room {
                push(at, Vec2::new(0.0, -1.0), off_center - room);
            } else if off_center < -room {
                push(at, Vec2::new(0.0, 1.0), -room - off_center);
            }
            if past > GOAL_DEPTH - radius {
                push(at, inward, past - (GOAL_DEPTH - radius));
            }
        }
    }

    if at.y < radius {
        push(at, Vec2::new(0.0, 1.0), radius - at.y);
    } else if at.y > HEIGHT - radius {
        push(at, Vec2::new(0.0, -1.0), at.y - (HEIGHT - radius));
    }

    for (x, y) in [(CORNER, CORNER), (WIDTH - CORNER, CORNER), (CORNER, HEIGHT - CORNER), (WIDTH - CORNER, HEIGHT - CORNER)] {
        let from_center = *at - Vec2::new(x, y);
        // Only the quarter of the circle that faces the corner is wall.
        let faces_corner = (from_center.x < 0.0) == (x < WIDTH / 2.0) && (from_center.y < 0.0) == (y < HEIGHT / 2.0);
        let distance = from_center.length();
        if faces_corner && distance > CORNER - radius {
            push(at, from_center * (-1.0 / distance), distance - (CORNER - radius));
        }
    }

    impact
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A world with play under way, and every car but seat 0's parked out of the way.
    fn playing() -> World {
        let mut world = World::new();
        while world.phase == Phase::Kickoff {
            world.step();
        }
        for (seat, car) in world.cars.iter_mut().enumerate().skip(1) {
            car.at = Vec2::new(300.0 + 200.0 * seat as f32, 60.0);
        }
        world
    }

    /// Steps until an event with any of `bits`, and returns the tick's events.
    fn step_until(world: &mut World, bits: u32, limit: u32) -> Option<Events> {
        (0..limit).map(|_| world.step()).find(|events| events.has(bits))
    }

    fn xorshift(state: &mut u64) -> u64 {
        *state ^= *state << 13;
        *state ^= *state >> 7;
        *state ^= *state << 17;
        *state
    }

    /// Gives every car a new random input.
    fn scramble(world: &mut World, state: &mut u64) {
        for car in &mut world.cars {
            let bits = xorshift(state);
            car.input = Input::from_bytes([(bits >> 16) as u8, (bits >> 24) as u8, (bits >> 32) as u8]);
        }
    }

    #[test]
    fn a_car_that_drives_the_ball_into_the_goal_scores_for_its_team() {
        let mut world = playing();
        world.cars[0].input = Input::pedals(1.0, 0.0, false);

        let events = step_until(&mut world, event::GOAL | event::GOAL << 1, 600).expect("a goal");

        assert!(events.has(event::GOAL), "team 0 attacks toward WIDTH");
        assert_eq!(events.scorer, Some(0));
        assert_eq!(events.assist, None);
        assert_eq!(world.score, [1, 0]);
        assert_eq!(world.phase, Phase::Goal);

        // After the celebration everyone lines up again, with the ball back on its spot.
        step_until(&mut world, event::KICKOFF, 600).expect("another kickoff");
        assert_eq!(world.ball.at, Vec2::new(WIDTH / 2.0, HEIGHT / 2.0));
        assert_eq!(world.score, [1, 0]);
    }

    #[test]
    fn an_own_goal_counts_for_the_other_team_and_has_no_scorer() {
        let mut world = playing();
        // Seat 0 defends the goal at x = 0, and knocks the ball into it.
        world.cars[0].at = Vec2::new(700.0, 500.0);
        world.cars[0].heading = PI;
        world.ball.at = Vec2::new(600.0, 500.0);
        world.cars[0].input = Input::pedals(1.0, 0.0, false);

        let events = step_until(&mut world, event::GOAL | event::GOAL << 1, 600).expect("a goal");

        assert!(events.has(event::GOAL << 1));
        assert_eq!(events.scorer, None);
        assert_eq!(world.score, [0, 1]);
    }

    #[test]
    fn the_ball_scores_through_the_mouth_and_bounces_off_the_wall_and_the_posts() {
        let post = HEIGHT / 2.0 - GOAL_HALF;
        let shoot = |y: f32| {
            let mut world = playing();
            world.cars[0].at = Vec2::new(900.0, 940.0);
            world.ball = Ball { at: Vec2::new(300.0, y), velocity: Vec2::new(-900.0, 0.0) };
            let goal = step_until(&mut world, event::GOAL << 1, 120).is_some();
            (goal, world.ball)
        };

        // Just inside the post, with room for the whole ball.
        assert!(shoot(post + BALL_RADIUS + 2.0).0);
        // Square on the post, and just wide of it.
        for y in [post + 1.0, post, post - 2.0] {
            let (goal, ball) = shoot(y);
            assert!(!goal, "a shot at y = {y} must not score");
            assert!(ball.at.x > 0.0 && ball.velocity.x > 0.0, "a shot at y = {y} must come back: {ball:?}");
        }
    }

    #[test]
    fn nothing_leaves_the_pitch_however_everyone_drives() {
        for seed in 1..=8u64 {
            let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
            let mut world = World::new();

            for tick in 0..20_000 {
                if tick % 23 == 0 {
                    scramble(&mut world, &mut state);
                }
                world.step();

                // Worked out apart from `contain`: past a goal line there is only the goal, in front
                // of a mouth there are the posts, and everywhere else the walls and the corners.
                let inside = |at: Vec2, radius: f32, slack: f32| {
                    let room = radius - slack;
                    let off_center = (at.y - HEIGHT / 2.0).abs();
                    let past = (-at.x).max(at.x - WIDTH);
                    if past > 0.0 {
                        return off_center <= GOAL_HALF - room && past <= GOAL_DEPTH - room;
                    }

                    let corner = Vec2::new(at.x.clamp(CORNER, WIDTH - CORNER), at.y.clamp(CORNER, HEIGHT - CORNER));
                    let clear_of_end = if off_center >= GOAL_HALF { -past >= room } else { past.hypot(GOAL_HALF - off_center) >= room };
                    let in_corner = corner.x != at.x && corner.y != at.y;

                    clear_of_end && at.y >= room && at.y <= HEIGHT - room && (!in_corner || (at - corner).length() <= CORNER - room)
                };
                assert!(inside(world.ball.at, BALL_RADIUS, 0.02), "seed {seed}, tick {tick}: ball at {:?}", world.ball.at);
                for car in &world.cars {
                    for end in [1.0, -1.0] {
                        let point = car.at + car.forward() * (CAR_HALF * end);
                        // A car's two ends share one body, so each may sit a hair into a wall.
                        assert!(inside(point, CAR_RADIUS, 0.5), "seed {seed}, tick {tick}: car end at {point:?}");
                    }
                    assert!(car.velocity.length() < 1200.0, "seed {seed}, tick {tick}: car at {:?}", car.velocity);
                }
            }
        }
    }

    #[test]
    fn a_world_read_back_from_its_bytes_plays_on_the_same() {
        let mut state = 0x1234_5678_9abc_def1;
        let mut world = World::new();
        for tick in 0..900 {
            if tick % 17 == 0 {
                scramble(&mut world, &mut state);
            }
            world.step();
        }

        let mut copy = World::from_bytes(&world.to_bytes()).expect("a world");
        assert_eq!(copy, world);

        for tick in 0..900 {
            if tick % 17 == 0 {
                let mut same = state;
                scramble(&mut world, &mut state);
                scramble(&mut copy, &mut same);
            }
            assert_eq!(copy.step(), world.step());
        }
        assert_eq!(copy.to_bytes(), world.to_bytes());
        assert_eq!(World::from_bytes(&world.to_bytes()[1..]), None);
    }

    #[test]
    fn boost_is_faster_runs_out_and_comes_back_from_a_pad() {
        let top_speed = |boost: bool| {
            let mut world = playing();
            world.cars[0].at = Vec2::new(200.0, 300.0);
            world.cars[0].input = Input::pedals(1.0, 0.0, boost);
            (0..45).map(|_| { world.step(); world.cars[0].velocity.x }).fold(0.0, f32::max)
        };
        assert!(top_speed(false) <= MAX_SPEED + 0.01);
        assert!(top_speed(true) > MAX_SPEED + 100.0);

        // Away from every pad, a held boost empties the tank and then does nothing.
        let mut world = playing();
        world.cars[0].at = Vec2::new(400.0, 300.0);
        world.cars[0].heading = PI / 2.0;
        world.cars[0].input = Input::pedals(0.0, 0.0, true);
        for _ in 0..90 {
            world.step();
        }
        assert_eq!(world.cars[0].boost, 0.0);
        assert!(!world.cars[0].boosting);

        // Coasting onto the big pad at (230, 850) fills the tank, and the pad goes away for a while.
        world.cars[0].at = Vec2::new(230.0, 845.0);
        let events = world.step();
        assert!(events.has(event::PAD));
        assert_eq!(world.cars[0].boost, 100.0);
        assert_eq!(world.pads[1], BIG_PAD_TICKS);
    }

    #[test]
    fn a_level_match_goes_to_overtime_and_the_next_goal_wins_it() {
        let mut world = playing();
        world.clock = 2;
        assert!(step_until(&mut world, event::OVERTIME, 5).is_some());
        assert!(world.overtime);
        assert_eq!((world.phase, world.clock), (Phase::Kickoff, OVERTIME_TICKS));

        step_until(&mut world, event::KICKOFF, 600).expect("play");
        world.ball = Ball { at: Vec2::new(WIDTH - 100.0, 500.0), velocity: Vec2::new(900.0, 0.0) };
        world.cars[1].at = Vec2::new(900.0, 940.0);
        assert!(step_until(&mut world, event::GOAL, 60).is_some());
        assert!(step_until(&mut world, event::OVER, 600).is_some());
        assert_eq!((world.phase, world.score), (Phase::Over, [1, 0]));

        // And the match after it starts from nothing.
        assert!(step_until(&mut world, event::NEW_MATCH, 1200).is_some());
        assert_eq!((world.phase, world.score, world.clock, world.overtime), (Phase::Kickoff, [0, 0], MATCH_TICKS, false));
    }

    #[test]
    fn a_car_told_which_way_to_go_turns_around_and_gets_there() {
        let mut world = playing();
        world.ball.at = Vec2::new(900.0, 900.0);
        world.cars[0].at = Vec2::new(900.0, 400.0);
        world.cars[0].heading = 0.0;
        // Straight back the way it faces.
        world.cars[0].input = Input::toward(-1.0, 0.0, false);
        for _ in 0..120 {
            world.step();
        }

        let car = world.cars[0];
        assert!(car.at.x < 600.0, "the car should be well on its way: {car:?}");
        assert!(wrap(car.heading - PI).abs() < 0.1, "the car should face where it is going: {car:?}");
    }
}
