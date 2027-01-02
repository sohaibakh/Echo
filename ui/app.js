"use strict";

const $ = (s, root = document) => root.querySelector(s);
const $$ = (s, root = document) => [...root.querySelectorAll(s)];
const el = (tag, props, ...children) => {
  const e = Object.assign(document.createElement(tag), props);
  e.append(...children);
  return e;
};
const setText = (e, text) => { if (e.textContent !== text) e.textContent = text; }; // don't repeat announcements
const calm = matchMedia("(prefers-reduced-motion: reduce)");
/** To the app (`enum Page` in main.rs). */
const send = (cmd, args) => window.ipc?.postMessage(JSON.stringify({ cmd, ...args }));

for (const place of $$("[data-use]")) place.append(document.getElementById(place.dataset.use).content.cloneNode(true));
for (const wave of $$(".wave")) for (let i = 0; i < 9; i++) wave.append(el("i"));

let state = null;
let step = 0;
let capturing = null; // the keys pressed so far while choosing a hotkey
let capturingSwitch = false; // it is the second one, which changes the language
let mics = [];
let page = "home";
let entries = []; // saved dictations, newest first
let asking = null; // the deletion to confirm: { keep } or { all: true }

/* ---- pieces ---- */

/** Shows these keys, keeping the ones already there, so that only new ones pop in. */
function showKeys(place, names) {
  $$(":scope > :not(kbd)", place).forEach(e => e.remove());
  names.forEach((name, i) => {
    const here = place.children[i];
    if (here?.textContent === name) return;
    const key = [...place.children].slice(i).find(k => k.textContent === name) ?? el("kbd", { textContent: name });
    place.insertBefore(key, here ?? null);
  });
  while (place.children.length > names.length) place.lastChild.remove();
}

/** Slides a group's highlight to the chosen one. */
function highlight(group, chosen) {
  let thumb = $(":scope > .thumb", group);
  if (!chosen?.offsetWidth) return thumb?.remove(); // not on screen; placed afresh when it is
  const fresh = !thumb;
  if (fresh) group.append(thumb = el("span", { className: "thumb still" }));
  for (const [name, value] of [["--x", chosen.offsetLeft], ["--y", chosen.offsetTop], ["--w", chosen.offsetWidth], ["--h", chosen.offsetHeight]]) {
    thumb.style.setProperty(name, `${value}px`);
  }
  if (fresh) {
    thumb.offsetWidth; // put it there first, then let later changes slide
    thumb.classList.remove("still");
  }
}

/* ---- drawing the state ---- */

const talking = () => state.status === "recording" || state.status === "hands-free";

function render() {
  if (!state) return;
  const setup = !state.onboarded;
  $("#setup").hidden = !setup;
  $("#settings").hidden = setup || page !== "home";
  $("#history").hidden = setup || page !== "history";
  $(".tabs").hidden = setup;
  for (const b of $$(".tabs button")) b.value === page ? b.setAttribute("aria-current", "page") : b.removeAttribute("aria-current");
  $(".steps").hidden = !setup;
  $$(".step").forEach((s, i) => {
    s.className = `step ${i < step ? "before" : i > step ? "after" : "now"}`;
    s.inert = i !== step;
  });
  $$(".steps button").forEach((b, i) => i === step ? b.setAttribute("aria-current", "step") : b.removeAttribute("aria-current"));

  $(".status").className = `status ${state.status}`;
  setText($(".status span"), state.statusText);

  for (const box of $$(".hotkey")) {
    const keys = $(".keys", box);
    const switcher = box.classList.contains("switcher");
    const now = capturingSwitch === switcher ? capturing : null; // only one of the two listens
    const set = switcher ? state.switchKey : state.hotkey;
    box.classList.toggle("listening", !!now);
    if (now && !now.length) {
      if (!$(".prompt", keys)) keys.replaceChildren(el("span", { className: "prompt", textContent: "Press the keys you want, then let go" }));
    } else showKeys(keys, now ?? set);
    const note = switcher ? state.switchNote : state.note;
    setText($(".note", box), now ? "Press Esc to keep the old one." : note);
    setText($(".change", box), now ? "Cancel" : set.length ? "Change hotkey" : "Set a hotkey");
    if (switcher) {
      keys.hidden = !now && !set.length;
      $(".remove", box).hidden = !!now || !set.length;
    }
  }
  for (const keys of $$(".live-keys")) {
    showKeys(keys, state.hotkey);
    keys.classList.toggle("pressed", talking()); // the keys on screen go down with the real ones
  }
  showKeys($(".demo .keys"), state.hotkey);

  $$(".mics").forEach(renderMics);
  renderLangs();
  renderCycle();
  $(".autostart").checked = state.autostart;
  $$(".keep").forEach(renderKeep);
  renderEntries();
  $$(".bar").forEach(bar => highlight(bar, $("[aria-current]", bar)));
  checkMic();
  checkDemo();
}

const names = new Intl.DisplayNames(["en"], { type: "language" });
const languageName = code => code === "ur-Latn" ? "Roman Urdu" : names.of(code.replace("_", "-"));

function langButtons(place, onclick) {
  if (place.dataset.shows === state.langs.join()) return;
  place.dataset.shows = state.langs.join();
  place.replaceChildren(...state.langs.map(code => el("button", {
    type: "button", value: code, textContent: languageName(code), onclick: () => onclick(code),
  })));
}

/** The languages the second hotkey goes round: any number of them. */
function renderCycle() {
  const place = $(".cycle");
  langButtons(place, code => send("set_cycle", {
    cycle: state.langs.filter(l => state.cycle.includes(l) !== (l === code)),
  }));
  for (const b of $$("button", place)) b.setAttribute("aria-pressed", state.cycle.includes(b.value));
  const chosen = state.langs.filter(l => state.cycle.includes(l)).length;
  setText($(".cycle-note"), chosen < 2 ? "Pick two or more languages to switch between."
    : "Each press moves to the next one and shows its name.");
}

function renderLangs() {
  const place = $(".langs");
  langButtons(place, code => send("set_lang", { lang: code }));
  for (const b of $$("button", place)) b.setAttribute("aria-pressed", b.value === state.lang);
  highlight(place, $("[aria-pressed=true]", place));
}

/* ---- saved dictations ---- */

const KEEP_LABELS = { hour: "1 hour", day: "1 day", week: "1 week", month: "1 month", forever: "Never delete", off: "Don't save" };
const age = e => Date.now() / 1000 - e.at;
const keepSeconds = id => state.keeps.find(k => k.id === id).seconds; // null: without end
const texts = n => n === 1 ? "1 saved text" : `${n} saved texts`;
const dueWith = keep => keepSeconds(keep) === null ? 0 : entries.filter(e => age(e) >= keepSeconds(keep)).length;

function renderKeep(box) {
  const place = $(".keeps", box);
  if (!$("button", place)) {
    place.append(...state.keeps.map(({ id }) => el("button", { type: "button", value: id, textContent: KEEP_LABELS[id], onclick: () => {
      asking = id !== state.keep && dueWith(id) ? { keep: id } : null;
      if (!asking) send("set_keep", { keep: id });
      render();
    } })));
  }
  for (const b of $$("button", place)) b.setAttribute("aria-pressed", b.value === state.keep);
  highlight(place, $("[aria-pressed=true]", place));

  const due = asking?.all ? entries.length : asking ? dueWith(asking.keep) : 0;
  $(".confirm", box).hidden = !due;
  if (due) setText($(".confirm p", box), asking.all ? `Delete ${texts(due)}? This can't be undone.` : `"${KEEP_LABELS[asking.keep]}" deletes ${texts(due)} right now. This can't be undone.`);
}

function confirmed() {
  if (asking?.all) send("clear_history");
  else if (asking) send("set_keep", { keep: asking.keep });
  asking = null;
  render();
}

const clock = new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit" });
const date = new Intl.DateTimeFormat(undefined, { weekday: "short", day: "numeric", month: "short" });
function whenText(at) {
  const then = new Date(at * 1000);
  const today = new Date();
  const yesterday = new Date(today.getFullYear(), today.getMonth(), today.getDate() - 1);
  const day = [[today, "Today"], [yesterday, "Yesterday"]].find(([d]) => d.toDateString() === then.toDateString())?.[1] ?? date.format(then);
  return `${day}, ${clock.format(then)}`;
}
function leftText(e) {
  const limit = keepSeconds(state.keep);
  if (limit === null) return "";
  const minutes = Math.max(1, Math.ceil((limit - age(e)) / 60));
  const [n, unit] = minutes < 60 ? [minutes, "minute"] : minutes < 48 * 60 ? [Math.round(minutes / 60), "hour"] : [Math.round(minutes / 1440), "day"];
  return `Deleted in ${n} ${unit}${n === 1 ? "" : "s"}`;
}

const PAGE = 100;
let most = PAGE; // how many are on screen
function renderEntries() {
  if (!state || $("#history").hidden) return;
  const list = $(".entries");
  const old = new Map([...list.children].map(row => [+row.dataset.id, row]));
  const rows = entries.slice(0, most).map(e => {
    const row = old.get(e.id) ?? newEntry(e);
    setText($("time", row), whenText(e.at));
    setText($(".left", row), leftText(e));
    old.delete(e.id);
    return row;
  });
  old.forEach(row => row.remove());
  rows.forEach((row, i) => { if (list.children[i] !== row) list.insertBefore(row, list.children[i] ?? null); });
  $(".empty").hidden = entries.length > 0;
  setText($(".empty"), state.keep === "off" ? "Saving is off. What you dictate is only pasted, not kept." : "Nothing here yet. What you dictate will show up here.");
  $(".more").hidden = entries.length <= most;
  $(".clear").hidden = !entries.length;
}

function newEntry(e) {
  const row = document.getElementById("t-entry").content.firstElementChild.cloneNode(true);
  row.dataset.id = e.id;
  $(".said", row).textContent = e.text;
  $(".copy-text", row).onclick = ({ currentTarget: b }) => {
    send("copy_text", { id: e.id });
    b.textContent = "Copied";
    b.classList.add("copied");
    clearTimeout(b.timer);
    b.timer = setTimeout(() => { b.textContent = "Copy"; b.classList.remove("copied"); }, 1500);
  };
  $(".delete", row).onclick = () => send("delete_text", { id: e.id });
  return row;
}

function renderMics(place, group) {
  const usual = mics.find(m => m.default);
  const rows = [
    { mic: null, label: usual ? `Windows default (now ${usual.name})` : "Windows default" },
    ...mics.map(m => ({ mic: { id: m.id, name: m.name }, label: m.name })),
  ];
  if (state.mic && !mics.some(m => m.id === state.mic.id)) {
    rows.push({ mic: state.mic, label: mics.length ? `${state.mic.name} (not connected, using the Windows default)` : state.mic.name });
  }
  const signature = JSON.stringify(rows);
  if (place.dataset.shows !== signature) {
    const focused = place.contains(document.activeElement) ? document.activeElement.value : null;
    place.dataset.shows = signature;
    $$("label", place).forEach(l => l.remove());
    for (const { mic, label } of rows) {
      const input = el("input", { type: "radio", name: `mic${group}`, value: mic?.id ?? "", onchange: () => {
        highlight(place, input.parentElement); // at once, before the app answers
        send("set_mic", { mic });
      } });
      place.append(el("label", {}, input, el("span", { textContent: label })));
    }
    if (focused !== null) $$("input", place).find(i => i.value === focused)?.focus();
  }
  for (const i of $$("input", place)) i.checked = i.value === (state.mic?.id ?? "");
  highlight(place, $(":checked", place)?.parentElement);
}

/* ---- bars ---- */

/** Moves a wave's bars with the loudness (0 to 1) at time t, as the floating pill does. */
function drawWave(wave, level, t) {
  [...wave.children].forEach((bar, i) => {
    const bell = 1 - ((i - 4) / 6) ** 2;
    const wobble = .65 + .35 * Math.sin(t * (9 + 1.7 * i) + 2.4 * i);
    bar.style.transform = `scaleY(${.15 + .85 * level * bell * wobble})`;
  });
}

let heard = 0; // the last loudness the app reported
let demoTalks = false;
const shown = { mic: 0, demo: 0 };
let frame = 0;
let last = 0;
/** Runs only while there is something to move. */
function animateBars(now) {
  const dt = Math.min((now - last) / 1000, .05);
  last = now;
  const ease = (from, to) => from + (to - from) * (1 - Math.exp(-dt * (to > from ? 30 : 7))); // up fast, down slowly
  shown.mic = ease(shown.mic, heard);
  shown.demo = ease(shown.demo, demoTalks ? .8 : 0);
  $$(".meter .wave").forEach(w => drawWave(w, shown.mic, now / 1000));
  drawWave($(".demo .wave"), shown.demo, now / 1000);
  frame = listing || demo ? requestAnimationFrame(animateBars) : 0;
}
const startBars = () => {
  if (frame) return;
  last = performance.now();
  frame = requestAnimationFrame(animateBars);
};

/** The microphone is open for the level meter only while the meter is on screen and the window in use. */
let listing = 0; // timer
let inFront = true;
function checkMic() {
  const visible = inFront && !document.hidden && (state.onboarded ? page === "home" : step === 2);
  if (visible === !!listing) return;
  if (visible) {
    send("list_mics");
    listing = setInterval(() => send("list_mics"), 2000); // notices a microphone being plugged in
    startBars();
  } else {
    clearInterval(listing);
    listing = heard = 0;
    if (!inFront) $$(".meter-text").forEach(t => setText(t, "Paused while you use another app."));
  }
  send("monitor", { on: visible });
}

function showMonitor({ level, error }) {
  heard = level ?? 0;
  const text = error ?? (level === undefined ? "Opening the microphone. The first time can take up to half a minute." : "Listening to your microphone.");
  $$(".meter-text").forEach(t => setText(t, text));
}

/* ---- the demonstration on the first step ---- */

const SAYINGS = ["Running ten minutes late, start without me.", "Can you send me the report before Friday?", "Milk, eggs, bread, and something sweet."];
let demo = 0; // timer
let saying = 0;
function checkDemo() {
  const visible = !document.hidden && !state.onboarded && step === 0;
  if (visible === !!demo) return;
  clearTimeout(demo);
  demo = 0;
  demoTalks = false;
  if (visible) {
    demoScene(0);
    startBars();
  }
}
function demoScene(scene) {
  const bubble = $(".bubble");
  const scenes = [
    () => { // empty
      bubble.replaceChildren(...SAYINGS[saying++ % SAYINGS.length].split(" ").map((word, i) => {
        const span = el("span", { textContent: `${word} ` });
        span.style.setProperty("--i", i);
        return span;
      }));
      return 900;
    },
    () => { demoTalks = true; return 2100; }, // keys down, talking
    () => { demoTalks = false; return 350; }, // let go
    () => { bubble.classList.add("said"); return 3600; },
    () => { bubble.classList.remove("said"); return 400; },
  ];
  if (calm.matches) { // just the result
    scenes[0]();
    bubble.classList.add("said");
    demo = -1;
    return;
  }
  const wait = scenes[scene]();
  $(".demo .keys").classList.toggle("pressed", demoTalks);
  demo = setTimeout(demoScene, wait, (scene + 1) % scenes.length);
}

/* ---- what happens ---- */

let way = null; // how the recording going on was started
/** From the app (`App::send` in main.rs). */
window.receive = message => {
  switch (message.type) {
    case "state":
      state = message;
      if (talking()) way = state.status === "hands-free" ? "hands-free" : "hold";
      else if (state.status === "transcribing" && way) $$(`[data-way=${way}]`).forEach(e => e.classList.add("done"));
      else way = null;
      break;
    case "capture": capturing = message.keys; break;
    case "history": entries = message.entries.reverse(); break;
    case "mics": mics = message.mics; break;
    case "monitor": showMonitor(message); return;
  }
  render();
};

function setCapturing(on, switcher = false) {
  if (on === !!capturing && (!on || switcher === capturingSwitch)) return;
  capturing = on ? [] : null;
  if (on) capturingSwitch = switcher;
  send(on ? "start_capture" : "cancel_capture", on ? { switch: switcher } : {});
  render();
}

function go(to) {
  setCapturing(false);
  step = to;
  render();
  const current = $$(".step")[step];
  ($("textarea", current) ?? $(".next", current)).focus({ preventScroll: true });
}

$$(".next").forEach(b => b.onclick = () => go(step + 1));
$$(".back").forEach(b => b.onclick = () => go(step - 1));
$$(".steps button").forEach((b, i) => b.onclick = () => go(i));
$$(".change").forEach(b => b.onclick = () => {
  const switcher = b.closest(".hotkey").classList.contains("switcher");
  setCapturing(!(capturing && capturingSwitch === switcher), switcher);
});
$(".autostart").onchange = ({ target }) => send("set_autostart", { on: target.checked });
$(".remove").onclick = () => send("remove_switch_key");
$$(".tabs button").forEach(b => b.onclick = () => {
  setCapturing(false);
  page = b.value;
  asking = null;
  most = PAGE;
  render();
  scrollTo(0, 0);
});
$$(".confirm .yes").forEach(b => b.onclick = confirmed);
$$(".confirm .no").forEach(b => b.onclick = () => { asking = null; render(); });
$(".clear").onclick = () => {
  asking = { all: true };
  render();
  $("#history .confirm").scrollIntoView({ block: "center", behavior: calm.matches ? "auto" : "smooth" });
  $("#history .no").focus({ preventScroll: true });
};
$(".more").onclick = () => { most += PAGE; renderEntries(); };
setInterval(renderEntries, 20000); // the time left
$(".finish").onclick = () => send("finish_setup");
window.addEventListener("blur", () => {
  setCapturing(false);
  inFront = false;
  render();
});
for (const e of ["focus", "pointerdown"]) window.addEventListener(e, () => { if (!inFront) { inFront = true; render(); } });
window.addEventListener("resize", render);
document.addEventListener("visibilitychange", render);
document.fonts.ready.then(render); // the sizes change with the fonts

showMonitor({});
send("ready");
