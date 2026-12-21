// Lab Manager phone page. No outside files; every text from the server goes in as text,
// never as HTML.
"use strict";

const $ = (id) => document.getElementById(id);
let state = null;
const selected = new Set();
let polling = null;
let busy = false;

function el(tag, attrs, ...children) {
  const node = document.createElement(tag);
  for (const [key, value] of Object.entries(attrs || {})) {
    if (key === "class") node.className = value;
    else if (key.startsWith("on")) node.addEventListener(key.slice(2), value);
    else node.setAttribute(key, value);
  }
  for (const child of children) {
    if (child === null || child === undefined || child === false) continue;
    node.append(child instanceof Node ? child : document.createTextNode(String(child)));
  }
  return node;
}

function showError(text) {
  const job = $("job");
  job.hidden = false;
  job.className = "job bad";
  job.textContent = text;
}

async function api(path, options) {
  const response = await fetch(path, Object.assign({ credentials: "same-origin" }, options || {}));
  const type = response.headers.get("Content-Type") || "";
  const body = type.includes("json") ? await response.json() : { Message: await response.text() };
  if (!response.ok) {
    const error = new Error(body.Message || ("Error " + response.status));
    error.status = response.status;
    throw error;
  }
  return body;
}

async function act(action) {
  if (busy) return;
  busy = true;
  try {
    const answer = await api("/api/action", {
      method: "POST",
      headers: { "Content-Type": "application/json", "X-Lab-Phone": "1" },
      body: JSON.stringify(action),
    });
    const job = $("job");
    job.hidden = false;
    job.className = "job";
    job.textContent = answer.Message;
    await load();
  } catch (e) {
    showError(e.message);
  } finally {
    busy = false;
  }
}

// ---------------------------------------------------------------------------- Confirm sheet

function confirmSheet({ title, text, ok, typed, extra }) {
  return new Promise((resolve) => {
    $("sheet-title").textContent = title;
    $("sheet-text").textContent = text;
    $("sheet-ok").textContent = ok;
    const box = $("sheet-extra");
    box.replaceChildren();
    if (extra) box.append(extra);
    const typedLabel = $("sheet-typed-label");
    const input = $("sheet-typed");
    input.value = "";
    typedLabel.hidden = !typed;
    if (typed) $("sheet-typed-hint").textContent = "Type " + typed + " to confirm";
    $("sheet").hidden = false;
    const done = (yes) => {
      $("sheet").hidden = true;
      $("sheet-ok").onclick = null;
      $("sheet-cancel").onclick = null;
      resolve(yes ? input.value.trim() || true : false);
    };
    $("sheet-ok").onclick = () => {
      if (typed && input.value.trim() !== typed) {
        input.focus();
        return;
      }
      done(true);
    };
    $("sheet-cancel").onclick = () => done(false);
  });
}

// ---------------------------------------------------------------------------- Rendering

function render() {
  if (!state) return;
  $("sub").textContent = state.Server + " · " + state.Now;
  $("me").textContent = "Signed in as " + state.Me + ".";
  renderJob();
  renderBanner();
  renderPcs();
  renderClass();
  renderNet();
  renderMore();
}

function renderJob() {
  const job = state.Job;
  const box = $("job");
  if (!job) return;
  box.hidden = false;
  if (job.Running) {
    box.className = "job";
    box.textContent = job.Title + " is running (started " + job.Started + " by " + job.By + ")…";
  } else {
    box.className = job.Ok ? "job ok" : "job bad";
    box.textContent = job.Title + ": " + (job.Text || (job.Ok ? "done." : "failed."));
  }
}

function renderBanner() {
  const banner = $("banner");
  const notes = [];
  if (state.ExamMode) notes.push("Exam mode is ON since " + state.ExamMode.Since + ".");
  if (state.Filter === "Off") notes.push("The web filter is OFF: lab PCs reach every website.");
  banner.hidden = notes.length === 0;
  banner.textContent = notes.join(" ");
}

function renderPcs() {
  const list = state.Pcs;
  $("pcs-refresh").disabled = state.PcsRefreshing;
  $("pcs-refresh").textContent = state.PcsRefreshing ? "Checking…" : "Check the PCs";
  $("pcs-when").textContent = state.PcsError
    ? "Last check failed: " + state.PcsError
    : state.PcsRefreshed ? "Checked " + state.PcsRefreshed : "Not checked yet";
  const on = list.filter((p) => p.On).length;
  const bad = list.filter((p) => p.Problem).length;
  $("pcs-stats").replaceChildren(
    el("div", { class: "stat on" }, el("b", {}, list.length ? on : "–"), "on"),
    el("div", { class: "stat" }, el("b", {}, list.length ? list.length - on : "–"), "off"),
    el("div", { class: bad ? "stat bad" : "stat" }, el("b", {}, list.length ? bad : "–"), "problems"),
  );
  const byName = new Map(list.map((p) => [p.Name, p]));
  $("pcs-grid").replaceChildren(
    ...state.AllPcs.map((name) => {
      const pc = byName.get(name);
      const kind = !pc ? "" : pc.Problem ? "problem" : pc.On ? "on" : "off";
      const label = !pc ? "" : pc.On ? (pc.Update ? pc.Update : "On") : "Off";
      return el(
        "button",
        {
          type: "button",
          class: "pc " + kind + (selected.has(name) ? " sel" : ""),
          onclick: () => {
            if (selected.has(name)) selected.delete(name);
            else selected.add(name);
            renderPcs();
          },
        },
        el("div", { class: "n" }, name),
        el("div", { class: "s" }, label),
      );
    }),
  );
  $("pcs-count").textContent = selected.size ? selected.size + " selected" : "None selected: actions go to all";
}

function seatTile(seat) {
  return el(
    "div",
    { class: "pc " + seat.State },
    el("div", { class: "n" }, seat.Pc),
    el("div", { class: "s" }, seat.Who ? seat.Who + " · " + seat.Text : seat.Text),
    seat.Plan ? el("div", { class: "plan" }, seat.Plan) : null,
  );
}

function renderClass() {
  const a = state.Activity;
  const box = $("activity");
  box.replaceChildren();
  $("start").hidden = !!a;
  if (!a) {
    box.append(el("p", { class: "muted" }, "Nothing is running."));
    const kind = $("p-kind");
    if (!kind.options.length) {
      for (const ext of state.Extensions) kind.append(el("option", { value: ext }, "." + ext));
    }
    return;
  }
  const mismatches = a.Seats.filter((s) => s.Plan).length;
  const card = el(
    "div",
    { class: "card" },
    el("h2", {}, a.Kind + ": " + a.Title),
    el(
      "p",
      { class: "muted" },
      "Started " + a.Started + (a.EndsAt ? ", ends " + a.EndsAt : "") + (a.Over ? " · ended" : ""),
    ),
    el(
      "div",
      { class: "stats" },
      el("div", { class: "stat" }, el("b", {}, a.Seats.length), "PCs"),
      el("div", { class: "stat on" }, el("b", {}, a.CheckedIn), "checked in"),
      el("div", { class: "stat" }, el("b", {}, a.HandedIn), a.Over ? "collected" : "handed in"),
    ),
    mismatches ? el("p", { class: "pill red" }, mismatches + " not as in the seat plan") : null,
    el("div", { class: "grid" }, ...a.Seats.map(seatTile)),
  );
  const actions = el("div", { class: "actions" });
  if (!a.Over) {
    actions.append(
      el(
        "button",
        {
          type: "button",
          class: "btn danger",
          onclick: async () => {
            const yes = await confirmSheet({
              title: "End the " + a.Kind.toLowerCase() + " now?",
              text: "Lab Client tells every student to save and close. The server then collects each PC's last saved file.",
              ok: "End and collect",
            });
            if (yes) act({ Action: "End" });
          },
        },
        "End now",
      ),
    );
  }
  actions.append(
    el("button", { type: "button", class: "btn", onclick: () => act({ Action: "CollectAgain" }) },
      a.Kind === "Exam" && !a.Over ? "Collect now" : "Collect again"),
  );
  if (a.Over) {
    actions.append(
      el(
        "button",
        {
          type: "button",
          class: "btn",
          onclick: async () => {
            const yes = await confirmSheet({
              title: "Close this " + a.Kind.toLowerCase() + "?",
              text: "The collected work stays on the server. Lab Client deletes the folder on the PCs, also on PCs whose work was not collected yet.",
              ok: "Close",
            });
            if (yes) act({ Action: "Close" });
          },
        },
        "Close",
      ),
    );
  }
  card.append(actions);
  box.append(card);
}

function renderNet() {
  const names = { AllowList: "Allow-list", BlockList: "Block-list", Off: "Off", Exam: "Exam (lab only)" };
  $("filter-now").textContent = "Now: " + (state.ExamMode ? names.Exam : names[state.Filter] || state.Filter);
  for (const b of document.querySelectorAll("[data-filter]")) {
    b.disabled = !!state.ExamMode || (b.dataset.filter === state.Filter);
  }
  const card = $("exam-card");
  card.replaceChildren(el("h2", {}, "Exam mode"));
  const m = state.ExamMode;
  if (m) {
    card.append(
      el("p", {}, el("span", { class: m.Applied ? "pill amber" : "pill red" }, m.Applied ? "ON" : "ON, not finished"), " since " + m.Since),
      el("p", { class: "muted" }, "Programs allowed: " + (m.Programs.length ? m.Programs.join(", ") : "only Lab Client and Veyon")),
      el(
        "button",
        {
          type: "button",
          class: "btn primary",
          onclick: async () => {
            const yes = await confirmSheet({
              title: "Turn exam mode off?",
              text: "The internet, the programs and the Student Work share go back to how they were before the exam.",
              ok: "Turn exam mode off",
            });
            if (yes) act({ Action: "ExamModeOff" });
          },
        },
        "Turn exam mode off",
      ),
    );
    return;
  }
  card.append(
    el("p", {}, "Closes the internet, lets students start only the exam's programs, closes the Student Work share and restarts every lab PC."),
    el(
      "button",
      {
        type: "button",
        class: "btn danger",
        onclick: async () => {
          const checks = el("div", { class: "checks" },
            el("p", { class: "muted" }, "Programs the exam allows (Lab Client and Veyon always stay allowed):"),
            ...state.ProgramChoices.map((c) =>
              el("label", {}, el("input", { type: "checkbox", value: c.Folder, checked: "checked" }), c.Label)));
          const typed = await confirmSheet({
            title: "Turn exam mode on?",
            text: "Every lab PC restarts now, closing open programs; unsaved work on them is lost.",
            ok: "Turn on and restart",
            typed: "EXAM",
            extra: checks,
          });
          if (!typed) return;
          const programs = [...checks.querySelectorAll("input:checked")].map((i) => i.value);
          act({ Action: "ExamModeOn", Programs: programs, Typed: "EXAM" });
        },
      },
      "Turn exam mode on",
    ),
  );
}

function renderMore() {
  $("updates-now").textContent = state.Updates;
  $("updates-start").disabled = !!state.ExamMode;
  $("b-list").replaceChildren(
    ...state.Backups.map((b) =>
      el("li", {}, el("span", {}, b.Name + " (" + b.Size + ")"),
        el("a", { href: "/api/backup?name=" + encodeURIComponent(b.Name) }, "Download"))),
  );
}

// ---------------------------------------------------------------------------- Loading

// Returns true when the state was read.
async function load() {
  try {
    state = await api("/api/state");
    render();
    return true;
  } catch (e) {
    if (e.status === 403 || e.status === 503) {
      clearInterval(polling);
      polling = null;
    }
    showError(e.message);
    return false;
  }
}

function startPolling() {
  if (polling) clearInterval(polling);
  polling = setInterval(() => {
    if (document.visibilityState === "visible" && !busy) load();
  }, 5000);
}

// ---------------------------------------------------------------------------- Wiring

for (const b of document.querySelectorAll("nav.bottom button")) {
  b.addEventListener("click", () => {
    for (const other of document.querySelectorAll("nav.bottom button")) other.classList.toggle("on", other === b);
    for (const tab of document.querySelectorAll(".tab")) tab.hidden = tab.id !== "tab-" + b.dataset.tab;
    window.scrollTo(0, 0);
  });
}

// After a refusal stopped the polling, a successful reload starts it again.
$("reload").addEventListener("click", () => load().then((ok) => { if (ok && !polling) startPolling(); }));
$("pcs-refresh").addEventListener("click", () => act({ Action: "RefreshPcs" }));
$("pcs-all").addEventListener("click", () => { state.AllPcs.forEach((n) => selected.add(n)); renderPcs(); });
$("pcs-none").addEventListener("click", () => { selected.clear(); renderPcs(); });

const pcWords = {
  PowerOn: ["Power on", "PCs that were seen once switch on (Wake-on-LAN) and restart once for a fresh student account."],
  Lock: ["Lock", "The screens lock; students sign in again with the student password."],
  SignOut: ["Sign out", "Students are signed out; unsaved work is lost."],
  Restart: ["Restart", "The PCs restart at once, closing open programs; unsaved work is lost."],
  PowerOff: ["Shut down", "The PCs shut down at once; unsaved work is lost."],
};
for (const b of document.querySelectorAll("[data-pc]")) {
  b.addEventListener("click", async () => {
    const what = b.dataset.pc;
    const pcs = [...selected];
    const who = pcs.length ? pcs.length + " PC(s)" : "every lab PC";
    const [verb, text] = pcWords[what];
    const yes = await confirmSheet({ title: verb + " " + who + "?", text, ok: verb });
    if (yes) act({ Action: "Pcs", Do: what, Pcs: pcs });
  });
}

for (const b of document.querySelectorAll("[data-filter]")) {
  b.addEventListener("click", async () => {
    const mode = b.dataset.filter;
    if (mode === "Off") {
      const typed = await confirmSheet({
        title: "Switch the web filter off?",
        text: "Every lab PC reaches every website until you switch it on again.",
        ok: "Switch off",
        typed: "OFF",
      });
      if (typed) act({ Action: "Filter", Mode: "Off", Typed: "OFF" });
    } else {
      act({ Action: "Filter", Mode: mode });
    }
  });
}

$("p-source").addEventListener("change", () => {
  const upload = $("p-source").value === "upload";
  $("p-file-label").hidden = !upload;
  $("p-kind-label").hidden = upload;
});

$("p-start").addEventListener("click", async () => {
  const title = $("p-title").value.trim();
  if (!title) { showError("Give the practical a name."); return; }
  let upload = "";
  if ($("p-source").value === "upload") {
    const file = $("p-file").files[0];
    if (!file) { showError("Choose the starting file."); return; }
    try {
      const answer = await api("/api/upload?name=" + encodeURIComponent(file.name), {
        method: "POST",
        headers: { "X-Lab-Phone": "1" },
        body: file,
      });
      upload = answer.Message;
    } catch (e) {
      showError(e.message);
      return;
    }
  }
  act({
    Action: "PracticalStart",
    Title: title,
    Extension: $("p-kind").value,
    Upload: upload,
    Pcs: [],
    EndsAt: $("p-end").value,
  });
});

$("updates-start").addEventListener("click", async () => {
  const yes = await confirmSheet({
    title: "Start Windows updates now?",
    text: "The PCs chosen on the Updates page install updates and restart as set there.",
    ok: "Start updates",
  });
  if (yes) act({ Action: "UpdatesNow" });
});

$("b-make").addEventListener("click", () => {
  const password = $("b-pass").value;
  const again = $("b-again").value;
  $("b-pass").value = "";
  $("b-again").value = "";
  act({ Action: "Backup", Password: password, Again: again });
});

$("phone-off").addEventListener("click", async () => {
  const typed = await confirmSheet({
    title: "Turn phone access off?",
    text: "This page stops working for everyone until it is turned on again at the server.",
    ok: "Turn off",
    typed: "OFF",
  });
  if (typed) act({ Action: "PhoneOff" });
});

document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "visible") load();
});

load().then(startPolling);
