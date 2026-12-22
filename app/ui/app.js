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
  Copy: [0.75, "Copying Offpixel"],
  Start: [0.9, "Starting Offpixel"],
};

const SUPPORT = {
  Tested: "Tested with this generation",
  Expected: "Should work, not confirmed yet",
  MaybeClosed: "Depends on the firmware, worth a try",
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
  $("fact-access-note").textContent = tv?.installed ? `Offpixel ${tv.installed} is installed` : note;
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
    if (round === 0) $("message").textContent = "If macOS asks, allow Offpixel to use the local network. The TV has to be on.";
  }
  for (const t of found) log(`found ${t.ip}, webOS ${t.version}`);
  if (found.length === 0) {
    show("none", "No LG TV found", "Is it on, and in the same network? In System Settings, Privacy & Security, Local Network, Offpixel has to be allowed.");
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
  log(`${tv.model ?? "LG TV"}, ${tv.ip}: webOS ${tv.version}, ${tv.access}, ${tv.support}`);
  facts();
  ready();
}

function ready() {
  if (tv.support === "TooOld") {
    show("none", "This TV is too old", `It runs webOS ${tv.version}. Offpixel needs webOS 5 or newer.`);
  } else if (tv.access === "Locked") {
    show("none", "This TV does not let this Mac in", "It is rooted already. Open the Homebrew Channel on the TV, switch telnet on in its settings, restart the TV and search again.");
    offer("Search again", search);
  } else if (tv.outdated) {
    show("ready", `Version ${version} is ready for your TV`, `It has ${tv.installed}. Takes a few seconds, the TV stays on.`, "Update");
    offer("Remove from TV", remove);
  } else if (tv.installed) {
    show("done", "Your TV is up to date", `Offpixel ${tv.installed} is on it.`);
    offer("Wallpapers", openWallpapers);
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

const DOUBT = " With this webOS version it depends on the firmware: LG closed the gap in recent updates. You can try. If the TV refuses, nothing on it has changed.";

async function askConsent() {
  const stock = tv.access === "Stock";
  const packages = await invoke("needed_packages", { stock });
  $("consent-title").textContent = tv.installed ? `Offpixel ${version}` : "Before you start";
  $("consent-text").textContent = stock
    ? "Offpixel needs full access to the TV (root). This Mac opens it through a known gap in LG's software, over your own network. LG's system files stay as they are, and nothing about you or your TV is sent anywhere." + (tv.support === "MaybeClosed" ? DOUBT : "")
    : tv.installed
      ? "The new version is copied over and starts right away. Your settings stay."
      : "Your TV is open already. Offpixel is copied over, then the TV restarts. LG's system files stay as they are.";
  $("agree-row").hidden = !stock;
  $("pack-row").hidden = Boolean(tv.installed);
  $("pack").checked = !tv.installed;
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
    if ($("pack").checked && !$("pack-row").hidden) {
      show("working", "Adding wallpapers", "Offpixel is running already. You can use the TV.");
      document.body.style.setProperty("--apart", "116px");
      await invoke("add_wallpaper_pack", { ip: tv.ip }).catch((e) => log(`wallpapers: ${e}`));
    }
    show("done", "Your TV runs Offpixel", "Press Home on the remote whenever you want to get back to it.");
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
  show("working", "Removing Offpixel", "The TV restarts afterwards.");
  try {
    await invoke("remove", { ip: tv.ip });
    show("none", "Offpixel is removed", "The TV restarts with LG's software. The Home key opens LG's home screen.");
    offer("Search again", search);
  } catch (e) {
    show("failed", "That did not work", String(e));
    offer("Try again", () => use(tv.ip));
  }
}

listen("progress", ({ payload: { kind, text } }) => {
  if (kind === "log") return log(text);
  if (kind === "percent") {
    $("message").textContent = `Copying to the TV, ${text} %`;
    return;
  }
  if (kind === "ask") {
    $("message").textContent = text;
    return;
  }
  const [far, headline] = STEPS[text];
  log(`== ${headline}`);
  $("headline").textContent = headline;
  $("message").textContent = "";
  $("actions").replaceChildren();
  if (text === "Restart") offer("The TV shows an error", () => invoke("tv_refused"));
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

// ---- wallpapers ------------------------------------------------------------------------------------

async function openWallpapers() {
  $("message").textContent = "Looking at the TV";
  try {
    const { clips, free_mb: free } = await invoke("wallpapers", { ip: tv.ip });
    $("message").textContent = "";
    $("wallpapers-space").textContent = `Behind your apps and as screensaver. ${free} MB free on the TV.`;
    $("add-pack").hidden = clips.some((c) => c.id === "blue-planet");
    $("clips").replaceChildren(...clips.map((clip) => {
      const li = document.createElement("li");
      const button = document.createElement("button");
      button.type = "button";
      button.className = "link";
      button.textContent = "Remove";
      button.onclick = () => change("Removing", () => invoke("remove_wallpaper", { ip: tv.ip, id: clip.id }));
      li.append(clip.name, button);
      return li;
    }));
    $("wallpapers").showModal();
  } catch (e) {
    $("message").textContent = String(e);
  }
}

/** Do something with the wallpapers while the main window shows how far it is. */
async function change(headline, work) {
  $("wallpapers").close();
  show("working", headline);
  try {
    await work();
    ready();
    await openWallpapers();
  } catch (e) {
    log(`failed: ${e}`);
    ready();
    $("message").textContent = String(e);
  }
}

$("add-pack").onclick = () => change("Adding wallpapers", () => invoke("add_wallpaper_pack", { ip: tv.ip }));
$("add-own").onclick = () => $("own-files").click();
$("own-files").onchange = async () => {
  const files = [...$("own-files").files];
  $("own-files").value = "";
  if (files.length === 0) return;
  await change("Adding your wallpapers", async () => {
    for (const file of files) await addOwn(file);
  });
};

async function addOwn(file) {
  const name = file.name.replace(/\.[^.]+$/, "");
  const photo = file.type.startsWith("image/");
  $("message").textContent = `Preparing ${name}`;
  const [still, thumb] = await pictures(file, photo, [[1920, 1080], [570, 320]]);
  const PIECE = 4 << 20;
  for (let at = 0; !photo && at < file.size; at += PIECE) {
    const piece = new Uint8Array(await file.slice(at, at + PIECE).arrayBuffer());
    await invoke("wallpaper_piece", piece, { headers: { first: at === 0 ? "1" : "0" } });
    $("message").textContent = `Preparing ${name}, ${Math.round(100 * at / file.size)} %`;
  }
  await invoke("add_wallpaper", { ip: tv.ip, name, photo, still, thumb });
}

/**
 * JPEGs of a photo, or of the first frame of a video, which the TV shows until the video runs. A photo fills the
 * screen; a video keeps its shape, because that is how the TV plays it.
 */
async function pictures(file, photo, sizes) {
  const source = document.createElement(photo ? "img" : "video");
  const url = URL.createObjectURL(file);
  try {
    if (photo) {
      source.src = url;
      await source.decode().catch(() => { throw `${file.name} cannot be read. JPEG, PNG and HEIC work.`; });
    } else {
      await firstFrame(source, url, file.name);
    }
    const [sw, sh] = photo ? [source.naturalWidth, source.naturalHeight] : [source.videoWidth, source.videoHeight];
    return await Promise.all(sizes.map(async ([w, h]) => {
      const canvas = Object.assign(document.createElement("canvas"), { width: w, height: h });
      const scale = (photo ? Math.max : Math.min)(w / sw, h / sh);
      const paint = canvas.getContext("2d");
      paint.fillRect(0, 0, w, h);
      paint.drawImage(source, (w - sw * scale) / 2, (h - sh * scale) / 2, sw * scale, sh * scale);
      const blob = await new Promise((done) => canvas.toBlob(done, "image/jpeg", 0.88));
      return Array.from(new Uint8Array(await blob.arrayBuffer()));
    }));
  } finally {
    URL.revokeObjectURL(url);
  }
}

async function firstFrame(video, url, name) {
  video.muted = true;
  video.preload = "auto";
  video.src = url;
  await new Promise((done, fail) => {
    video.onloadeddata = done;
    video.onerror = () => fail(`${name} cannot be read. MP4 and MOV with H.264 or HEVC work.`);
  });
  video.currentTime = 0.001;
  await new Promise((done) => { video.onseeked = done; });
}

// ---- updates ---------------------------------------------------------------------------------------

async function lookForUpdate() {
  version = await invoke("app_version");
  const newer = await invoke("newer_version").catch((e) => (log(`update check: ${e}`), null));
  if (!newer) return;
  log(`version ${newer} is out, this is ${version}`);
  $("update").textContent = `Get version ${newer}`;
  $("update").hidden = false;
  $("update").onclick = async () => {
    show("working", `Getting version ${newer}`, "Offpixel starts again by itself. Then it can update your TV.");
    $("update").hidden = true;
    try {
      await invoke("update_app", { version: newer });
    } catch (e) {
      show("failed", "The update did not work", String(e));
      $("update").hidden = false;
      offer("Download it yourself", () => invoke("open_page", { url: "https://github.com/nicolaswehmeyer/offpixel/releases/latest" }));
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
