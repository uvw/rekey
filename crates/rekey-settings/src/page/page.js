"use strict";

// Icons are Segoe Fluent Icons glyphs, which Windows 11 ships.
const GENERAL = [
  {
    key: "autostart",
    icon: "\uE7E8",
    title: "Start with Windows",
    text: "Open Rekey when you sign in.",
  },
  {
    key: "admin",
    icon: "\uE7EF",
    title: "Run as administrator",
    badge: "Experimental",
    text: "Shortcuts work in admin windows too. Windows asks for approval when you change this.",
  },
  {
    key: "games_enabled",
    icon: "\uE7FC",
    title: "Pause for games and listed apps",
    text: "Off keeps the shortcuts on in every game and app.",
  },
  {
    key: "pause_in_game_libraries",
    icon: "\uE8F1",
    title: "Pause in game libraries",
    text: "Steam, Epic, GOG, and Xbox games pause Rekey while they're full screen or borderless.",
  },
  {
    key: "pause_in_full_screen",
    icon: "\uE740",
    title: "Pause in any full-screen app",
    text: "Full-screen videos count too.",
  },
];

// Each shortcut is [Mac keys separated by spaces, what Windows gets].
const GROUPS = [
  {
    key: "cmd_as_ctrl",
    icon: "\uE765",
    title: "Cmd as Ctrl",
    text: "⌘ with any other key sends Ctrl with that key.",
    keys: [
      ["⌘ C", "Ctrl+C"],
      ["⌘ V", "Ctrl+V"],
      ["⌘ Z", "Ctrl+Z"],
      ["⇧ ⌘ T", "Ctrl+Shift+T"],
      ["⌘ Click", "Ctrl+click"],
    ],
  },
  {
    key: "text_navigation",
    icon: "\uE8E4",
    title: "Text navigation",
    text: "Move and delete by line with ⌘, by word with ⌥.",
    keys: [
      ["⌘ ←", "Home"],
      ["⌘ →", "End"],
      ["⌘ ↑", "Ctrl+Home"],
      ["⌘ ↓", "Ctrl+End"],
      ["⌥ ←", "Ctrl+←"],
      ["⌥ →", "Ctrl+→"],
      ["⌘ ⌫", "Delete to line start"],
      ["⌥ ⌫", "Ctrl+Backspace"],
    ],
  },
  {
    key: "apps_windows",
    icon: "\uE7C4",
    title: "Apps and windows",
    text: "Quit, switch apps and tabs, minimize, and search.",
    keys: [
      ["⌘ Q", "Alt+F4"],
      ["⌘ Tab", "Alt+Tab"],
      ["⌘ `", "Next window"],
      ["⌘ M", "Minimize"],
      ["⌘ Space", "Search"],
      ["⌘ [", "Back"],
      ["⇧ ⌘ ]", "Next tab"],
    ],
  },
  {
    key: "system",
    icon: "\uE770",
    title: "System",
    text: "Screenshots, lock, full screen, emoji, Task Manager, and dev tools.",
    keys: [
      ["⇧ ⌘ 3", "Win+PrtScn"],
      ["⇧ ⌘ 4", "Win+Shift+S"],
      ["⌃ ⌘ Q", "Lock"],
      ["⌃ ⌘ F", "F11"],
      ["⌃ ⌘ Space", "Emoji"],
      ["⌥ ⌘ Esc", "Task Manager"],
    ],
  },
  {
    key: "win_key_chord",
    icon: "\uE8A9",
    title: "Windows key",
    text: "Ctrl+⌘ with a key sends the Windows key with that key.",
    keys: [
      ["⌃ ⌘ R", "Win+R"],
      ["⌃ ⌘ V", "Win+V"],
      ["⌃ ⌘ E", "Win+E"],
      ["⌃ ⌘ ←", "Win+←"],
    ],
  },
  {
    key: "typography",
    icon: "\uE8D2",
    title: "Typography",
    text: "Left ⌥ types the Birman layout's characters, as right Alt does.",
    keys: [["⌥ Key", "AltGr+Key"]],
  },
  {
    key: "language_switch",
    icon: "\uE774",
    title: "Language switch",
    text: "CapsLock switches the input language.",
    keys: [
      ["⇪", "Next language"],
      ["⌃ ⇪", "CapsLock"],
    ],
  },
  {
    key: "finder_keys",
    icon: "\uEC50",
    title: "Finder keys in File Explorer",
    text: "Open, go up, delete, and get info as in Finder.",
    keys: [
      ["⌘ ↓", "Open"],
      ["⌘ ↑", "Parent folder"],
      ["⌘ ⌫", "Recycle Bin"],
      ["⌘ I", "Properties"],
    ],
  },
  {
    key: "terminal_copy",
    icon: "\uE756",
    title: "Copy in Terminal",
    text: "⌘C copies in Windows Terminal instead of stopping the command.",
    keys: [
      ["⌘ C", "Ctrl+Shift+C"],
      ["⌘ V", "Ctrl+Shift+V"],
    ],
  },
];

const DAEMON = {
  running: { label: "Running", detail: "Mac shortcuts are on.", action: "Pause" },
  paused: { label: "Paused", detail: "Shortcuts are off until you resume.", action: "Resume" },
  game: {
    label: "Paused for a game",
    detail: "Shortcuts come back when you leave the game.",
    action: "Pause",
  },
  off: { label: "Not running", detail: "Start Rekey to use the shortcuts.", action: "Start Rekey" },
  starting: { label: "Starting", detail: "Waiting for Rekey to start.", action: "Start Rekey" },
};

const SPOKEN = {
  "⌘": "Cmd",
  "⌥": "Option",
  "⌃": "Ctrl",
  "⇧": "Shift",
  "⇪": "CapsLock",
  "⌫": "Backspace",
  "←": "Left",
  "→": "Right",
  "↑": "Up",
  "↓": "Down",
};

// Windows fonts draw ⇧ and ⇪ faintly or as color emoji, so the chips draw them.
const KEY_SHAPES = {
  "⇧": "M8 2.5l5.5 6h-3v5h-5v-5h-3z",
  "⇪": "M8 2l5.5 5.5h-3v3h-5v-3h-3zM5.5 12.5h5v1.5h-5z",
};

function conflictText({ kind, program }) {
  if (kind === "powertoys") return "Turn off PowerToys Keyboard Manager so it doesn't fight Rekey.";
  if (/^autohotkey/i.test(program)) return "Quit AutoHotkey so it doesn't fight Rekey.";
  return `Quit ${program}, an AutoHotkey script, so it doesn't fight Rekey.`;
}

const POLL_MS = 2000;
const FAST_POLL_MS = 500;
const START_WAIT_MS = 5000;

const $ = (id) => document.getElementById(id);
const page = document.querySelector(".page");
const switches = new Map();
let state = null;
let writing = 0;
let startingUntil = 0;
let toastTimer = 0;

function el(tag, attributes = {}, ...children) {
  const node = document.createElement(tag);
  for (const [name, value] of Object.entries(attributes)) {
    if (name === "text") node.textContent = value;
    else node.setAttribute(name, value);
  }
  node.append(...children);
  return node;
}

function speak(text) {
  return text
    .split(/\s+/)
    .map((part) => SPOKEN[part] ?? part)
    .join("+")
    .replace(/[←→↑↓]/g, (arrow) => SPOKEN[arrow]);
}

function switchRow({ key, icon, title, badge, text }, classes) {
  const id = `switch-${key}`;
  const input = el("input", {
    type: "checkbox",
    role: "switch",
    id,
    "aria-labelledby": `${id}-title`,
    "aria-describedby": `${id}-text`,
  });
  const label = el("span", { class: "switch-label", "aria-hidden": "true" });
  input.addEventListener("change", () => toggle(key, input.checked));
  switches.set(key, { input, label });
  return el(
    "label",
    { class: classes, for: id },
    el("span", { class: "row-icon", "aria-hidden": "true", text: icon }),
    el(
      "span",
      { class: "row-text" },
      el(
        "span",
        { class: "title" },
        el("span", { id: `${id}-title`, text: title }),
        ...(badge ? [el("span", { class: "badge", text: badge })] : []),
      ),
      el("span", { class: "secondary", id: `${id}-text`, text }),
    ),
    el("span", { class: "switch" }, label, input),
  );
}

function shortcut([mac, windows]) {
  const keys = mac
    .split(" ")
    .map((key) =>
      KEY_SHAPES[key] ? el("kbd", {}, svgIcon(KEY_SHAPES[key])) : el("kbd", { text: key }),
    );
  return el(
    "li",
    {},
    el("span", { class: "visually-hidden", text: `${speak(mac)} sends ${speak(windows)}` }),
    el("span", { class: "combo", "aria-hidden": "true" }, ...keys),
    el("span", { class: "arrow", "aria-hidden": "true", text: "→" }),
    el("span", { class: "sends", "aria-hidden": "true", text: windows }),
  );
}

function build() {
  $("general").append(...GENERAL.map((item) => switchRow(item, "card row")));
  $("groups").append(
    ...GROUPS.map((group) =>
      el(
        "div",
        { class: "card group", id: `group-${group.key}` },
        switchRow(group, "row"),
        el(
          "ul",
          { class: "keys", "aria-label": `${group.title} shortcuts` },
          ...group.keys.map(shortcut),
        ),
      ),
    ),
  );
}

async function call(path, params = {}, method = "POST") {
  const url = new URL(path, location.origin);
  for (const [name, value] of Object.entries(params)) url.searchParams.set(name, String(value));
  const response = await fetch(url, { method, cache: "no-store" });
  const body = await response.json();
  if (!response.ok) throw new Error(body.error ?? `The request failed (${response.status}).`);
  return body;
}

/** Sends a change and draws the state it returns. Throws so a caller can show the error. */
async function change(path, params) {
  writing += 1;
  try {
    const next = await call(path, params);
    writing -= 1;
    render(next);
  } catch (error) {
    writing -= 1;
    if (state) render(state);
    throw error;
  }
}

async function refresh() {
  if (writing > 0) return;
  try {
    const next = await call("/api/state", {}, "GET");
    if (writing === 0) render(next);
  } catch (error) {
    if (state) {
      toast(error.message);
    } else {
      // Nothing to show yet, so show the error in place of the settings.
      page.removeAttribute("aria-busy");
      page.classList.add("failed");
      $("load-error").hidden = false;
      $("load-error-text").textContent = error.message;
    }
  }
}

function toggle(key, on) {
  const [path, params] =
    key === "autostart"
      ? ["/api/autostart", { on }]
      : key === "admin"
        ? ["/api/admin", { on }]
        : ["/api/set", { key, on }];
  change(path, params).catch((error) => toast(error.message));
}

/** Whether a switch is on and whether it can change, from the state. */
function switchState(key, next) {
  const broken = next.configError !== null;
  const { admin } = next;
  if (key === "admin") {
    // While Windows asks for approval, the switch keeps the position the user gave it.
    const on = admin.pending ? switches.get(key).input.checked : admin.on;
    return { on, disabled: admin.pending };
  }
  if (key === "autostart") {
    return admin.on
      ? { on: true, disabled: true }
      : { on: next.autostart === "on", disabled: false };
  }
  const followsGames = key === "pause_in_game_libraries" || key === "pause_in_full_screen";
  return { on: next.flags[key], disabled: broken || (followsGames && !next.flags.games_enabled) };
}

function render(next) {
  state = next;
  page.removeAttribute("aria-busy");
  page.classList.remove("failed");
  $("load-error").hidden = true;

  const root = document.documentElement.style;
  if (next.accent) {
    root.setProperty("--system-accent-light", next.accent.light);
    root.setProperty("--system-accent-dark", next.accent.dark);
  }

  let daemon = next.daemon;
  if (daemon === "off" && Date.now() < startingUntil) daemon = "starting";
  else if (daemon !== "off") startingUntil = 0;
  const info = DAEMON[daemon] ?? DAEMON.off;
  page.dataset.daemon = daemon;
  $("status-text").textContent = info.label;
  $("status-detail").textContent =
    daemon === "running" && next.elevated
      ? "Mac shortcuts are on, in admin windows too."
      : info.detail;
  const pause = $("pause");
  pause.hidden = false;
  pause.textContent = info.action;
  pause.disabled = daemon === "starting";
  pause.classList.toggle("accent", daemon !== "running" && daemon !== "game");

  const broken = next.configError !== null;
  for (const [key, { input, label }] of switches) {
    const { on, disabled } = switchState(key, next);
    input.checked = on;
    input.disabled = disabled;
    label.textContent = on ? "On" : "Off";
    $(`group-${key}`)?.classList.toggle("off", !on);
  }
  $("switch-autostart-text").textContent = autostartText(next);
  const adminText = $("switch-admin-text");
  adminText.textContent = next.admin.pending
    ? "Waiting for your approval in the Windows prompt."
    : (next.admin.error ?? GENERAL.find((item) => item.key === "admin").text);
  adminText.classList.toggle("warning", !next.admin.pending && next.admin.error !== null);
  const conflicts = next.conflicts.map(conflictText);
  if (next.tracing) {
    conflicts.push(
      "Key tracing is on, so Rekey logs every key you press. Start Rekey without REKEY_TRACE to stop it.",
    );
  }
  if ($("conflict-list").textContent !== conflicts.join("")) {
    $("conflict-list").replaceChildren(...conflicts.map((text) => el("li", { text })));
  }
  $("conflicts").hidden = conflicts.length === 0;
  $("config-error").hidden = !broken;
  $("config-error-text").textContent = next.configError ?? "";
  $("game-name").disabled = broken;
  document.querySelector("#add-game button").disabled = broken;

  renderGames(next.games, broken);
  $("browse").disabled = broken || next.browsing;
  if (next.picked) {
    $("game-name").value = next.picked;
    $("add-game").requestSubmit();
  }
  $("version").textContent = `Version ${next.version}`;
}

function autostartText({ autostart, autostartPath, admin }) {
  if (admin.on) return "Rekey starts as administrator when you sign in.";
  if (autostart === "disabled") {
    return "Turned off in Task Manager's Startup apps. Switch on to start with Windows again.";
  }
  if (autostart === "other") {
    return `Points at another copy: ${autostartPath}. Switch on to start this one.`;
  }
  return GENERAL[0].text;
}

function renderGames(games, broken) {
  const list = $("game-list");
  $("games-empty").hidden = games.length > 0;
  const shown = [...list.children].map((item) => item.dataset.name);
  if (shown.join("\n") === games.join("\n")) {
    for (const button of list.querySelectorAll("button")) button.disabled = broken;
    return;
  }
  const focused = list.contains(document.activeElement)
    ? shown.indexOf(document.activeElement.closest("li").dataset.name)
    : -1;
  list.replaceChildren(
    ...games.map((name) => {
      const remove = el(
        "button",
        { type: "button", class: "icon-button", "aria-label": `Remove ${name}`, title: "Remove" },
        svgIcon("M4 4l8 8M12 4l-8 8"),
      );
      remove.disabled = broken;
      remove.addEventListener("click", () => removeGame(name));
      const item = el("li", {}, el("span", { class: "name", text: name }), remove);
      item.dataset.name = name;
      return item;
    }),
  );
  // Removing the focused game would drop focus to the page, so move it to its neighbor.
  if (focused >= 0) {
    const buttons = list.querySelectorAll("button");
    (buttons[Math.min(focused, buttons.length - 1)] ?? $("game-name")).focus();
  }
}

function svgIcon(shape) {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("viewBox", "0 0 16 16");
  svg.setAttribute("aria-hidden", "true");
  const path = document.createElementNS("http://www.w3.org/2000/svg", "path");
  path.setAttribute("d", shape);
  svg.append(path);
  return svg;
}

function removeGame(name) {
  change("/api/games/remove", { name }).catch((error) => toast(error.message));
}

function showFieldError(message) {
  const input = $("game-name");
  $("game-error").textContent = message;
  if (message) input.setAttribute("aria-invalid", "true");
  else input.removeAttribute("aria-invalid");
}

async function addGame(event) {
  event.preventDefault();
  const input = $("game-name");
  const name = input.value.trim();
  if (!name) {
    showFieldError("Type an app's file name, full path, or folder, such as cs2.exe.");
    input.focus();
    return;
  }
  try {
    await change("/api/games/add", { name });
    input.value = "";
    showFieldError("");
  } catch (error) {
    showFieldError(error.message);
  }
  input.focus();
}

async function pauseOrStart() {
  const daemon = state?.daemon;
  try {
    if (daemon === "off") {
      startingUntil = Date.now() + START_WAIT_MS;
      await change("/api/start");
      for (let waited = 0; waited < START_WAIT_MS && state.daemon === "off"; waited += 250) {
        await new Promise((resolve) => setTimeout(resolve, 250));
        await refresh();
      }
      startingUntil = 0;
      if (state.daemon === "off") toast("Rekey didn't start.");
      render(state);
    } else {
      await change("/api/pause", { on: daemon !== "paused" });
    }
  } catch (error) {
    startingUntil = 0;
    toast(error.message);
  }
}

function toast(message) {
  const box = $("toast");
  box.textContent = message;
  box.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => {
    box.hidden = true;
  }, 5000);
}

build();
$("add-game").addEventListener("submit", addGame);
$("game-name").addEventListener("input", () => showFieldError(""));
$("pause").addEventListener("click", pauseOrStart);
$("browse").addEventListener("click", () =>
  change("/api/browse").catch((error) => toast(error.message)),
);
$("open-config").addEventListener("click", () =>
  change("/api/open-config").catch((error) => toast(error.message)),
);
window.addEventListener("focus", refresh);
// A UAC prompt's answer and a file the Open dialog picked show within half a second;
// everything else every two seconds.
let ticks = 0;
setInterval(() => {
  ticks += 1;
  const due = state?.admin.pending || state?.browsing || ticks % (POLL_MS / FAST_POLL_MS) === 0;
  if (due && document.visibilityState === "visible") refresh();
}, FAST_POLL_MS);
refresh();
