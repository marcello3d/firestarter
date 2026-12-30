// Loads the Rust game and connects it to the canvas, keyboard and speakers.
const KEYS = { ArrowUp: 1, ArrowDown: 2, ArrowLeft: 4, ArrowRight: 8, KeyA: 16, Enter: 32, ShiftRight: 64, F2: 128 };
const ASSIST = 256; // steering by touch or controller: slide along walls
const { ArrowUp, ArrowDown, ArrowLeft, ArrowRight } = KEYS;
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

let openedAt = 0;
let clock = 0, clockMovedAt = 0; // the sound clock stands still while sound is frozen

function openAudio() {
  audio?.close().catch(() => {});
  audio = new AudioContext();
  openedAt = clockMovedAt = performance.now();
  clock = 0;
  musicVoices = [];
  musicEnd = 0;
  fireVoice = null;
}

async function loadSounds() {
  // iPhone and iPad silence web audio when the ringer is off, unless the page
  // says it is playing media.
  if (navigator.audioSession) navigator.audioSession.type = "playback";
  openAudio();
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

function showTune() {
  document.getElementById("music").textContent = `music ${"AB"[tune]}`;
}

function switchMusic() {
  tune = 1 - tune;
  showTune();
  if (audio) startMusic();
}

// Keeps about a second of music scheduled, in pieces that join exactly.
function feedMusic() {
  if (audio.currentTime !== clock) {
    clock = audio.currentTime;
    clockMovedAt = performance.now();
  }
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

// Browsers only allow sound after a key press, tap or click. After switching
// apps, an iPhone can leave the sound frozen for good, sometimes while calling
// it "running", so a tap then opens it afresh. The tune carries on from where
// it was, because the game keeps its place.
function unlockSound() {
  if (!audio) {
    loadSounds();
    return;
  }
  const now = performance.now();
  const frozen = audio.state !== "running" || now - clockMovedAt > 500;
  if (!frozen) return;
  if (now - openedAt < 1000) {
    audio.resume().catch(() => {}); // still starting up
    return;
  }
  const rate = audio.sampleRate;
  openAudio();
  if (audio.sampleRate !== rate) startMusic(); // headphones came or went
}

// Turns a thumb or stick position into direction keys. Every street runs
// diagonally, 27 degrees off level, so diagonals get most of the circle. Edges
// move away from the current heading, so it does not flicker between two.
function directionKeys(dx, dy, heading) {
  const angle = Math.atan2(Math.abs(dy), Math.abs(dx)) * 180 / Math.PI;
  const level = heading === "level" ? 14 : 8, upright = heading === "upright" ? 62 : 68;
  heading = angle < level ? "level" : angle > upright ? "upright" : "street";
  let keys = 0;
  if (heading !== "upright") keys |= dx < 0 ? ArrowLeft : ArrowRight;
  if (heading !== "level") keys |= dy < 0 ? ArrowUp : ArrowDown;
  return { keys, heading };
}

// Game controllers have to be asked, not listened to. Buttons are numbered as on
// a standard controller, named here as on an Xbox one.
const BURN_BUTTONS = [0, 2, 5, 7]; // A, X, right shoulder, right trigger
const MUSIC_BUTTON = 3, START_BUTTON = 9; // Y, Start
let padHeading = null;
let padWasDown = new Set(); // buttons down at the last look

function readControllers() {
  let keys = 0, steering = false;
  const down = new Set();
  for (const pad of navigator.getGamepads?.() ?? []) {
    if (!pad?.connected) continue;
    pad.buttons.forEach((button, i) => { if (button.pressed) down.add(i); });
    const [x = 0, y = 0] = pad.axes;
    if (Math.hypot(x, y) > (padHeading ? 0.3 : 0.4)) {
      const steer = directionKeys(x, y, padHeading);
      padHeading = steer.heading;
      keys |= steer.keys;
      steering = true;
    }
  }
  if (!steering) padHeading = null;
  if (!steering) [ArrowUp, ArrowDown, ArrowLeft, ArrowRight].forEach((key, i) => { if (down.has(12 + i)) keys |= key; });
  if (keys) keys |= ASSIST;
  if (BURN_BUTTONS.some((i) => down.has(i))) keys |= KEYS.KeyA;

  const pressed = [...down].filter((i) => !padWasDown.has(i));
  padWasDown = down;
  if (pressed.includes(START_BUTTON)) tapped |= KEYS.Enter;
  if (pressed.includes(MUSIC_BUTTON)) switchMusic();
  // Some browsers only let a key, tap or click turn the sound on, not a controller.
  if (pressed.length) {
    if (!audio) unlockSound();
    else if (audio.state !== "running") audio.resume().catch(() => {});
  }
  return keys;
}

// Touch controls. A thumb anywhere on the left steers and anywhere on the right
// burns, so neither has to find its button.
function connectTouch() {
  const main = document.querySelector("main");
  const pad = document.getElementById("pad");
  const knob = document.getElementById("knob");
  const burn = document.getElementById("burn");
  const DIRECTIONS = ArrowUp | ArrowDown | ArrowLeft | ArrowRight;
  const DEAD = 8, REACH = 36; // pixels
  let thumb = null, centerX = 0, centerY = 0, heading = null;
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
    let keys = 0;
    if (distance < DEAD) {
      heading = null;
    } else {
      ({ keys, heading } = directionKeys(dx, dy, heading));
    }
    held = (held & ~DIRECTIONS) | ASSIST | keys;
    knob.style.transform = `translate(${dx}px, ${dy}px)`;
  }

  main.addEventListener("pointerdown", (event) => {
    if (event.pointerType === "mouse" && !event.target.closest("#controls")) return;
    if (event.target.closest("#bar")) return;
    if (event.clientX < innerWidth / 2) {
      if (thumb !== null) return;
      thumb = event.pointerId;
      const box = pad.getBoundingClientRect();
      const padX = box.left + box.width / 2, padY = box.top + box.height / 2;
      const onPad = Math.hypot(event.clientX - padX, event.clientY - padY) < box.width / 2;
      centerX = onPad ? padX : event.clientX;
      centerY = onPad ? padY : event.clientY;
      heading = null;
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
      held &= ~(DIRECTIONS | ASSIST);
      knob.style.transform = "";
    }
    if (burning.delete(event.pointerId) && !burning.size) {
      held &= ~KEYS.KeyA;
      burn.classList.remove("down");
    }
  };
  addEventListener("pointerup", release);
  addEventListener("pointercancel", release);

  // The buttons act when a finger lifts, and not at all if it swiped, since a
  // swipe there scrolls the page. Their touch clicks are cancelled below.
  const bar = document.getElementById("bar");
  const onPress = (id, action) => {
    const button = document.getElementById(id);
    button.addEventListener("pointerup", (event) => { if (event.pointerType !== "mouse") action(); });
    button.addEventListener("click", (event) => { event.preventDefault(); action(); });
  };
  onPress("start", () => { tapped |= KEYS.Enter; });
  onPress("music", switchMusic);
  // Scrolls without adding #about to the address.
  onPress("credits", () => document.getElementById("about").scrollIntoView({ behavior: "smooth" }));
  showTune();

  // Safari can zoom on a double tap whatever the page's styles say. Cancelling
  // the touch is what stops it.
  main.addEventListener("touchstart", (event) => {
    if (!bar.contains(event.target)) event.preventDefault();
  }, { passive: false });
  bar.addEventListener("touchend", (event) => {
    if (event.cancelable) event.preventDefault();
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
  let away = false; // another window has the keyboard, so controllers are not for us
  addEventListener("blur", () => { away = true; held = 0; game.set_paused(1); });
  addEventListener("focus", () => { away = false; game.set_paused(0); });
  addEventListener("gamepadconnected", () => {
    document.querySelector(".keys").textContent = "stick moves \u00b7 A burns \u00b7 Start starts/pauses \u00b7 Y changes music";
  });
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) {
      held = 0;
      game.set_paused(1);
      audio?.suspend();
    } else {
      audio?.resume().catch(() => {});
    }
  });

  // The original ran its logic at 100 steps a second.
  let last = performance.now();
  let owed = 0;
  function frame(now) {
    owed += Math.min(now - last, 250);
    last = now;
    const pad = away || document.hidden ? 0 : readControllers();
    for (; owed >= 10; owed -= 10) {
      const events = game.tick(held | pad | tapped);
      tapped = 0;
      // The original levels, 200 and 100 of 255, drown out the music. These sit under it.
      if (events & SIREN) play("siren", 0.17);
      if (events & SWITCH_MUSIC) switchMusic();
      if (events & FIRE) {
        fireVoice?.stop();
        fireVoice = play("fire", 0.1);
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
