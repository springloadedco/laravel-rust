//! What a page calls. It writes a world's bytes into the buffer, and reads cells straight from the
//! module's memory to draw them.

use crate::{CELLS, CHUNK, Edit, TICKS_PER_BEAT, TICKS_PER_SECOND, World};

/// Room for any world's bytes: its header, and at most three bytes a cell.
static mut BUFFER: [u8; 3 * CELLS] = [0; 3 * CELLS];
static mut WORLD: Option<World> = None;

// A page runs one thread, and no function here calls back into the page, so nothing else holds
// either of these while a function uses it.
fn bytes() -> &'static mut [u8; 3 * CELLS] {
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
    world().width()
}

#[unsafe(no_mangle)]
pub extern "C" fn height() -> usize {
    world().height()
}

#[unsafe(no_mangle)]
pub extern "C" fn depth() -> usize {
    world().depth()
}

#[unsafe(no_mangle)]
pub extern "C" fn chunk() -> usize {
    CHUNK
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

/// Changes a cell as the server did on a beat.
#[unsafe(no_mangle)]
pub extern "C" fn edit(kind: u32, x: u32, y: u32, z: u32) {
    world().edit(&Edit { kind: kind as u8, x: x as u16, y: y as u16, z: z as u16 });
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

#[unsafe(no_mangle)]
pub extern "C" fn loose() -> usize {
    world().loose()
}

/// Where the cells are: x fastest, then z, then y from the floor up.
#[unsafe(no_mangle)]
pub extern "C" fn cells() -> *const u8 {
    world().cells().as_ptr()
}

/// Where the chunks' dirty marks are, one byte each, x fastest, then z, then y.
#[unsafe(no_mangle)]
pub extern "C" fn dirty() -> *const u8 {
    world().dirty().as_ptr()
}

/// The page has drawn every chunk as it is now.
#[unsafe(no_mangle)]
pub extern "C" fn drawn() {
    world().drawn();
}
