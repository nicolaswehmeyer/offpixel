"use strict";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);

/** How far the discs have moved together after each step, 0 to 1, and what is going on. */
const STEPS = {
  Download: [0.1, "Downloading packages"],
  Open: [0.25, "Opening the TV"],
  Restart: [0.45, "Waiting for the TV to restart"],
  Secure: [0.6, "Securing access"],
  Copy: [0.75, "Copying Oxolight"],
  Start: [0.9, "Starting Oxolight"],
};

const SUPPORT = {
  Tested: "Tested with this generation",
  Expected: "Should work, not confirmed yet",
  MaybeClosed: "Updates since October 2026 may block this",
  TooOld: "Too old, needs webOS 5 or newer",
};

const ACCESS = {
  Stock: ["As shipped", "Will be opened first"],
  Fresh: ["Open", "Will be secured"],
  Ready: ["Open to this Mac", ""],
  Locked: ["Open, but not to this Mac", ""],
};

const SEARCH_ROUNDS = 10;

let version = "";
let tv = null;
let found = [];

// ---- what the window shows -------------------------------------------------------------------------

function show(state, headline, message = "", label = "") {
  document.body.dataset.state = state;
  document.body.style.removeProperty("--apart");
  $("headline").textContent = headline;
  $("message").textContent = message;
  $("patch-label").textContent = label;
  $("patch").disabled = state !== "ready";
  $("actions").replaceChildren();
  $("choose").hidden = state === "working" || state === "searching";
}

function offer(text, act) {
  const button = document.createElement("button");
  button.className = "link";
  button.textContent = text;
  button.onclick = act;
  $("actions").append(button);
}

function facts() {
  const [access, note] = tv ? ACCESS[tv.access] : ["", ""];
  $("choose").textContent = tv ? "Choose another" : "Enter an address";
  $("fact-tv").textContent = tv ? tv.model ?? tv.ip : "\u00a0";
  $("fact-system").textContent = tv ? `webOS ${tv.version}` : "\u00a0";
  $("fact-support").textContent = tv ? SUPPORT[tv.support] : "";
  $("fact-access").textContent = access || "\u00a0";
  $("fact-access-note").textContent = tv?.installed ? `Oxolight ${tv.installed} is installed` : note;
}

function log(line) {
  $("log").textContent += line + "\n";
  $("log").scrollTop = $("log").scrollHeight;
}

// ---- finding the TV --------------------------------------------------------------------------------

async function search() {
  tv = null;
  facts();
  show("searching", "Looking for your TV", "It has to be on, and in the same network as this Mac.");
  // On the first start macOS asks whether the app may use the local network. Until the user has answered,
  // nothing can be found, so keep looking for a while.
  for (let round = 0; round < SEARCH_ROUNDS; round++) {
    found = await invoke("find_tvs").catch((e) => (log(e), []));
    if (found.length > 0) break;
    if (round === 0) $("message").textContent = "If macOS asks, allow Oxolight to use the local network. The TV has to be on.";
  }
  for (const t of found) log(`found ${t.ip}, webOS ${t.version}`);
  if (found.length === 0) {
    show("none", "No LG TV found", "Is it on, and in the same network? In System Settings, Privacy & Security, Local Network, Oxolight has to be allowed.");
    offer("Search again", search);
  } else if (found.length === 1) {
    await use(found[0].ip);
  } else {
    show("none", "More than one TV", "Choose the one to set up.");
    choose();
  }
}

async function use(ip) {
  show("searching", "Looking at your TV");
  try {
    tv = await invoke("look_at", { ip });
  } catch (e) {
    tv = null;
    facts();
    show("none", "This TV does not answer", String(e));
    offer("Search again", search);
    return;
  }
  log(`${tv.ip}: webOS ${tv.version}, ${tv.access}, ${tv.support}`);
  facts();
  ready();
}

function ready() {
  if (tv.support === "TooOld") {
    show("none", "This TV is too old", `It runs webOS ${tv.version}. Oxolight needs webOS 5 or newer.`);
  } else if (tv.access === "Locked") {
    show("none", "This TV does not let this Mac in", "It is rooted already. Open the Homebrew Channel on the TV, switch telnet on in its settings, restart the TV and search again.");
    offer("Search again", search);
  } else if (tv.outdated) {
    show("ready", `Version ${version} is ready for your TV`, `It has ${tv.installed}. Takes a few seconds, the TV stays on.`, "Update");
    offer("Remove from TV", remove);
  } else if (tv.installed) {
    show("done", "Your TV is up to date", `Oxolight ${tv.installed} is on it.`);
    offer("Startup logo", () => $("logo-file").click());
    offer("Install again", askConsent);
    offer("Remove from TV", remove);
  } else {
    show("ready", "Ready", "Replaces LG's home screen. You can go back at any time.", "Patch");
  }
}

function choose() {
  $("tvs").replaceChildren(...found.map((t) => {
    const li = document.createElement("li");
    const button = document.createElement("button");
    const version = document.createElement("span");
    version.textContent = `webOS ${t.version}`;
    button.append(t.ip, version);
    button.type = "button";
    button.onclick = () => { $("chooser").close(); use(t.ip); };
    li.append(button);
    return li;
  }));
  $("address").value = "";
  $("use").disabled = true;
  $("chooser").showModal();
}

$("address").oninput = () => {
  const parts = $("address").value.trim().split(".");
  $("use").disabled = !(parts.length === 4 && parts.every((p) => /^\d{1,3}$/.test(p) && +p < 256));
};
$("chooser").onclose = () => {
  const answer = $("chooser").returnValue;
  $("chooser").returnValue = "";
  if (answer === "use") use($("address").value.trim());
  if (answer === "search") search();
};
$("choose").onclick = choose;

// ---- patching --------------------------------------------------------------------------------------

async function askConsent() {
  const stock = tv.access === "Stock";
  const packages = await invoke("needed_packages", { stock });
  $("consent-title").textContent = tv.installed ? `Oxolight ${version}` : "Before you start";
  $("consent-text").textContent = stock
    ? "Oxolight needs full access to the TV (root). This Mac opens it through a known gap in LG's software, over your own network. LG's system files stay as they are, and nothing about you or your TV is sent anywhere."
    : tv.installed
      ? "The new version is copied over and starts right away. Your settings stay."
      : "Your TV is open already. Oxolight is copied over, then the TV restarts. LG's system files stay as they are.";
  $("agree-row").hidden = !stock;
  $("own").checked = $("agree").checked = false;
  $("right").replaceChildren(stock ? packageList(packages) : changeList());
  updateGo();
  $("consent").returnValue = "";
  $("consent").showModal();
}

function list(entries) {
  const ol = document.createElement("ol");
  for (const [title, text, page] of entries) {
    const li = document.createElement("li");
    const name = document.createElement("b");
    const purpose = document.createElement("p");
    name.textContent = title;
    purpose.textContent = text;
    li.append(name, purpose);
    if (page) {
      const link = document.createElement("button");
      link.type = "button";
      link.className = "link";
      link.dataset.page = page;
      link.textContent = page.replace("https://github.com/", "");
      li.append(link);
    }
    ol.append(li);
  }
  return ol;
}

const packageList = (packages) => list(packages.map((p) =>
  [`${p.name} ${p.version}`, `${p.purpose}. By ${p.author}, ${p.licence}.`, p.home]));

const changeList = () => list([
  ["New home screen", "Starts with the TV and on the Home key."],
  ["Your apps stay", "Netflix, YouTube and the others are not touched. Neither are your logins."],
  ["The way back", "Remove from TV brings LG's home screen back."],
]);

function updateGo() {
  $("go").disabled = !$("own").checked || (!$("agree-row").hidden && !$("agree").checked);
}
$("own").onchange = $("agree").onchange = updateGo;
$("patch").onclick = askConsent;

$("consent").onclose = async () => {
  if ($("consent").returnValue !== "go") return;
  await work("patch", { ip: tv.ip, blockUpdates: $("block").checked, agreed: $("agree").checked });
};

async function work(command, args) {
  show("working", "Starting");
  document.body.style.setProperty("--apart", "216px");
  try {
    await invoke(command, args);
    show("done", "Your TV runs Oxolight", "Press Home on the remote whenever you want to get back to it.");
    tv = await invoke("look_at", { ip: tv.ip }).catch(() => tv);
    facts();
  } catch (e) {
    log(`failed: ${e}`);
    show("failed", "That did not work", String(e));
    offer("Try again", () => use(tv.ip));
    offer("Show details", () => details(true));
  }
}

async function remove() {
  show("working", "Removing Oxolight", "The TV restarts afterwards.");
  try {
    await invoke("remove", { ip: tv.ip });
    show("none", "Oxolight is removed", "The TV restarts with LG's software. The Home key opens LG's home screen.");
    offer("Search again", search);
  } catch (e) {
    show("failed", "That did not work", String(e));
    offer("Try again", () => use(tv.ip));
  }
}

listen("progress", ({ payload: { kind, text } }) => {
  if (kind === "log") return log(text);
  if (kind === "ask") {
    $("message").textContent = text;
    return;
  }
  const [far, headline] = STEPS[text];
  log(`== ${headline}`);
  $("headline").textContent = headline;
  $("message").textContent = "";
  document.body.style.setProperty("--apart", `${216 - 108 * far}px`);
});

// ---- the rest --------------------------------------------------------------------------------------

function details(open) {
  $("details").hidden = !open;
  $("details-toggle").textContent = open ? "Close details" : "Details";
  $("details-toggle").setAttribute("aria-expanded", open);
}
$("details-toggle").onclick = () => details($("details").hidden);

$("logo-file").onchange = async () => {
  const [file] = $("logo-file").files;
  $("logo-file").value = "";
  if (!file) return;
  const png = Array.from(new Uint8Array(await file.arrayBuffer()));
  try {
    await invoke("startup_logo", { ip: tv.ip, png });
    $("message").textContent = "The TV shows your picture the next time it starts.";
  } catch (e) {
    $("message").textContent = String(e);
  }
};

// ---- updates ---------------------------------------------------------------------------------------

async function lookForUpdate() {
  version = await invoke("app_version");
  const newer = await invoke("newer_version").catch((e) => (log(`update check: ${e}`), null));
  if (!newer) return;
  log(`version ${newer} is out, this is ${version}`);
  $("update").textContent = `Get version ${newer}`;
  $("update").hidden = false;
  $("update").onclick = async () => {
    show("working", `Getting version ${newer}`, "Oxolight starts again by itself. Then it can update your TV.");
    $("update").hidden = true;
    try {
      await invoke("update_app", { version: newer });
    } catch (e) {
      show("failed", "The update did not work", String(e));
      $("update").hidden = false;
      offer("Download it yourself", () => invoke("open_page", { url: "https://github.com/nicolaswehmeyer/oxolight/releases/latest" }));
      offer("Continue without", () => (tv ? use(tv.ip) : search()));
    }
  };
}

document.addEventListener("click", (e) => {
  const page = e.target.dataset?.page;
  if (page) invoke("open_page", { url: page });
});

lookForUpdate().finally(() => {});
search();
