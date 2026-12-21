"use strict";

// Icons are Segoe Fluent Icons glyphs, which Windows 11 ships.
const GENERAL = [
  {
    key: "autostart",
    icon: "\uE7E8",
    title: "general.autostart.title",
    text: "general.autostart.text",
  },
  {
    key: "exclusions_enabled",
    icon: "\uE7FC",
    title: "general.exclusions.title",
    text: "general.exclusions.text",
  },
  {
    key: "game_libraries",
    icon: "\uE8F1",
    title: "general.libraries.title",
    text: "general.libraries.text",
  },
  {
    key: "full_screen",
    icon: "\uE740",
    title: "general.fullScreen.title",
    text: "general.fullScreen.text",
  },
  {
    key: "remap_other_programs",
    icon: "\uE7F4",
    title: "general.otherPrograms.title",
    text: "general.otherPrograms.text",
  },
  {
    key: "updates_enabled",
    icon: "\uE895",
    title: "updates.title",
    text: "updates.text",
  },
  {
    key: "diagnostics",
    icon: "\uE9D9",
    title: "general.diagnostics.title",
    text: "general.diagnostics.text",
  },
];

// Stands for what Cmd+Space opens, which the state says.
const LAUNCHER = "launcher";

// From the most general group to the most specific; the page lays them out in this order.
// Each shortcut is [Mac keys separated by spaces, what Windows gets].
const GROUPS = [
  {
    key: "cmd_as_ctrl",
    icon: "\uE765",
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
    keys: [
      ["⌘ ←", "Home"],
      ["⌘ →", "End"],
      ["⌘ ↑", "Ctrl+Home"],
      ["⌘ ↓", "Ctrl+End"],
      ["⌥ ←", "Ctrl+←"],
      ["⌥ →", "Ctrl+→"],
      ["⌘ ⌫", "result.deleteToLineStart"],
      ["⌥ ⌫", "Ctrl+Backspace"],
    ],
  },
  {
    key: "apps_windows",
    icon: "\uE7C4",
    keys: [
      ["⌘ Q", "Alt+F4"],
      ["⌘ Tab", "Alt+Tab"],
      ["⌘ `", "result.nextWindow"],
      ["⌘ M", "result.minimize"],
      ["⌘ Space", LAUNCHER],
      ["⌘ [", "result.back"],
      ["⇧ ⌘ ]", "result.nextTab"],
    ],
  },
  {
    key: "language_switch",
    icon: "\uE774",
    keys: [
      ["⇪", "result.nextLanguage"],
      ["⌃ ⇪", "CapsLock"],
    ],
  },
  {
    key: "win_key_chord",
    icon: "\uE8A9",
    keys: [
      ["⌃ ⌘ R", "Win+R"],
      ["⌃ ⌘ V", "Win+V"],
      ["⌃ ⌘ E", "Win+E"],
      ["⌃ ⌘ ←", "Win+←"],
      ["⌃ ⌘", "result.start"],
    ],
  },
  {
    key: "system",
    icon: "\uE770",
    keys: [
      ["⇧ ⌘ 3", "Win+PrtScn"],
      ["⇧ ⌘ 4", "Win+Shift+S"],
      ["⌃ ⌘ Q", "result.lock"],
      ["⌃ ⌘ F", "F11"],
      ["⌃ ⌘ Space", "result.emoji"],
      ["⌥ ⌘ Esc", "result.taskManager"],
    ],
  },
  {
    key: "typography",
    icon: "\uE8D2",
    link: { id: "birman", href: "https://ilyabirman.net/typography-layout/" },
    keys: [["⌥ Key", "AltGr+Key"]],
  },
  {
    key: "finder_keys",
    icon: "\uEC50",
    keys: [
      ["⌘ ↓", "result.open"],
      ["⌘ ↑", "result.parentFolder"],
      ["⌘ ⌫", "result.recycleBin"],
      ["⌘ I", "result.properties"],
    ],
  },
  {
    key: "terminal_copy",
    icon: "\uE756",
    keys: [
      ["⌘ C", "Ctrl+Shift+C"],
      ["⌘ V", "Ctrl+Shift+V"],
    ],
  },
];

const DAEMON = {
  running: {
    label: "status.running",
    detail: "status.detail.running",
    action: "status.action.pause",
  },
  paused: {
    label: "status.paused",
    detail: "status.detail.paused",
    action: "status.action.resume",
  },
  excluded: {
    label: "status.excluded",
    detail: "status.detail.excluded",
    action: "status.action.pause",
  },
  off: { label: "status.off", detail: "status.detail.off", action: "status.action.start" },
  starting: {
    label: "status.starting",
    detail: "status.detail.starting",
    action: "status.action.start",
  },
};

// What a screen reader says for each Mac key and for the labels the chips abbreviate.
const SPOKEN = {
  "⌘": "spoken.cmd",
  "⌥": "spoken.option",
  "⌃": "spoken.ctrl",
  "⇧": "spoken.shift",
  "⇪": "spoken.capsLock",
  "⌫": "spoken.backspace",
  "←": "spoken.left",
  "→": "spoken.right",
  "↑": "spoken.up",
  "↓": "spoken.down",
  PrtScn: "spoken.printScreen",
  Space: "spoken.spacebar",
};

// The chips draw these keys. Windows fonts draw ⇧ and ⇪ faintly or as color emoji, and
// ClearType tints the thin vertical arrows yellow or blue at some positions.
const KEY_SHAPES = {
  "⇧": "M8 2.5l5.5 6h-3v5h-5v-5h-3z",
  "⇪": "M8 2l5.5 5.5h-3v3h-5v-3h-3zM5.5 12.5h5v1.5h-5z",
  "←": "M13 8H3M7 4L3 8l4 4",
  "→": "M3 8h10M9 4l4 4-4 4",
  "↑": "M8 13V3M4 7l4-4 4 4",
  "↓": "M8 3v10M4 9l4 4 4-4",
};

function conflictText({ kind, program }) {
  if (kind === "powertoys") return t("notice.powertoys");
  if (/^autohotkey/i.test(program)) return t("notice.autohotkey");
  return t("notice.autohotkeyScript", { program });
}

const SECTIONS = {
  general: "nav.general",
  shortcuts: "nav.shortcuts",
  apps: "nav.apps",
};
// sessionStorage keeps the chosen section across a reload of the page, not a new window.
const SECTION_KEY = "rekey.section";

const POLL_MS = 2000;
const FAST_POLL_MS = 500;
const START_WAIT_MS = 5000;

const $ = (id) => document.getElementById(id);
const page = document.querySelector(".page");
const switches = new Map();
let state = null;
/** Whether the welcome banner waits for the page to show, to take focus. */
let welcomePending = false;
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

// The UI language, its strings with English under them, and its number format. The host
// sends them in one piece before the page builds, so nothing shows in the wrong language.
let language = "en";
let messages = {};
let numbers = new Intl.NumberFormat("en");
let plurals = new Intl.PluralRules("en");

/**
 * The string for `key` with each `{name}` filled from `params`. A number comes out in the UI
 * language's digits, and a `count` picks the plural form the language's rules name.
 */
function t(key, params = {}) {
  let template = messages[key];
  if (template === undefined && typeof params.count === "number") {
    template = messages[`${key}_${plurals.select(params.count)}`] ?? messages[`${key}_other`];
  }
  template ??= key;
  return template.replace(/\{(\w+)\}/g, (match, name) => {
    const value = params[name];
    if (value === undefined) return match;
    return typeof value === "number" ? numbers.format(value) : String(value);
  });
}

/** A sentence whose `{name}` placeholders become the given nodes, such as a link or a chip. */
function sentenceWith(key, nodes) {
  return t(key)
    .split(/(\{\w+\})/)
    .filter(Boolean)
    .map((part) => nodes[part.slice(1, -1)] ?? part);
}

/** A key label in the UI language, where its keyboards print it differently. */
function keyLabel(name) {
  const key = `key.${name}`;
  return key in messages ? t(key) : name;
}

/** What Windows gets, such as `Ctrl+Shift+T` with the language's key names, or an action. */
function windowsText(windows) {
  if (windows.startsWith("result.")) return t(windows);
  return windows.split("+").map(keyLabel).join("+");
}

/** Spoken text for what Windows gets, such as "Win+Print Screen" or "Next window". */
function speakWindows(windows) {
  if (windows.startsWith("result.")) return t(windows);
  return windows
    .split("+")
    .map((part) => (SPOKEN[part] ? t(SPOKEN[part]) : keyLabel(part)))
    .join("+")
    .replace(/[←→↑↓]/g, (arrow) => t(SPOKEN[arrow]));
}

/** Spoken text for Mac keys separated by spaces, such as "Shift+Cmd+3". */
function speak(keys) {
  return keys
    .split(/\s+/)
    .map((part) => (SPOKEN[part] ? t(SPOKEN[part]) : keyLabel(part)))
    .join("+");
}

/** Fills the page's own markup: text, placeholders, and accessible names. */
function translateMarkup() {
  for (const node of document.querySelectorAll("[data-i18n]")) {
    node.textContent = t(node.dataset.i18n);
  }
  for (const node of document.querySelectorAll("[data-i18n-placeholder]")) {
    node.placeholder = t(node.dataset.i18nPlaceholder);
  }
  for (const node of document.querySelectorAll("[data-i18n-label]")) {
    node.setAttribute("aria-label", t(node.dataset.i18nLabel));
  }
  for (const node of document.querySelectorAll("[data-i18n-title]")) {
    node.title = t(node.dataset.i18nTitle);
  }
  $("legend").replaceChildren(
    ...sentenceWith("shortcuts.legend", {
      cmd: el("kbd", { "aria-hidden": "true", text: "⌘" }),
      option: el("kbd", { "aria-hidden": "true", text: "⌥" }),
    }),
  );
  $("welcome-tray").replaceChildren(
    ...sentenceWith("welcome.tray", {
      running: el("strong", { class: "strong", text: t("welcome.running") }),
    }),
  );
}

/** Loads the UI language's strings and sets the page's language and direction. */
async function loadLanguage() {
  const strings = await call("/api/i18n", {}, "GET");
  language = strings.code;
  messages = strings.messages;
  numbers = new Intl.NumberFormat(language);
  plurals = new Intl.PluralRules(language);
  document.documentElement.lang = language;
  document.documentElement.dir = strings.dir;
  document.title = t("page.title");
  translateMarkup();
  return strings;
}

/** Makes a link open through the host, by id, because the window only shows this page. */
function opensThroughHost(anchor, id) {
  anchor.addEventListener("click", (event) => {
    event.preventDefault();
    call("/api/open-link", { id }).catch((error) => toast(errorText(error)));
  });
  return anchor;
}

function hostLink(id, href, text) {
  return opensThroughHost(el("a", { href, class: "link", text }), id);
}

/** A row's description, with its link in place when it has one. */
function description(key, link) {
  if (!link) return [t(key)];
  return sentenceWith(key, { link: hostLink(link.id, link.href, t(`${key.slice(0, -5)}.link`)) });
}

function switchRow({ key, icon, title, text, link }, classes) {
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
      el("span", { class: "title" }, el("span", { id: `${id}-title`, text: t(title) })),
      el("span", { class: "secondary", id: `${id}-text` }, ...description(text, link)),
    ),
    el("span", { class: "switch" }, label, input),
  );
}

function chips(mac) {
  return mac
    .split(" ")
    .map((key) =>
      KEY_SHAPES[key]
        ? el("kbd", {}, svgIcon(KEY_SHAPES[key]))
        : el("kbd", { text: keyLabel(key) }),
    );
}

function shortcut([mac, windows]) {
  if (windows === LAUNCHER) return launcherRows(mac);
  const spoken = t("shortcuts.sends", { mac: speak(mac), windows: speakWindows(windows) });
  return el(
    "li",
    {},
    el("span", { class: "visually-hidden", text: spoken }),
    el("span", { class: "combo", "aria-hidden": "true" }, ...chips(mac)),
    el("span", { class: "arrow", "aria-hidden": "true", text: "→" }),
    el("span", { class: "sends", "aria-hidden": "true", text: windowsText(windows) }),
  );
}

// Key names for the virtual-key codes a launcher shortcut can use; letters, digits, and F
// keys are worked out.
const VK_NAMES = {
  8: "Backspace",
  9: "Tab",
  13: "Enter",
  27: "Esc",
  32: "Space",
  33: "PageUp",
  34: "PageDown",
  35: "End",
  36: "Home",
  37: "←",
  38: "↑",
  39: "→",
  40: "↓",
  44: "PrtScn",
  45: "Insert",
  46: "Delete",
  186: ";",
  187: "=",
  188: ",",
  189: "-",
  190: ".",
  191: "/",
  192: "`",
  219: "[",
  220: "\\",
  221: "]",
  222: "'",
};

function keyName(code) {
  if ((code >= 48 && code <= 57) || (code >= 65 && code <= 90)) return String.fromCharCode(code);
  if (code >= 96 && code <= 105) return `Num ${code - 96}`;
  if (code >= 112 && code <= 135) return `F${code - 111}`;
  return VK_NAMES[code] ?? t("launcher.keyCode", { code });
}

/** A shortcut such as `Ctrl+Alt+K`, in the order Windows and PowerToys show modifiers. */
function hotkeyText({ win, ctrl, alt, shift, code }) {
  const mods = [win && "Win", ctrl && "Ctrl", alt && "Alt", shift && "Shift"].filter(Boolean);
  return [...mods, keyName(code)].join("+");
}

const NO_HOTKEY = { win: false, ctrl: false, alt: false, shift: false, code: 0 };
// Keys that only modify, which the key box skips. Caps Lock switches the language.
const MODIFIER_CODES = new Set([16, 17, 18, 20, 91, 92, 93]);

function setLauncher(params) {
  change("/api/launcher", params).catch((error) => toast(errorText(error)));
}

function setCustom(changes) {
  setLauncher({ value: "custom", ...(state?.launcher.custom ?? NO_HOTKEY), ...changes });
}

/**
 * The Cmd+Space shortcut, whose result comes from the state, and below it the setting that
 * picks it. A captured key arrives already remapped by a running Rekey, so the box takes the
 * key alone and the modifiers come from toggle buttons.
 */
function launcherRows(mac) {
  const row = el(
    "li",
    {},
    el("span", { class: "visually-hidden", id: "launcher-spoken" }),
    el("span", { class: "combo", "aria-hidden": "true" }, ...chips(mac)),
    el("span", { class: "arrow", "aria-hidden": "true", text: "→" }),
    el("span", { class: "sends", "aria-hidden": "true", id: "launcher-target" }),
  );
  const choice = el("select", { id: "launcher-choice", "aria-label": t("launcher.label") });
  choice.append(
    ...["auto", "search", "powertoys", "custom"].map((value) =>
      el("option", { value, text: t(`launcher.${value}`) }),
    ),
  );
  choice.addEventListener("change", () =>
    choice.value === "custom" ? setCustom({}) : setLauncher({ value: choice.value }),
  );
  const modifiers = ["win", "ctrl", "alt", "shift"].map((name) => {
    const button = el("button", {
      type: "button",
      class: "modifier",
      "data-modifier": name,
      "aria-pressed": "false",
      text: keyLabel(name.charAt(0).toUpperCase() + name.slice(1)),
    });
    button.addEventListener("click", () =>
      setCustom({ [name]: button.getAttribute("aria-pressed") !== "true" }),
    );
    return button;
  });
  const key = el("input", {
    type: "text",
    id: "launcher-key",
    readonly: "",
    "aria-label": t("launcher.key"),
    placeholder: t("launcher.keyPrompt"),
  });
  key.addEventListener("keydown", (event) => {
    if (event.key === "Tab" || MODIFIER_CODES.has(event.keyCode)) return;
    event.preventDefault();
    setCustom({ code: event.keyCode });
  });
  const custom = el(
    "span",
    {
      class: "launcher-custom",
      id: "launcher-custom",
      role: "group",
      "aria-label": t("launcher.custom"),
    },
    el(
      "span",
      { class: "modifiers", role: "group", "aria-label": t("launcher.modifiers") },
      ...modifiers,
    ),
    el(
      "span",
      { class: "launcher-key" },
      el("span", { class: "plus", "aria-hidden": "true", text: "+" }),
      key,
    ),
  );
  const setting = el(
    "li",
    { class: "launcher" },
    el("span", { class: "select" }, choice),
    custom,
    el("span", { class: "secondary", id: "launcher-hint", text: t("launcher.incomplete") }),
  );
  return [row, setting];
}

const LAUNCHER_NAMES = {
  cmdpal: "launcher.commandPalette",
  run: "launcher.powerToysRun",
  search: "launcher.search",
};

function renderLauncher({ setting, custom, source, chord }, broken) {
  const target = source === "custom" ? hotkeyText(chord) : null;
  $("launcher-target").textContent = target ? windowsText(target) : t(LAUNCHER_NAMES[source]);
  $("launcher-spoken").textContent = t("shortcuts.sends", {
    mac: speak("⌘ Space"),
    windows: target ? speakWindows(target) : t(LAUNCHER_NAMES[source]),
  });
  const choice = $("launcher-choice");
  choice.value = setting;
  choice.disabled = broken;
  const hotkey = custom ?? NO_HOTKEY;
  $("launcher-custom").hidden = setting !== "custom";
  for (const button of document.querySelectorAll("[data-modifier]")) {
    button.setAttribute("aria-pressed", String(hotkey[button.dataset.modifier]));
    button.disabled = broken;
  }
  const key = $("launcher-key");
  key.value = hotkey.code ? windowsText(keyName(hotkey.code)) : "";
  key.disabled = broken;
  $("launcher-hint").hidden = setting !== "custom" || source === "custom";
}

// sessionStorage keeps the open shortcut lists across a reload, not a new window.
const OPEN_KEY = "rekey.openGroups";

function savedOpenGroups() {
  try {
    return new Set(JSON.parse(sessionStorage.getItem(OPEN_KEY) ?? "[]"));
  } catch {
    return new Set();
  }
}

function saveOpenGroups() {
  const open = GROUPS.filter((group) => $(`group-${group.key}`).classList.contains("open"));
  try {
    sessionStorage.setItem(OPEN_KEY, JSON.stringify(open.map((group) => group.key)));
  } catch {
    // Storage can be off; the lists then start closed after a reload.
  }
}

function setOpen(card, open) {
  const button = card.querySelector(".expander");
  card.classList.toggle("open", open);
  card.querySelector(".keys").hidden = !open;
  button.setAttribute("aria-expanded", String(open));
  button.title = t(open ? "shortcuts.hide" : "shortcuts.show");
}

/** The card beside this one in two columns, or null in one column or alone in its row. */
function partner(card) {
  const groups = $("groups");
  if (getComputedStyle(groups).gridTemplateColumns.split(" ").length < 2) return null;
  const cards = [...groups.children];
  return cards[cards.indexOf(card) ^ 1] ?? null;
}

/**
 * In two columns a row of cards opens and closes as one, so nothing moves sideways and the
 * lists line up. A row that was half open when the columns changed opens fully.
 */
function pairRows() {
  for (const card of $("groups").children) {
    const other = partner(card);
    const lists = [card, other].filter(Boolean).map((each) => each.querySelector(".keys").id);
    card.querySelector(".expander").setAttribute("aria-controls", lists.join(" "));
    if (other?.classList.contains("open")) setOpen(card, true);
  }
  saveOpenGroups();
}

/**
 * A shortcut group: its switch row and, behind a disclosure button outside the switch's
 * label, the list of shortcuts it covers.
 */
function groupCard(group, open) {
  const listId = `keys-${group.key}`;
  const title = t(`group.${group.key}.title`);
  const list = el(
    "ul",
    { class: "keys", id: listId, "aria-label": t("shortcuts.listName", { title }) },
    ...group.keys.flatMap(shortcut),
  );
  const button = el("button", {
    type: "button",
    class: "expander",
    "aria-controls": listId,
    "aria-label": t("shortcuts.toggle", { title, count: group.keys.length }),
  });
  const row = { ...group, title: `group.${group.key}.title`, text: `group.${group.key}.text` };
  const card = el(
    "div",
    { class: "card group", id: `group-${group.key}` },
    el("div", { class: "group-head" }, switchRow(row, "row"), button),
    list,
  );
  setOpen(card, open);
  button.addEventListener("click", () => {
    const opening = list.hidden;
    for (const each of [card, partner(card)]) if (each) setOpen(each, opening);
    saveOpenGroups();
  });
  return card;
}

/** The update status under the Updates switch, with Check for updates and Install. */
function updateCard() {
  const check = el("button", { type: "button", class: "button", id: "update-check" });
  check.textContent = t("updates.check");
  check.addEventListener("click", () =>
    change("/api/update/check").catch((error) => toast(errorText(error))),
  );
  const install = el("button", { type: "button", class: "button accent", id: "update-install" });
  install.hidden = true;
  install.addEventListener("click", () =>
    change("/api/update/install").catch((error) => toast(errorText(error))),
  );
  // A package manager's copy shows the command that updates it, ready to copy.
  const command = el("code", { id: "update-command-text" });
  const copy = el("button", { type: "button", class: "button", id: "update-copy" });
  copy.textContent = t("updates.copy");
  copy.addEventListener("click", () =>
    navigator.clipboard
      .writeText(command.textContent)
      .then(() => toast(t("updates.copied")))
      .catch(() => toast(t("updates.copyFailed"))),
  );
  const managed = el("span", { class: "update-command", id: "update-command" }, command, copy);
  managed.hidden = true;
  return el(
    "div",
    { class: "card row update", role: "group", "aria-labelledby": "update-title" },
    el("span", { class: "row-icon", "aria-hidden": "true", text: "\uE896" }),
    el(
      "span",
      { class: "row-text", role: "status" },
      el("span", { id: "update-title" }),
      el("span", { class: "secondary", id: "update-text" }),
      managed,
    ),
    el("span", { class: "update-actions" }, install, check),
  );
}

/** Each package manager's name, which no language translates. */
const MANAGERS = { chocolatey: "Chocolatey", scoop: "Scoop" };

function checkedAt(seconds) {
  const when = new Date(seconds * 1000);
  const today = new Date().toDateString() === when.toDateString();
  const time = when.toLocaleTimeString(language, { hour: "numeric", minute: "2-digit" });
  if (today) return t("updates.today", { time });
  return t("updates.onDate", { date: when.toLocaleDateString(language), time });
}

/** The Rust side's messages start lowercase, to fit inside a log line. */
function sentence(text) {
  const capital = text.charAt(0).toUpperCase() + text.slice(1);
  return /[.!?]$/.test(capital) ? capital : `${capital}.`;
}

/** The message for each `errorKind` the updater writes to update.json. */
const UPDATE_ERRORS = {
  network: "updates.error.network",
  "no-release": "updates.error.noRelease",
  status: "updates.error.status",
  invalid: "updates.error.invalid",
  "missing-asset": "updates.error.missingAsset",
  checksum: "updates.error.checksum",
  signature: "updates.error.signature",
  io: "updates.error.io",
  portable: "updates.error.portable",
  store: "updates.store",
  managed: "updates.error.managed",
  elevated: "updates.error.elevated",
  "install-failed": "updates.error.installFailed",
};

/** A failed check or install in the UI language, or in English for a kind this page lacks. */
function updateError(kind, error) {
  return Object.hasOwn(UPDATE_ERRORS, kind) ? t(UPDATE_ERRORS[kind]) : sentence(error);
}

function renderUpdate(
  { busy, available, portable, store, manager, lastCheck, error, errorKind },
  version,
) {
  $("switch-updates_enabled").closest(".card").hidden = store;
  $("update-title").closest(".card").hidden = store;
  if (store) return;
  let title;
  if (busy === "checking") title = t("updates.checking");
  else if (busy === "installing")
    title = available
      ? t("updates.downloading", { version: available })
      : t("updates.downloadingPlain");
  else if (available) title = t("updates.available", { version: available });
  else if (lastCheck !== null && error === null) title = t("updates.upToDate", { version });
  else title = t("updates.current", { version });
  let text;
  if (busy === "installing") text = t("updates.restart");
  else if (error !== null) text = updateError(errorKind, error);
  else if (available && manager)
    text = t(manager.quitFirst ? "updates.managedQuitFirst" : "updates.managed", {
      manager: MANAGERS[manager.name] ?? manager.name,
    });
  else if (available && portable) text = t("updates.releasePage");
  else if (available) text = t("updates.restart");
  else if (lastCheck !== null) text = t("updates.lastChecked", { when: checkedAt(lastCheck) });
  else text = t("updates.notChecked");
  $("update-title").textContent = title;
  $("update-text").textContent = text;
  $("update-check").disabled = busy !== null;
  const install = $("update-install");
  install.hidden = !available || manager !== null;
  install.disabled = busy !== null;
  install.textContent = t(portable ? "updates.download" : "updates.install");
  $("update-command").hidden = !(available && manager);
  $("update-command-text").textContent = manager?.command ?? "";
}

/** The Language setting, with the unreviewed-translation note for a machine translation. */
function languageCard({ setting, code, languages, reviewed }) {
  const select = el("select", {
    id: "language",
    "aria-labelledby": "language-title",
  });
  const system = el("option", { value: "system", text: t("general.language.system") });
  select.append(
    system,
    ...languages.map(({ code: value, name }) => el("option", { value, lang: value, text: name })),
  );
  if (!reviewed) select.setAttribute("aria-describedby", "language-note");
  select.value = setting;
  select.addEventListener("change", async () => {
    try {
      await call("/api/language", { value: select.value });
      location.reload();
    } catch (error) {
      select.value = setting;
      toast(errorText(error));
    }
  });
  const note = reviewed
    ? []
    : [
        el(
          "span",
          { class: "secondary unreviewed", id: "language-note" },
          t("general.language.unreviewed"),
          " ",
          hostLink("translations", TRANSLATIONS_URL, t("general.language.correct")),
        ),
      ];
  languageRow = el(
    "div",
    { class: "card row language" },
    el("span", { class: "row-icon", "aria-hidden": "true", text: "\uF2B7" }),
    el(
      "span",
      { class: "row-text" },
      el("span", { class: "title", id: "language-title", text: t("general.language.title") }),
      ...note,
    ),
    el("span", { class: "select" }, select),
  );
  languageRow.dataset.code = code;
}

let languageRow = null;
// Where people report a wrong translation.
const TRANSLATIONS_URL = "https://github.com/uvw/rekey/issues/new?title=Translation%20correction";

function build() {
  $("general").append(...GENERAL.map((item) => switchRow(item, "card row")));
  $("switch-updates_enabled").closest(".card").after(updateCard());
  if (languageRow) $("switch-diagnostics").closest(".card").before(languageRow);
  const open = savedOpenGroups();
  $("groups").append(...GROUPS.map((group) => groupCard(group, open.has(group.key))));
  // The column count changes with the pane's width.
  new ResizeObserver(pairRows).observe($("groups"));
}

async function call(path, params = {}, method = "POST") {
  const url = new URL(path, location.origin);
  for (const [name, value] of Object.entries(params)) url.searchParams.set(name, String(value));
  const response = await fetch(url, { method, cache: "no-store" });
  const body = await response.json();
  if (!response.ok) {
    const error = new Error(body.error ?? `The request failed (${response.status}).`);
    error.text = body.code ? { code: body.code, params: body.params } : null;
    error.status = response.status;
    throw error;
  }
  return body;
}

/** An error's sentence in the UI language: from its code when the host sent one. */
function errorText(error) {
  if (error.text) return t(error.text.code, error.text.params);
  if (error.status) return t("error.request", { status: error.status });
  return error.message;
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
      toast(errorText(error));
    } else {
      // Nothing to show yet, so show the error in place of the settings.
      page.removeAttribute("aria-busy");
      page.classList.add("failed");
      $("load-error").hidden = false;
      $("load-error-text").textContent = errorText(error);
    }
  }
}

function toggle(key, on) {
  const [path, params] =
    key === "autostart" ? ["/api/autostart", { on }] : ["/api/set", { key, on }];
  change(path, params).catch((error) => toast(errorText(error)));
}

/** Whether a switch is on and whether it can change, from the state. */
function switchState(key, next) {
  const broken = next.configError !== null;
  if (key === "autostart") {
    return { on: next.autostart === "on", disabled: false };
  }
  const followsExclusions = key === "game_libraries" || key === "full_screen";
  return {
    on: next.flags[key],
    disabled: broken || (followsExclusions && !next.flags.exclusions_enabled),
  };
}

function render(next) {
  state = next;
  page.removeAttribute("aria-busy");
  page.classList.remove("failed");
  $("load-error").hidden = true;
  // Focus makes a screen reader read the banner, named by both its paragraphs. The page
  // can take focus only once it's visible, and a live region shown at load wouldn't speak.
  if (welcomePending) {
    welcomePending = false;
    $("welcome").focus();
  }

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
  $("status-text").textContent = t(info.label);
  $("status-detail").textContent = t(info.detail);
  const pause = $("pause");
  pause.hidden = false;
  pause.textContent = t(info.action);
  pause.disabled = daemon === "starting";
  pause.classList.toggle("accent", daemon !== "running" && daemon !== "excluded");

  const broken = next.configError !== null;
  for (const [key, { input, label }] of switches) {
    const { on, disabled } = switchState(key, next);
    input.checked = on;
    input.disabled = disabled;
    label.textContent = t(on ? "switch.on" : "switch.off");
    $(`group-${key}`)?.classList.toggle("off", !on);
  }
  $("switch-autostart-text").textContent = autostartText(next);
  const conflicts = next.conflicts.map(conflictText);
  if (next.tracing) {
    conflicts.push(t("notice.tracing"));
  }
  if ($("conflict-list").textContent !== conflicts.join("")) {
    $("conflict-list").replaceChildren(...conflicts.map((text) => el("li", { text })));
  }
  $("conflicts").hidden = conflicts.length === 0;
  $("config-error").hidden = !broken;
  $("config-error-text").textContent = next.configError ?? "";
  $("excluded-name").disabled = broken;
  document.querySelector("#add-excluded button").disabled = broken;

  renderExcluded(next.excludedApps, broken);
  $("browse").disabled = broken || next.browsing;
  if (next.picked) {
    $("excluded-name").value = next.picked;
    $("add-excluded").requestSubmit();
  }
  const version = $("version");
  version.textContent = t("footer.version", { version: next.version });
  version.title = t("footer.release", { version: next.version });
  version.setAttribute("aria-label", version.title);
  renderUpdate(next.update, next.version);
  renderLauncher(next.launcher, broken);
}

function autostartText({ autostart, autostartPath }) {
  if (autostart === "disabled") return t("general.autostart.disabled");
  if (autostart === "other") return t("general.autostart.other", { path: autostartPath });
  return t("general.autostart.text");
}

function renderExcluded(apps, broken) {
  const list = $("excluded-list");
  $("excluded-empty").hidden = apps.length > 0;
  const shown = [...list.children].map((item) => item.dataset.name);
  if (shown.join("\n") === apps.join("\n")) {
    for (const button of list.querySelectorAll("button")) button.disabled = broken;
    return;
  }
  const focused = list.contains(document.activeElement)
    ? shown.indexOf(document.activeElement.closest("li").dataset.name)
    : -1;
  list.replaceChildren(
    ...apps.map((name) => {
      const remove = el(
        "button",
        {
          type: "button",
          class: "icon-button",
          "aria-label": t("apps.remove", { name }),
          title: t("apps.removeShort"),
        },
        svgIcon("M4 4l8 8M12 4l-8 8"),
      );
      remove.disabled = broken;
      remove.addEventListener("click", () => removeExcluded(name));
      const item = el("li", {}, el("span", { class: "name", text: name }), remove);
      item.dataset.name = name;
      return item;
    }),
  );
  // Removing the focused entry would drop focus to the page, so move it to its neighbor.
  if (focused >= 0) {
    const buttons = list.querySelectorAll("button");
    (buttons[Math.min(focused, buttons.length - 1)] ?? $("excluded-name")).focus();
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

function removeExcluded(name) {
  change("/api/exclusions/remove", { name }).catch((error) => toast(errorText(error)));
}

function showFieldError(message) {
  const input = $("excluded-name");
  $("excluded-error").textContent = message;
  if (message) input.setAttribute("aria-invalid", "true");
  else input.removeAttribute("aria-invalid");
}

async function addExcluded(event) {
  event.preventDefault();
  const input = $("excluded-name");
  const name = input.value.trim();
  if (!name) {
    showFieldError(t("apps.typeName"));
    input.focus();
    return;
  }
  try {
    await change("/api/exclusions/add", { name });
    input.value = "";
    showFieldError("");
  } catch (error) {
    showFieldError(errorText(error));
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
      if (state.daemon === "off") toast(t("status.didntStart"));
      render(state);
    } else {
      await change("/api/pause", { on: daemon !== "paused" });
    }
  } catch (error) {
    startingUntil = 0;
    toast(errorText(error));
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

function savedSection() {
  try {
    const name = sessionStorage.getItem(SECTION_KEY);
    return name in SECTIONS ? name : "general";
  } catch {
    return "general";
  }
}

const navItems = [...document.querySelectorAll(".nav-item")];

function showSection(name) {
  for (const item of navItems) {
    const current = item.dataset.section === name;
    if (current) item.setAttribute("aria-current", "page");
    else item.removeAttribute("aria-current");
    item.tabIndex = current ? 0 : -1;
  }
  for (const key of Object.keys(SECTIONS)) $(`section-${key}`).hidden = key !== name;
  $("section-title").textContent = t(SECTIONS[name]);
  document.querySelector(".content").scrollTop = 0;
  try {
    sessionStorage.setItem(SECTION_KEY, name);
  } catch {
    // Storage can be off; the section then resets on reload.
  }
}

/** Arrow keys, Home, and End move focus along the sections; Enter or Spacebar opens one. */
function navKey(event) {
  const index = navItems.indexOf(document.activeElement);
  if (index < 0) return;
  const last = navItems.length - 1;
  const step = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }[event.key];
  let next;
  if (step) next = (index + step + navItems.length) % navItems.length;
  else if (event.key === "Home") next = 0;
  else if (event.key === "End") next = last;
  else return;
  event.preventDefault();
  for (const [i, item] of navItems.entries()) item.tabIndex = i === next ? 0 : -1;
  navItems[next].focus();
}

/** The first start opens the window as `/?welcome`, which shows the banner on General. */
function showWelcome() {
  if (!new URLSearchParams(location.search).has("welcome")) return false;
  $("welcome").hidden = false;
  $("welcome-close").addEventListener("click", () => {
    $("welcome").hidden = true;
    $("section-title").focus();
  });
  return true;
}

async function start() {
  try {
    languageCard(await loadLanguage());
  } catch {
    // English markup stays, and the state's error shows in place of the settings.
  }
  build();
  welcomePending = showWelcome();
  showSection(welcomePending ? "general" : savedSection());
  refresh();
}

start();
for (const item of navItems) {
  item.addEventListener("click", () => showSection(item.dataset.section));
}
document.querySelector(".nav").addEventListener("keydown", navKey);
$("add-excluded").addEventListener("submit", addExcluded);
$("excluded-name").addEventListener("input", () => showFieldError(""));
$("pause").addEventListener("click", pauseOrStart);
$("browse").addEventListener("click", () =>
  change("/api/browse").catch((error) => toast(errorText(error))),
);
$("open-config").addEventListener("click", () =>
  change("/api/open-config").catch((error) => toast(errorText(error))),
);
for (const anchor of document.querySelectorAll("a[data-link]")) {
  opensThroughHost(anchor, anchor.dataset.link);
}
window.addEventListener("focus", refresh);
// A file the Open dialog picked and an update check's result show within half a second;
// everything else every two seconds.
let ticks = 0;
setInterval(() => {
  ticks += 1;
  const fast = state?.browsing || state?.update.busy;
  const due = fast || ticks % (POLL_MS / FAST_POLL_MS) === 0;
  if (due && document.visibilityState === "visible" && state) refresh();
}, FAST_POLL_MS);
