//! What a page calls. It writes a world's bytes into the buffer, and reads pixels back.

use crate::{CELLS, FLIP_TICKS, HEADER, HEIGHT, Stroke, TICKS_PER_BEAT, TICKS_PER_SECOND, WIDTH, World};

/// Room for any world's bytes, which are never more than the header and one a cell.
static mut BUFFER: [u8; HEADER + CELLS] = [0; HEADER + CELLS];
static mut PIXELS: [u8; CELLS * 4] = [0; CELLS * 4];
static mut WORLD: Option<World> = None;

// A page runs one thread, and no function here calls back into the page, so nothing else holds
// any of these while a function uses it.
fn bytes() -> &'static mut [u8; HEADER + CELLS] {
    unsafe { &mut *(&raw mut BUFFER) }
}

fn world() -> &'static mut World {
    unsafe { (*(&raw mut WORLD)).get_or_insert_with(World::blank) }
}

/// Where the buffer is in the module's memory.
#[unsafe(no_mangle)]
pub extern "C" fn buffer() -> *mut u8 {
    bytes().as_mut_ptr()
}

#[unsafe(no_mangle)]
pub extern "C" fn width() -> usize {
    WIDTH
}

#[unsafe(no_mangle)]
pub extern "C" fn height() -> usize {
    HEIGHT
}

#[unsafe(no_mangle)]
pub extern "C" fn flip_ticks() -> u32 {
    FLIP_TICKS
}

#[unsafe(no_mangle)]
pub extern "C" fn ticks_per_second() -> u32 {
    TICKS_PER_SECOND
}

#[unsafe(no_mangle)]
pub extern "C" fn ticks_per_beat() -> u32 {
    TICKS_PER_BEAT
}

/// Replaces the world with the one in the buffer's first `length` bytes. Returns 1 if they were a world.
#[unsafe(no_mangle)]
pub extern "C" fn load(tick: u32, length: usize) -> u32 {
    match bytes().get(..length).and_then(|bytes| World::decode(tick, bytes)) {
        Some(loaded) => {
            *world() = loaded;
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn paint(element: u32, radius: u32, from_x: u32, from_y: u32, to_x: u32, to_y: u32) {
    let stroke = Stroke {
        element: element as u8,
        radius: radius as u16,
        from: (from_x as u16, from_y as u16),
        to: (to_x as u16, to_y as u16),
    };

    if stroke.is_allowed() {
        world().paint(&stroke);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn step() {
    world().step();
}

#[unsafe(no_mangle)]
pub extern "C" fn tick() -> u32 {
    world().tick
}

#[unsafe(no_mangle)]
pub extern "C" fn hash() -> u32 {
    world().hash()
}

/// Which way things fall: 1 is down the page, and -1 is up it.
#[unsafe(no_mangle)]
pub extern "C" fn gravity() -> i32 {
    world().gravity()
}

#[unsafe(no_mangle)]
pub extern "C" fn ticks_to_turn() -> u32 {
    world().ticks_to_turn()
}

/// Turn gravity over now, as the server did on a beat when people voted for it.
#[unsafe(no_mangle)]
pub extern "C" fn turn() {
    world().turn();
}

/// Draws the world, and returns where its pixels are: four bytes a cell.
#[unsafe(no_mangle)]
pub extern "C" fn render() -> *const u8 {
    let pixels = unsafe { &mut *(&raw mut PIXELS) };
    world().render(pixels);

    pixels.as_ptr()
}
