# Fire Starter in the browser

A Rust port of the 2005 Allegro game, compiled to WebAssembly. No crates, no
bindings generator: the game draws into a 200x300 buffer that `main.js` copies
to a canvas.

## Build and run

Needs Rust with the wasm target (`rustup target add wasm32-unknown-unknown`)
and Python 3.

```bash
./build.sh
```

```bash
python3 -m http.server 8030 --directory dist
```

Then open http://localhost:8030. `cargo test --release` plays 20 random games.

## Controls

Arrows move, A burns, Enter starts and pauses, right Shift changes
the music, F2 returns to the title.

Game controllers work too: stick or d-pad moves, A burns, Start starts and
pauses, Y changes the music.

## Differences from the original

- `src/music.rs` plays the two tracker modules in `../data`, in place of DUMB.
  It supports only the effects those two files use.
- Touch screens get a direction pad and buttons. A thumb anywhere on the left
  half steers, and anywhere on the right half burns.
- Enter on the title screen starts the game without also pausing it, and after
  game over it stops at the title instead of skipping straight to a new game.
- Escape and F9 (quit, fullscreen) are left to the browser.
