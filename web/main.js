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

// Touch buttons. The pad follows a sliding thumb and allows diagonals.
function connectTouch() {
  const pad = document.getElementById("pad");
  const DIRECTIONS = KEYS.ArrowUp | KEYS.ArrowDown | KEYS.ArrowLeft | KEYS.ArrowRight;
  let thumb = null;
  const steer = (event) => {
    const box = pad.getBoundingClientRect();
    const x = (event.clientX - box.left) / box.width - 0.5;
    const y = (event.clientY - box.top) / box.height - 0.5;
    const distance = Math.hypot(x, y);
    let bits = 0;
    if (distance > 0.08) {
      if (x / distance > 0.38) bits |= KEYS.ArrowRight;
      if (x / distance < -0.38) bits |= KEYS.ArrowLeft;
      if (y / distance > 0.38) bits |= KEYS.ArrowDown;
      if (y / distance < -0.38) bits |= KEYS.ArrowUp;
    }
    held = (held & ~DIRECTIONS) | bits;
    tapped |= bits;
  };
  pad.addEventListener("pointerdown", (event) => {
    thumb = event.pointerId;
    pad.setPointerCapture(thumb);
    steer(event);
  });
  pad.addEventListener("pointermove", (event) => { if (event.pointerId === thumb) steer(event); });
  pad.addEventListener("lostpointercapture", () => { thumb = null; held &= ~DIRECTIONS; });

  for (const button of document.querySelectorAll("button[data-key]")) {
    const bit = KEYS[button.dataset.key];
    button.addEventListener("pointerdown", (event) => {
      button.setPointerCapture(event.pointerId);
      held |= bit;
      tapped |= bit;
    });
    button.addEventListener("lostpointercapture", () => { held &= ~bit; });
  }
  document.getElementById("music").addEventListener("click", switchMusic);
  document.getElementById("controls").addEventListener("contextmenu", (event) => event.preventDefault());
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
