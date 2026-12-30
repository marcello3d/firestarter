// Loads the Rust game and connects it to the canvas, keyboard and speakers.
const KEYS = { ArrowUp: 1, ArrowDown: 2, ArrowLeft: 4, ArrowRight: 8, KeyA: 16, Enter: 32, ShiftRight: 64, F2: 128 };
const SIREN = 1, FIRE = 2, SWITCH_MUSIC = 4;

let held = 0;
let tapped = 0; // keys that went down since the last tick, so short taps count
let audio;
const sounds = {};
let fireVoice;
let game;
let tune = Math.floor(Math.random() * 2);
let musicEnd = 0; // when the music scheduled so far runs out
let musicVoices = [];

async function loadSounds() {
  // iPhone and iPad silence web audio when the ringer is off, unless the page
  // says it is playing media.
  if (navigator.audioSession) navigator.audioSession.type = "playback";
  audio = new AudioContext();
  startMusic();
  setInterval(feedMusic, 100);
  for (const name of ["siren", "fire"]) {
    const data = await (await fetch(`assets/${name}.wav`)).arrayBuffer();
    sounds[name] = await audio.decodeAudioData(data);
  }
}

function startMusic() {
  for (const voice of musicVoices) voice.stop();
  musicVoices = [];
  musicEnd = 0;
  game.music_start(tune, audio.sampleRate);
  feedMusic();
}

function switchMusic() {
  tune = 1 - tune;
  if (audio) startMusic();
}

// Keeps about a second of music scheduled, in pieces that join exactly.
function feedMusic() {
  if (audio.state !== "running") return;
  const frames = Math.round(audio.sampleRate / 4);
  if (musicEnd < audio.currentTime) {
    musicEnd = Math.ceil((audio.currentTime + 0.05) * audio.sampleRate) / audio.sampleRate;
  }
  while (musicEnd < audio.currentTime + 1) {
    const pointer = game.music_render(frames); // may grow memory, so read buffer afterwards
    const stereo = new Float32Array(game.memory.buffer, pointer, frames * 2);
    const buffer = audio.createBuffer(2, frames, audio.sampleRate);
    for (let side = 0; side < 2; side++) {
      const channel = buffer.getChannelData(side);
      for (let i = 0; i < frames; i++) channel[i] = stereo[i * 2 + side];
    }
    const voice = audio.createBufferSource();
    voice.buffer = buffer;
    voice.connect(audio.destination);
    voice.onended = () => { musicVoices = musicVoices.filter((other) => other !== voice); };
    voice.start(musicEnd);
    musicVoices.push(voice);
    musicEnd += frames / audio.sampleRate;
  }
}

// Browsers only allow sound after a key press, tap or click.
function unlockSound() {
  if (!audio) loadSounds();
  else if (audio.state !== "running") audio.resume();
}

// Touch controls. A thumb anywhere on the left steers and anywhere on the right
// burns, so neither has to find its button.
function connectTouch() {
  const main = document.querySelector("main");
  const pad = document.getElementById("pad");
  const knob = document.getElementById("knob");
  const burn = document.getElementById("burn");
  const { ArrowUp, ArrowDown, ArrowLeft, ArrowRight } = KEYS;
  const DIRECTIONS = ArrowUp | ArrowDown | ArrowLeft | ArrowRight;
  // Clockwise from right, an eighth of a turn each.
  const EIGHTHS = [
    ArrowRight, ArrowRight | ArrowDown, ArrowDown, ArrowDown | ArrowLeft,
    ArrowLeft, ArrowLeft | ArrowUp, ArrowUp, ArrowUp | ArrowRight,
  ];
  const DEAD = 10, REACH = 48; // pixels
  let thumb = null, centerX = 0, centerY = 0, eighth = null;
  const burning = new Set();

  function steer(x, y) {
    let dx = x - centerX, dy = y - centerY;
    const distance = Math.hypot(dx, dy);
    if (distance > REACH) {
      // The center trails behind the thumb, so turning back is always quick.
      centerX += dx * (1 - REACH / distance);
      centerY += dy * (1 - REACH / distance);
      dx = x - centerX;
      dy = y - centerY;
    }
    if (distance < DEAD) {
      eighth = null;
    } else {
      // Streets drop one pixel for every two across, so stretch the angle to
      // match: pointing along a street then walks along it.
      const turn = (Math.atan2(dy * 2, dx) / (Math.PI / 4) + 8) % 8;
      const off = eighth === null ? 8 : Math.abs(((turn - eighth + 12) % 8) - 4);
      if (off > 0.7) eighth = Math.round(turn) % 8; // past halfway, so it does not flicker
    }
    held = (held & ~DIRECTIONS) | (eighth === null ? 0 : EIGHTHS[eighth]);
    knob.style.transform = `translate(${dx}px, ${dy}px)`;
  }

  main.addEventListener("pointerdown", (event) => {
    if (event.pointerType === "mouse" && !event.target.closest("#controls")) return;
    if (event.target.closest("button, a")) return;
    if (event.clientX < innerWidth / 2) {
      if (thumb !== null) return;
      thumb = event.pointerId;
      const box = pad.getBoundingClientRect();
      const padX = box.left + box.width / 2, padY = box.top + box.height / 2;
      const onPad = Math.hypot(event.clientX - padX, event.clientY - padY) < box.width / 2;
      centerX = onPad ? padX : event.clientX;
      centerY = onPad ? padY : event.clientY;
      eighth = null;
      steer(event.clientX, event.clientY);
      tapped |= held & DIRECTIONS;
    } else {
      burning.add(event.pointerId);
      held |= KEYS.KeyA;
      tapped |= KEYS.KeyA;
      burn.classList.add("down");
    }
  });
  addEventListener("pointermove", (event) => {
    if (event.pointerId === thumb) steer(event.clientX, event.clientY);
  });
  const release = (event) => {
    if (event.pointerId === thumb) {
      thumb = null;
      held &= ~DIRECTIONS;
      knob.style.transform = "";
    }
    if (burning.delete(event.pointerId) && !burning.size) {
      held &= ~KEYS.KeyA;
      burn.classList.remove("down");
    }
  };
  addEventListener("pointerup", release);
  addEventListener("pointercancel", release);

  // Touches act on pointerdown, because their clicks are cancelled below.
  const onPress = (id, action) => {
    const button = document.getElementById(id);
    button.addEventListener("pointerdown", (event) => { if (event.pointerType !== "mouse") action(); });
    button.addEventListener("click", action);
  };
  onPress("start", () => { tapped |= KEYS.Enter; });
  onPress("music", switchMusic);

  // Safari can zoom on a double tap whatever the page's styles say. Cancelling
  // the touch is what stops it; links keep working, and the credits still scroll.
  main.addEventListener("touchstart", (event) => {
    if (!event.target.closest("a")) event.preventDefault();
  }, { passive: false });
  let lastTap = -Infinity;
  document.addEventListener("touchend", (event) => {
    if (event.timeStamp - lastTap < 400 && event.cancelable) event.preventDefault();
    lastTap = event.timeStamp;
  }, { passive: false });
  document.addEventListener("dblclick", (event) => event.preventDefault());
  main.addEventListener("contextmenu", (event) => event.preventDefault());
  // Safari ignores the viewport's zoom limit and asks this way instead.
  for (const name of ["gesturestart", "gesturechange"]) {
    document.addEventListener(name, (event) => event.preventDefault(), { passive: false });
  }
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
  game = instance.exports;
  game.init((Math.random() * 2 ** 32) >>> 0);
  const context = document.getElementById("screen").getContext("2d");

  connectTouch();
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
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) {
      held = 0;
      game.set_paused(1);
      audio?.suspend();
    } else {
      audio?.resume();
    }
  });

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
      if (events & SWITCH_MUSIC) switchMusic();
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
