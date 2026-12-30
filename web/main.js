// Loads the Rust game and connects it to the canvas, keyboard and speakers.
const KEYS = { ArrowUp: 1, ArrowDown: 2, ArrowLeft: 4, ArrowRight: 8, KeyA: 16, Enter: 32, ShiftRight: 64, F2: 128 };
const SIREN = 1, FIRE = 2;

let held = 0;
let tapped = 0; // keys that went down since the last tick, so short taps count
let audio;
const sounds = {};
let fireVoice;

async function loadSounds() {
  // iPhone and iPad silence web audio when the ringer is off, unless the page
  // says it is playing media.
  if (navigator.audioSession) navigator.audioSession.type = "playback";
  audio = new AudioContext();
  for (const name of ["siren", "fire"]) {
    const data = await (await fetch(`assets/${name}.wav`)).arrayBuffer();
    sounds[name] = await audio.decodeAudioData(data);
  }
}

// Browsers only allow sound after a key press, tap or click.
function unlockSound() {
  if (!audio) loadSounds();
  else audio.resume();
}

function play(name, volume) {
  if (!sounds[name]) return null;
  const source = audio.createBufferSource();
  const gain = audio.createGain();
  source.buffer = sounds[name];
  gain.gain.value = volume;
  source.connect(gain).connect(audio.destination);
  source.start();
  return source;
}

async function start() {
  const { instance } = await WebAssembly.instantiateStreaming(fetch("firestarter.wasm"), {});
  const game = instance.exports;
  game.init((Math.random() * 2 ** 32) >>> 0);
  const context = document.getElementById("screen").getContext("2d");

  addEventListener("keydown", (event) => {
    unlockSound();
    const bit = KEYS[event.code];
    if (!bit || event.metaKey || event.ctrlKey || event.altKey) return;
    event.preventDefault();
    held |= bit;
    if (!event.repeat) tapped |= bit;
  });
  addEventListener("touchend", unlockSound);
  addEventListener("click", unlockSound);
  addEventListener("keyup", (event) => { held &= ~(KEYS[event.code] || 0); });
  addEventListener("blur", () => { held = 0; game.set_paused(1); });
  addEventListener("focus", () => game.set_paused(0));

  // The original ran its logic at 100 steps a second.
  let last = performance.now();
  let owed = 0;
  function frame(now) {
    owed += Math.min(now - last, 250);
    last = now;
    for (; owed >= 10; owed -= 10) {
      const events = game.tick(held | tapped);
      tapped = 0;
      if (events & SIREN) play("siren", 200 / 255);
      if (events & FIRE) {
        fireVoice?.stop();
        fireVoice = play("fire", 100 / 255);
      }
    }
    const pointer = game.render(); // may grow memory, so read buffer afterwards
    const pixels = new Uint8ClampedArray(game.memory.buffer, pointer, 200 * 300 * 4);
    context.putImageData(new ImageData(pixels, 200, 300), 0, 0);
    requestAnimationFrame(frame);
  }
  requestAnimationFrame(frame);
}

start();
