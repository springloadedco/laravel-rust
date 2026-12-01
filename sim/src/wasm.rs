//! What a page calls. It writes a snapshot's bytes into the buffer, and reads floats back from it.

use crate::{
    BALL_RADIUS, CAR_HALF, CAR_RADIUS, CORNER, GOAL_DEPTH, GOAL_HALF, HEIGHT, Input, KICKOFF_TICKS, MATCH_TICKS,
    PAD_SPOTS, PADS, SEATS, TICKS_PER_SECOND, WIDTH, WIRE_SIZE, World,
};

const BUFFER_SIZE: usize = 1024;

/// Aligned, so the page can read it as an array of floats.
#[repr(C, align(8))]
struct Buffer([u8; BUFFER_SIZE]);

static mut BUFFER: Buffer = Buffer([0; BUFFER_SIZE]);
static mut WORLD: Option<World> = None;

// A page runs one thread, and no function here calls back into the page, so nothing else holds
// either of these while a function uses it.
fn bytes() -> &'static mut [u8; BUFFER_SIZE] {
    unsafe { &mut (*(&raw mut BUFFER)).0 }
}

fn world() -> &'static mut World {
    unsafe { (*(&raw mut WORLD)).get_or_insert_with(World::new) }
}

/// Writes floats to the buffer, and returns how many.
fn floats(values: impl IntoIterator<Item = f32>) -> usize {
    let mut count = 0;
    for (slot, value) in bytes().chunks_exact_mut(4).zip(values) {
        slot.copy_from_slice(&value.to_le_bytes());
        count += 1;
    }
    count
}

fn flag(value: bool) -> f32 {
    f32::from(u8::from(value))
}

/// Where the buffer is in the module's memory.
#[unsafe(no_mangle)]
pub extern "C" fn buffer() -> *mut u8 {
    bytes().as_mut_ptr()
}

/// Writes the pitch's measurements, then each pad's x, y, and whether it is a big one.
#[unsafe(no_mangle)]
pub extern "C" fn config() -> usize {
    let sizes = [
        WIDTH,
        HEIGHT,
        CORNER,
        GOAL_HALF,
        GOAL_DEPTH,
        BALL_RADIUS,
        CAR_RADIUS,
        CAR_HALF,
        TICKS_PER_SECOND as f32,
        SEATS as f32,
        PADS as f32,
        f32::from(MATCH_TICKS),
        f32::from(KICKOFF_TICKS),
        WIRE_SIZE as f32,
    ];
    let pads = PAD_SPOTS.iter().flat_map(|&(x, y, big)| [x, y, flag(big)]);

    floats(sizes.into_iter().chain(pads))
}

/// Replaces the world with the one in the buffer's first `length` bytes. Returns 1 if they were a world.
#[unsafe(no_mangle)]
pub extern "C" fn load(length: usize) -> u32 {
    match bytes().get(..length).and_then(World::from_bytes) {
        Some(loaded) => {
            *world() = loaded;
            1
        }
        None => 0,
    }
}

/// Sets what a seat's driver is doing, as [`Input::to_bytes`] writes it.
#[unsafe(no_mangle)]
pub extern "C" fn set_input(seat: usize, flags: u32, a: i32, b: i32) {
    if let Some(car) = world().cars.get_mut(seat) {
        car.input = Input::from_bytes([flags as u8, a as i8 as u8, b as i8 as u8]);
    }
}

/// Advances the world a tick, and returns what happened as [`event`](crate::event) bits.
#[unsafe(no_mangle)]
pub extern "C" fn step() -> u32 {
    world().step().bits
}

/// Writes what a page draws: 8 floats for the match, 4 for the ball, 7 for each car, and 1 for each pad.
#[unsafe(no_mangle)]
pub extern "C" fn view() -> usize {
    let world = *world();
    let game = [
        (world.tick % (1 << 20)) as f32,
        f32::from(world.phase as u8),
        f32::from(world.phase_ticks),
        f32::from(world.scored),
        f32::from(world.clock),
        flag(world.overtime),
        f32::from(world.score[0]),
        f32::from(world.score[1]),
        world.ball.at.x,
        world.ball.at.y,
        world.ball.velocity.x,
        world.ball.velocity.y,
    ];
    let cars = world.cars.into_iter().flat_map(|car| {
        [car.at.x, car.at.y, car.heading, car.velocity.x, car.velocity.y, car.boost, flag(car.boosting)]
    });
    let pads = world.pads.into_iter().map(|ticks| flag(ticks == 0));

    floats(game.into_iter().chain(cars).chain(pads))
}
