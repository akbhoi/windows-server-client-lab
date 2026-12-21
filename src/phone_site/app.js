// Lab Manager phone page. No outside files; every text from the server goes in as text,
// never as HTML.
"use strict";

const $ = (id) => document.getElementById(id);
let state = null;
const selected = new Set();
// PCs chosen for a practical started from this phone ("Only these").
const startPcs = new Set();
let pcFilter = "all";
let siteList = "Allowed";
// Site list changes not applied yet: per list, the sites to add and site -> On/Off/Remove.
const pending = { Allowed: { add: [], ops: new Map() }, Blocked: { add: [], ops: new Map() } };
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
  if (busy) return false;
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
    return true;
  } catch (e) {
    showError(e.message);
    return false;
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
  renderWeb();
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
  const shown = state.AllPcs.filter((name) => pcFilter === "all" || (byName.get(name) || {}).Problem);
  // A PC hidden by the filter is not left selected: an action would reach it unseen.
  for (const name of [...selected]) if (!shown.includes(name)) selected.delete(name);
  $("pcs-show-all").classList.toggle("on", pcFilter === "all");
  $("pcs-show-problems").classList.toggle("on", pcFilter === "problems");
  $("pcs-show-problems").textContent = "Problems" + (bad ? " (" + bad + ")" : "");
  $("pcs-grid").replaceChildren(
    ...(shown.length
      ? shown.map((name) => {
        const pc = byName.get(name);
        const kind = !pc ? "" : pc.Problem ? "problem" : pc.On ? "on" : "off";
        const label = !pc ? "" : pc.On ? (pc.Update ? pc.Update : "On") : "Off";
        return el(
          "button",
          {
            type: "button",
            class: "pc " + kind + (selected.has(name) ? " sel" : ""),
            "aria-pressed": selected.has(name) ? "true" : "false",
            onclick: () => {
              if (selected.has(name)) selected.delete(name);
              else selected.add(name);
              renderPcs();
            },
          },
          el("div", { class: "n" }, name),
          el("div", { class: "s" }, label),
        );
      })
      : [el("p", { class: "muted" }, "No PC has a problem.")]),
  );
  $("pcs-count").textContent = selected.size
    ? selected.size + " selected"
    : pcFilter === "all"
      ? "None selected: actions go to all"
      : "None selected: actions go to every lab PC, also those not shown";
  renderPcDetails(selected.size === 1 ? [...selected][0] : null, byName);
}

function renderPcDetails(name, byName) {
  const box = $("pc-details");
  box.hidden = !name;
  if (!name) return;
  const pc = byName.get(name);
  const dash = (t) => t || "–";
  const rows = !pc
    ? [["Status", "Not checked yet: tap Check the PCs."]]
    : [
      ["Status", pc.On ? "On" : "Off or not reachable"],
      ["Address", dash(pc.Ip)],
      ["Last startup", dash(pc.LastStartup)],
      ["Updates", dash(pc.Update)],
      ["Problems", pc.Problems.length ? pc.Problems.join("; ") : "None"],
    ];
  box.replaceChildren(
    el("h2", {}, name),
    el("dl", { class: "facts" }, ...rows.flatMap(([k, v]) => [
      el("dt", {}, k),
      el("dd", { class: k === "Problems" && pc && pc.Problems.length ? "bad" : "" }, v),
    ])),
  );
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

function classKind() {
  return $("c-kind").value;
}

function an(noun) {
  return (/^[aeiou]/.test(noun) ? "an " : "a ") + noun;
}

function renderClass() {
  const a = state.Activity;
  const kind = classKind();
  const noun = kind.toLowerCase();
  const box = $("activity");
  box.replaceChildren();
  $("start").hidden = !!a;
  renderStartForm(kind);
  renderExamCard(kind);
  renderPast(kind);
  if (!a) {
    box.append(el("p", { class: "muted" }, "No practical or exam is running."));
    return;
  }
  const own = a.Kind.toLowerCase();
  if (a.Kind !== kind) {
    box.append(el("p", { class: "muted" }, "The " + own + " below is running. End and close it before starting " + an(noun) + "."));
  }
  const mismatches = a.Seats.filter((s) => s.Plan).length;
  const online = a.Seats.filter((s) => s.State === "on").length;
  const details = [
    "Started " + a.Started,
    a.EndsAt ? "ends " + a.EndsAt : "",
    a.Round ? "class " + (a.Round + 1) : "",
    a.Locked ? "full screen" : "",
    a.Over ? "ended" : "",
  ].filter(Boolean).join(" · ");
  const card = el(
    "div",
    { class: "card" },
    el("h2", {}, a.Kind + ": " + a.Title),
    el("p", { class: "muted" }, details),
    a.Website ? el("p", { class: "muted url" }, "Website: " + a.Url) : null,
    a.Website
      ? el(
        "div",
        { class: "stats" },
        el("div", { class: "stat" }, el("b", {}, a.Seats.length), "PCs"),
        el("div", { class: "stat on" }, el("b", {}, online), "on the website"),
        el("div", { class: "stat" }, el("b", {}, a.Seats.length - online), "not seen"),
      )
      : el(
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
    actions.append(button("End now", "btn danger", async () => {
      const yes = await confirmSheet({
        title: "End the " + own + " now?",
        text: a.Website
          ? "Lab Client closes the website on every PC. Answers the students did not send on the website itself are lost."
          : "Lab Client tells every student to save and close. The server then collects each PC's last saved file.",
        ok: a.Website ? "End the " + own : "End and collect",
      });
      if (yes) act({ Action: "End" });
    }));
  }
  if (!a.Website) {
    actions.append(button(a.Kind === "Exam" && !a.Over ? "Collect now" : "Collect again", "btn",
      () => act({ Action: "CollectAgain" })));
  }
  if (a.Over && a.Kind === "Practical") {
    actions.append(button("Continue in a new class", "btn", async () => {
      const yes = await confirmSheet({
        title: "Continue in a new class?",
        text: "Runs this practical again for the next class. Each student gets their last collected work on the PC they check in at.",
        ok: "Continue",
      });
      if (yes) act({ Action: "ContinueNewClass" });
    }));
  }
  if (a.Over) {
    actions.append(button("Close", "btn", async () => {
      const yes = await confirmSheet({
        title: "Close this " + own + "?",
        text: "The collected work stays on the server. Lab Client deletes the folder on the PCs, also on PCs whose work was not collected yet." +
          (a.Kind === "Practical" ? " You can resume it later from Past practicals." : ""),
        ok: "Close",
      });
      if (yes) act({ Action: "Close" });
    }));
  }
  card.append(actions);
  box.append(card);
}

function button(text, cls, onclick, disabled) {
  const b = el("button", { type: "button", class: cls, onclick }, text);
  if (disabled) b.disabled = true;
  return b;
}

function renderStartForm(kind) {
  const exam = kind === "Exam";
  for (const node of document.querySelectorAll(".exam-only")) node.hidden = !exam;
  $("p-heading").textContent = exam ? "Prepare the exam" : "Start a practical";
  $("p-start").textContent = exam ? "Start the exam" : "Start practical";
  $("p-title").placeholder = exam ? "Practical Exam" : "Spreadsheet 3";
  const ext = $("p-kind");
  if (!ext.options.length) {
    for (const e of state.Extensions) ext.append(el("option", { value: e }, "." + e));
  }
  const pick = $("p-pcs");
  if (pick.childElementCount !== state.AllPcs.length) {
    pick.replaceChildren(...state.AllPcs.map((name) => {
      const box = el("input", { type: "checkbox", value: name });
      box.addEventListener("change", () => {
        if (box.checked) startPcs.add(name);
        else startPcs.delete(name);
        renderStartPcs();
      });
      return el("label", {}, box, name);
    }));
  }
  renderStartPcs();
}

function renderStartPcs() {
  for (const box of $("p-pcs").querySelectorAll("input")) box.checked = startPcs.has(box.value);
  $("p-pcs-count").textContent = startPcs.size + " of " + state.AllPcs.length + " PCs chosen";
}

function renderExamCard(kind) {
  const card = $("exam-card");
  const m = state.ExamMode;
  card.hidden = kind !== "Exam" && !m;
  card.replaceChildren(el("h2", {}, "Exam mode"));
  if (m) {
    card.append(
      el("p", {}, el("span", { class: m.Applied ? "pill amber" : "pill red" }, m.Applied ? "ON" : "ON, not finished"), " since " + m.Since),
      el("p", { class: "muted" }, "Programs allowed: " + (m.Programs.length ? m.Programs.join(", ") : "only Lab Client and Veyon")),
      button("Turn exam mode off", "btn primary", async () => {
        const yes = await confirmSheet({
          title: "Turn exam mode off?",
          text: "The internet, the programs and the Student Work share go back to how they were before the exam.",
          ok: "Turn exam mode off",
        });
        if (yes) act({ Action: "ExamModeOff" });
      }),
    );
    return;
  }
  card.append(
    el("p", {}, "Closes the internet, lets students start only the exam's programs, closes the Student Work share and restarts every lab PC."),
    button("Turn exam mode on", "btn danger", async () => {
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
    }),
  );
}

function renderPast(kind) {
  $("past-title").textContent = kind === "Exam" ? "Past exams" : "Past practicals";
  const list = state.Past.filter((p) => p.Kind === kind);
  const free = !state.Activity;
  const items = list.map((p) => el(
    "li",
    {},
    el("span", {},
      el("b", {}, p.Title + (p.Session ? " (" + p.Session + ")" : "")),
      el("br", {}),
      el("span", { class: "muted" }, p.Started + " · " + p.CheckedIn + " checked in, " + p.Collected + " collected")),
    kind === "Practical"
      ? button("Resume", "chip", async () => {
        const yes = await confirmSheet({
          title: "Resume \u201c" + p.Title + "\u201d?",
          text: "Runs it again as a new class: each student gets their last collected work on the PC they check in at.",
          ok: "Resume",
        });
        if (yes) act({ Action: "Resume", Id: p.Id });
      }, !free)
      : null,
  ));
  if (state.PastError) items.unshift(el("li", { class: "bad" }, state.PastError));
  if (!items.length) {
    items.push(el("li", { class: "muted" }, "Closed " + nounPlural(kind) + " are listed here. Their collected work stays on the server."));
  }
  $("past-list").replaceChildren(...items);
}

function nounPlural(kind) {
  return kind === "Exam" ? "exams" : "practicals";
}

const filterNames = { AllowList: "Allow-list", BlockList: "Block-list", Off: "Off" };

function renderWeb() {
  $("filter-now").textContent = "Now: " + (state.ExamMode ? "Exam (lab only)" : filterNames[state.Filter] || state.Filter);
  for (const b of document.querySelectorAll("[data-filter]")) {
    b.disabled = !!state.ExamMode || (b.dataset.filter === state.Filter);
  }
  for (const b of document.querySelectorAll("[data-list]")) {
    const on = b.dataset.list === siteList;
    b.classList.toggle("on", on);
    b.setAttribute("aria-selected", on ? "true" : "false");
  }
  const inUse = (state.Filter === "AllowList" && siteList === "Allowed") || (state.Filter === "BlockList" && siteList === "Blocked");
  $("sites-use").textContent = (siteList === "Allowed"
    ? "With Allow-list, students reach only these sites."
    : "With Block-list, students reach every site but these.") + (inUse ? " In use now." : " Not in use now.");
  const rows = siteList === "Allowed" ? state.AllowedSites : state.BlockedSites;
  const mine = pending[siteList];
  const items = [];
  if (state.SitesError) items.push(el("li", { class: "bad" }, state.SitesError));
  for (const row of rows) {
    if (row.Heading) {
      items.push(el("li", { class: "head" }, row.Heading));
      continue;
    }
    const op = mine.ops.get(row.Site);
    const on = op === "On" ? true : op === "Off" ? false : row.On;
    const removed = op === "Remove";
    const toggle = el("input", { type: "checkbox", "aria-label": "Use " + row.Site });
    toggle.checked = on && !removed;
    toggle.disabled = row.Locked || removed;
    toggle.addEventListener("change", () => {
      if (toggle.checked === row.On) mine.ops.delete(row.Site);
      else mine.ops.set(row.Site, toggle.checked ? "On" : "Off");
      renderWeb();
    });
    items.push(el(
      "li",
      { class: [removed ? "gone" : "", op ? "changed" : ""].join(" ").trim() },
      el("label", { class: "site" }, toggle,
        el("span", {}, row.Site,
          row.Note ? el("span", { class: "muted" }, " · " + row.Note) : null,
          row.Locked ? el("span", { class: "muted" }, " · the lab network") : null)),
      row.Locked
        ? null
        : button(removed ? "Keep" : "Remove", "chip", () => {
          if (removed) mine.ops.delete(row.Site);
          else mine.ops.set(row.Site, "Remove");
          renderWeb();
        }),
    ));
  }
  if (mine.add.length) items.push(el("li", { class: "head" }, "To add"));
  for (const site of mine.add) {
    items.push(el("li", { class: "changed" }, el("span", {}, site),
      button("Remove", "chip", () => { mine.add = mine.add.filter((s) => s !== site); renderWeb(); })));
  }
  $("sites-list").replaceChildren(...items);
  const count = ["Allowed", "Blocked"].reduce((n, l) => n + pending[l].add.length + pending[l].ops.size, 0);
  $("sites-bar").hidden = count === 0;
  $("sites-changes").textContent = count + (count === 1 ? " change" : " changes") + " not applied";
}

function siteChanges(list) {
  const mine = pending[list];
  return [
    ...mine.add.map((site) => ({ Op: "Add", Site: site })),
    ...[...mine.ops].map(([site, op]) => ({ Op: op, Site: site })),
  ];
}

function clearPending() {
  for (const l of ["Allowed", "Blocked"]) {
    pending[l].add = [];
    pending[l].ops.clear();
  }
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
$("pcs-all").addEventListener("click", () => {
  const bad = new Set(state.Pcs.filter((p) => p.Problem).map((p) => p.Name));
  state.AllPcs.filter((n) => pcFilter === "all" || bad.has(n)).forEach((n) => selected.add(n));
  renderPcs();
});
$("pcs-show-all").addEventListener("click", () => { pcFilter = "all"; renderPcs(); });
$("pcs-show-problems").addEventListener("click", () => { pcFilter = "problems"; renderPcs(); });
$("pcs-none").addEventListener("click", () => { selected.clear(); renderPcs(); });

const pcWords = {
  PowerOn: ["Power on", "PCs that were seen once switch on (Wake-on-LAN) and restart once for a fresh student account."],
  ApplyRules: ["Apply rules now on", "PCs that are on pick up the lab's rules (websites, allowed programs, pen drive block, wallpaper) now instead of within two hours. Nobody is signed out."],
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
    const yes = await confirmSheet({ title: verb + " " + who + "?", text, ok: what === "ApplyRules" ? "Apply rules now" : verb });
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

function showSource() {
  const source = $("p-source").value;
  $("p-file-label").hidden = source !== "upload";
  $("p-kind-label").hidden = source !== "blank";
  $("p-url-label").hidden = source !== "website";
  $("p-url-hint").hidden = source !== "website";
}
$("p-source").addEventListener("change", showSource);
$("p-which").addEventListener("change", () => {
  const only = $("p-which").value === "only";
  $("p-pcs-box").hidden = !only;
  if (only && !startPcs.size && state) state.AllPcs.forEach((n) => startPcs.add(n));
  if (state) renderStartPcs();
});
$("p-pcs-all").addEventListener("click", () => { state.AllPcs.forEach((n) => startPcs.add(n)); renderStartPcs(); });
$("p-pcs-none").addEventListener("click", () => { startPcs.clear(); renderStartPcs(); });
$("c-kind").addEventListener("change", () => render());

$("p-start").addEventListener("click", async () => {
  const kind = classKind();
  const title = $("p-title").value.trim();
  if (!title) { showError(kind === "Exam" ? "Give the exam a name." : "Give the practical a name."); return; }
  const source = $("p-source").value;
  const only = $("p-which").value === "only";
  if (only && !startPcs.size) { showError("Tick at least one PC, or choose All lab PCs."); return; }
  const url = source === "website" ? $("p-url").value.trim() : "";
  if (source === "website" && !url) { showError("Write the website's address."); return; }
  let upload = "";
  if (source === "upload") {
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
    Kind: kind,
    Title: title,
    Extension: $("p-kind").value,
    Upload: upload,
    Url: url,
    Locked: $("p-locked").checked,
    Pcs: only ? state.AllPcs.filter((n) => startPcs.has(n)) : [],
    EndsAt: $("p-end").value,
    Session: kind === "Exam" ? $("p-session").value.trim() : "",
    SeatPlan: kind === "Exam" ? $("p-plan").value : "",
  });
});

for (const b of document.querySelectorAll("[data-list]")) {
  b.addEventListener("click", () => { siteList = b.dataset.list; renderWeb(); });
}
function addSite() {
  const site = $("site-new").value.trim();
  if (!site) return;
  const mine = pending[siteList];
  if (!mine.add.includes(site)) mine.add.push(site);
  $("site-new").value = "";
  renderWeb();
}
$("site-add").addEventListener("click", addSite);
$("site-new").addEventListener("keydown", (e) => { if (e.key === "Enter") addSite(); });
$("sites-undo").addEventListener("click", () => { clearPending(); renderWeb(); });
$("sites-apply").addEventListener("click", async () => {
  const removes = ["Allowed", "Blocked"].flatMap((l) => siteChanges(l).filter((c) => c.Op === "Remove").map((c) => c.Site));
  if (removes.length) {
    const yes = await confirmSheet({
      title: "Remove " + removes.length + (removes.length === 1 ? " site?" : " sites?"),
      text: "Removed: " + removes.join(", ") + ". To leave a site out only for a while, untick it instead.",
      ok: "Apply to the lab",
    });
    if (!yes) return;
  }
  const ok = await act({ Action: "Sites", Allowed: siteChanges("Allowed"), Blocked: siteChanges("Blocked") });
  if (ok) {
    clearPending();
    renderWeb();
  }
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
