// Full window: login, device table, rules, meetings and activity log.
// Shared helpers (invoke, $, rate, esc, displayName, isUp…) are in common.js.

// ---------- dialogs ----------

// Resolves to the typed text (input dialogs), true (OK) or null (Cancel / Esc).
function dialog({
  title,
  text = "",
  input = false,
  inputType = "text",
  value = "",
  okText = "OK",
  cancel = true,
}) {
  return new Promise((resolve) => {
    const field = $("modal-input");
    $("modal-title").textContent = title;
    $("modal-text").textContent = text;
    $("modal-text").hidden = !text;
    field.hidden = !input;
    field.type = inputType;
    field.value = value;
    $("modal-cancel").hidden = !cancel;
    $("modal-ok").textContent = okText;
    $("modal").hidden = false;
    (input ? field : $("modal-ok")).focus();

    const done = (result) => {
      $("modal").hidden = true;
      $("modal-form").onsubmit = null;
      $("modal-cancel").onclick = null;
      document.removeEventListener("keydown", onKey);
      resolve(result);
    };
    const onKey = (e) => e.key === "Escape" && done(null);
    $("modal-form").onsubmit = (e) => {
      e.preventDefault();
      done(input ? field.value : true);
    };
    $("modal-cancel").onclick = () => done(null);
    document.addEventListener("keydown", onKey);
  });
}

const showError = (msg) =>
  dialog({ title: "Something went wrong", text: String(msg), cancel: false });
const showNotice = (title, text) => dialog({ title, text, cancel: false });

// ---------- nicknames ----------

async function rename(mac, current) {
  const name = await dialog({
    title: "Rename device",
    text: "Leave empty to use the name the router reports.",
    input: true,
    value: current,
    okText: "Save",
  });
  if (name === null) return;
  setNickname(mac, name.trim());
  render(lastSnapshot);
}

// ---------- state ----------

let lastSnapshot = null;

let whitelist = new Set();
let rules = [];
let meetings = [];
const DAY_NAMES = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const toMin = (hhmm) => {
  const [h, m] = hhmm.split(":").map(Number);
  return h * 60 + m;
};
const fmtMin = (m) =>
  `${String(Math.floor(m / 60)).padStart(2, "0")}:${String(m % 60).padStart(2, "0")}`;

function showView(connected) {
  $("login-view").hidden = connected;
  $("dash-view").hidden = !connected;
}

// ---------- rendering ----------

function render(snap) {
  if (!snap) return;
  lastSnapshot = snap;
  showView(snap.connected);
  if (!snap.connected) {
    if (snap.status && snap.status !== "Not logged in") showLoginError(snap.status);
    return;
  }

  renderMeetingBanner(snap);
  renderDevicePicks(snap);
  $("brand-label").textContent = snap.brand === "huawei" ? "Huawei" : snap.brand;
  $("status").textContent = snap.status;

  const caps = snap.capabilities || {};
  const live = !!caps.live_speed;
  const devices = [...snap.devices].sort(
    (a, b) =>
      isUp(b) - isUp(a) ||
      b.online - a.online ||
      b.down_bytes_per_sec - a.down_bytes_per_sec ||
      displayName(a).localeCompare(displayName(b)),
  );
  const online = devices.filter((d) => isUp(d)).length;
  const totalDown = devices.reduce((s, d) => s + d.down_bytes_per_sec, 0);
  const totalUp = devices.reduce((s, d) => s + d.up_bytes_per_sec, 0);
  $("total-down").textContent = live ? rate(totalDown) : "—";
  $("total-up").textContent = live ? rate(totalUp) : "—";
  $("device-count").textContent = `${online} online / ${devices.length}`;
  $("no-speed-note").hidden = live;

  const max = Math.max(1, ...devices.map((d) => d.down_bytes_per_sec));

  $("devices").innerHTML = devices
    .map((d) => {
      const name = displayName(d);
      const me = snap.this_ip && d.ip === snap.this_ip;
      const status = d.blocked
        ? `<span class="status blocked">Blocked</span>`
        : d.speed_limit_kbps
          ? `<span class="status limited">Limited ${d.speed_limit_kbps} kbps</span>`
          : d.online && d.reachable === false
            ? `<span class="status limited" title="${esc(NOT_RESPONDING)}">Not responding</span>`
            : d.online
              ? `<span class="status ok">Online</span>`
              : `<span class="status off">Offline</span>`;
      const safe = whitelist.has(d.mac);
      const blockBtn =
        caps.block && !me
          ? d.blocked
            ? `<button class="small" data-act="unblock" data-mac="${esc(d.mac)}">Unblock</button>`
            : `<button class="small danger" data-act="block" data-mac="${esc(d.mac)}">Block</button>`
          : "";
      const limitBtn = caps.speed_limit
        ? d.speed_limit_kbps
          ? `<button class="small ghost" data-act="unlimit" data-mac="${esc(d.mac)}">Remove limit</button>`
          : `<button class="small ghost" data-act="limit" data-mac="${esc(d.mac)}">Limit</button>`
        : "";
      return `
        <tr class="${d.blocked ? "blocked" : ""} ${isUp(d) ? "" : "offline"}">
          <td>
            <div class="name">${esc(name)}${me ? ' <span class="pill">This computer</span>' : ""}</div>
            <div class="sub">${esc(d.link)} · <a href="#" data-act="rename" data-mac="${esc(d.mac)}" class="sub">rename</a></div>
          </td>
          <td><div>${esc(d.ip || "-")}</div><div class="sub">${esc(d.mac)}</div></td>
          <td class="num">${live ? `${rate(d.down_bytes_per_sec)}<div class="bar"><i style="width:${(d.down_bytes_per_sec / max) * 100}%"></i></div>` : "—"}</td>
          <td class="num">${live ? rate(d.up_bytes_per_sec) : "—"}</td>
          <td class="num">${caps.totals ? bytes(d.down_total_bytes + d.up_total_bytes) : "—"}</td>
          <td>${status}</td>
          <td><div class="actions">
            <button class="star ${safe ? "on" : ""}" title="${safe ? "Trusted: rules never block this device" : "Mark as trusted"}" data-act="trust" data-mac="${esc(d.mac)}">★</button>
            ${limitBtn}${blockBtn}
          </div></td>
        </tr>`;
    })
    .join("");
}

function renderMeetingBanner(snap) {
  const m = snap.meeting;
  $("meeting-banner").hidden = !m;
  if (!m) return;
  $("mb-name").textContent = m.name;
  $("mb-until").textContent = m.until;
  $("mb-count").textContent = m.blocked.length
    ? `${m.blocked.length} blocked (allow them from the menu-bar panel)`
    : "nobody blocked yet";
}

// Device checkboxes in the "Add meeting" form; keeps ticks across refreshes.
function renderDevicePicks(snap) {
  const box = $("m-devices");
  const ticked = new Set([...box.querySelectorAll("input:checked")].map((i) => i.value));
  const known = new Set([...box.querySelectorAll("input")].map((i) => i.value));
  const devices = [...snap.devices].sort(
    (a, b) => b.online - a.online || displayName(a).localeCompare(displayName(b)),
  );
  if (devices.length === known.size && devices.every((d) => known.has(d.mac))) return;
  box.innerHTML = devices
    .filter((d) => !(snap.this_ip && d.ip === snap.this_ip))
    .map(
      (d) =>
        `<label title="${esc(d.mac)}"><input type="checkbox" value="${esc(d.mac)}" ${ticked.has(d.mac) ? "checked" : ""}/>${esc(displayName(d))}${d.online ? "" : ' <span class="muted">(offline)</span>'}</label>`,
    )
    .join("");
}

function renderMeetings() {
  $("meetings").innerHTML = meetings.length
    ? meetings
        .map((m) => {
          const days =
            m.days.length === 7
              ? "Every day"
              : [...m.days]
                  .sort()
                  .map((d) => DAY_NAMES[d])
                  .join(", ");
          const n = m.devices.length;
          const who =
            m.mode === "everyone_except"
              ? `blocks everyone${n ? ` except ${n} device${n > 1 ? "s" : ""}` : ""}`
              : `blocks ${n} selected device${n === 1 ? "" : "s"}`;
          return `
            <div class="rule">
              <div>
                <p><b>${esc(m.name)}</b></p>
                <p class="sub">${days} · ${fmtMin(m.start_min)}–${fmtMin(m.end_min)} · ${who}</p>
              </div>
              <div class="actions">
                <label class="sub"><input type="checkbox" data-meeting-toggle="${m.id}" ${m.enabled ? "checked" : ""}/> on</label>
                <button class="small ghost" data-meeting-delete="${m.id}">Delete</button>
              </div>
            </div>`;
        })
        .join("")
    : `<p class="muted">No meeting schedules yet.</p>`;
}

function renderRules() {
  $("rules").innerHTML = rules.length
    ? rules
        .map((r) => {
          const what =
            r.metric === "down_rate"
              ? `download ≥ ${(r.threshold / 125000).toFixed(1)} Mbps`
              : `total data ≥ ${(r.threshold / 1e9).toFixed(1)} GB`;
          const act = r.action.type === "block" ? "block" : `limit to ${r.action.kbps} kbps`;
          return `
            <div class="rule">
              <div>
                <p><b>${esc(r.name)}</b></p>
                <p class="sub">If ${what} for ${r.for_secs}s → ${act} for ${r.duration_mins} min</p>
              </div>
              <div class="actions">
                <label class="sub"><input type="checkbox" data-rule-toggle="${r.id}" ${r.enabled ? "checked" : ""}/> on</label>
                <button class="small ghost" data-rule-delete="${r.id}">Delete</button>
              </div>
            </div>`;
        })
        .join("")
    : `<p class="muted">No rules yet.</p>`;
}

async function refreshLog() {
  const log = await invoke("get_log");
  $("log").innerHTML = log.length
    ? log
        .slice()
        .reverse()
        .map((e) => {
          const t = new Date(e.at * 1000).toLocaleTimeString();
          const dev = lastSnapshot?.devices.find((d) => d.mac === e.mac);
          const who = dev ? displayName(dev) : e.mac;
          return `<li class="${e.ok ? "" : "fail"}"><span class="muted">${t}</span> · <b>${esc(e.action)}</b> ${esc(who)} <span class="muted">(${esc(e.reason)})</span></li>`;
        })
        .join("")
    : `<li class="muted">Nothing yet.</li>`;
}

// ---------- actions ----------

function showLoginError(msg) {
  $("login-error").textContent = msg;
  $("login-error").hidden = !msg;
}

async function act(fn) {
  try {
    await fn();
  } catch (e) {
    showError(e);
  }
  render(await invoke("get_snapshot"));
  refreshLog();
}

$("devices").addEventListener("click", (ev) => {
  const el = ev.target.closest("[data-act]");
  if (!el) return;
  ev.preventDefault();
  const mac = el.dataset.mac;
  switch (el.dataset.act) {
    case "block":
      act(() => invoke("set_blocked", { mac, blocked: true }));
      break;
    case "unblock":
      act(() => invoke("set_blocked", { mac, blocked: false }));
      break;
    case "limit": {
      dialog({
        title: "Limit speed",
        text: "Maximum speed in kbps (1 Mbps = 1000 kbps).",
        input: true,
        inputType: "number",
        value: "512",
        okText: "Limit",
      }).then((value) => {
        const kbps = parseInt(value, 10);
        if (kbps > 0) act(() => invoke("set_speed_limit", { mac, kbps }));
      });
      break;
    }
    case "unlimit":
      act(() => invoke("set_speed_limit", { mac, kbps: null }));
      break;
    case "trust": {
      const on = !whitelist.has(mac);
      on ? whitelist.add(mac) : whitelist.delete(mac);
      act(() => invoke("set_whitelisted", { mac, on }));
      break;
    }
    case "rename": {
      const dev = lastSnapshot.devices.find((d) => d.mac === mac);
      rename(mac, dev ? displayName(dev) : "");
      break;
    }
  }
});

$("rules").addEventListener("change", async (ev) => {
  const id = ev.target.dataset.ruleToggle;
  if (!id) return;
  const r = rules.find((r) => r.id === Number(id));
  r.enabled = ev.target.checked;
  await invoke("save_rules", { rules });
});

$("rules").addEventListener("click", async (ev) => {
  const id = ev.target.dataset.ruleDelete;
  if (!id) return;
  rules = rules.filter((r) => r.id !== Number(id));
  await invoke("save_rules", { rules });
  renderRules();
});

$("rule-form").addEventListener("submit", async (ev) => {
  ev.preventDefault();
  const metric = $("r-metric").value;
  const value = parseFloat($("r-threshold").value);
  const rule = {
    id: Math.max(0, ...rules.map((r) => r.id)) + 1,
    name: $("r-name").value.trim(),
    enabled: true,
    metric,
    threshold: Math.round(metric === "down_rate" ? value * 125000 : value * 1e9),
    for_secs: parseInt($("r-for").value, 10) || 0,
    action:
      $("r-action").value === "block"
        ? { type: "block" }
        : { type: "limit", kbps: parseInt($("r-kbps").value, 10) },
    duration_mins: parseInt($("r-duration").value, 10) || 1,
  };
  rules.push(rule);
  await invoke("save_rules", { rules });
  renderRules();
  ev.target.reset();
});

$("meetings").addEventListener("change", async (ev) => {
  const id = ev.target.dataset.meetingToggle;
  if (!id) return;
  meetings.find((m) => m.id === Number(id)).enabled = ev.target.checked;
  await invoke("save_meetings", { meetings });
});

$("meetings").addEventListener("click", async (ev) => {
  const id = ev.target.dataset.meetingDelete;
  if (!id) return;
  meetings = meetings.filter((m) => m.id !== Number(id));
  await invoke("save_meetings", { meetings });
  renderMeetings();
});

$("meeting-form").addEventListener("submit", async (ev) => {
  ev.preventDefault();
  const days = [...$("m-days").querySelectorAll("input:checked")].map((i) => Number(i.value));
  if (!days.length) return showNotice("Pick a day", "Choose at least one day for the meeting.");
  const start = toMin($("m-start").value);
  const end = toMin($("m-end").value);
  if (start === end) return showNotice("Check the times", "Start and end time can't be the same.");
  meetings.push({
    id: Math.max(0, ...meetings.map((m) => m.id)) + 1,
    name: $("m-name").value.trim(),
    enabled: true,
    days,
    start_min: start,
    end_min: end,
    mode: $("m-mode").value,
    devices: [...$("m-devices").querySelectorAll("input:checked")].map((i) => i.value),
  });
  await invoke("save_meetings", { meetings });
  renderMeetings();
  $("m-name").value = "";
});

document.addEventListener("click", async (ev) => {
  const now = ev.target.closest("[data-now]")?.dataset.now;
  if (now) await invoke("start_meeting_now", { minutes: Number(now) });
});

$("mb-end").addEventListener("click", () => invoke("end_meeting_now"));

$("detect-btn").addEventListener("click", async () => {
  $("detect-btn").disabled = true;
  const brand = await invoke("detect_router", { url: $("url").value });
  $("detect-btn").disabled = false;
  if (brand) {
    $("brand").value = brand;
    showLoginError("");
  } else {
    showLoginError("Couldn't recognise this router automatically. Pick the brand yourself.");
  }
});

$("login-form").addEventListener("submit", async (ev) => {
  ev.preventDefault();
  showLoginError("");
  $("login-btn").disabled = true;
  try {
    await invoke("login", {
      brand: $("brand").value,
      url: $("url").value,
      username: $("username").value,
      password: $("password").value,
      remember: $("remember").checked,
    });
    $("password").value = "";
    render(await invoke("get_snapshot"));
  } catch (e) {
    showLoginError(String(e));
  } finally {
    $("login-btn").disabled = false;
  }
});

$("logout-btn").addEventListener("click", () => act(() => invoke("logout")));

// ---------- start ----------

(async () => {
  rules = await invoke("get_rules");
  meetings = await invoke("get_meetings");
  renderMeetings();
  whitelist = new Set(await invoke("get_whitelist"));
  renderRules();
  render(await invoke("get_snapshot"));
  refreshLog();
  await listen("snapshot", (ev) => {
    render(ev.payload);
    refreshLog();
  });
})();
