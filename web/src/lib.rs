//! The browser side: a few plain exports, no bindings generator needed.

mod game;
mod gfx;
mod sprite;

use std::cell::RefCell;

use game::{Game, HEIGHT, WIDTH};
use gfx::Bitmap;

struct State {
    game: Game,
    screen: Bitmap,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    STATE.with(|s| f(s.borrow_mut().as_mut().expect("init() was not called")))
}

#[no_mangle]
pub extern "C" fn init(seed: u32) {
    let state = State { game: Game::new(seed), screen: Bitmap::new(WIDTH, HEIGHT) };
    STATE.with(|s| *s.borrow_mut() = Some(state));
}

/// Advances 1/100 s and returns the sound events that happened.
#[no_mangle]
pub extern "C" fn tick(keys: u32) -> u32 {
    with(|s| {
        s.game.update(keys);
        s.game.take_events()
    })
}

#[no_mangle]
pub extern "C" fn set_paused(paused: u32) {
    with(|s| s.game.paused = paused != 0);
}

/// Draws the frame and returns a pointer to 200x300 RGBA pixels.
#[no_mangle]
pub extern "C" fn render() -> *const u8 {
    with(|s| {
        s.game.draw(&mut s.screen);
        s.screen.px.as_ptr().cast()
    })
}
