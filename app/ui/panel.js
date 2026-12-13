// Drop-down panel shown when you click the menu-bar icon.
// Shared helpers (invoke, $, rate, esc, displayName, isUp…) are in common.js.

function renderMeeting(snap) {
  const m = snap.connected ? snap.meeting : null;
  $("p-meeting").hidden = !m;
  $("p-quick").hidden = !snap.connected || !!m;
  if (!m) return;
  $("p-m-name").textContent = m.name;
  $("p-m-until").textContent = m.until;
  const byMac = Object.fromEntries(snap.devices.map((d) => [d.mac, d]));
  $("p-m-hint").textContent = m.blocked.length
    ? "Blocked for this meeting. Allow anyone who needs to stay online:"
    : "Anyone who comes online will be blocked until the meeting ends.";
  $("p-m-blocked").innerHTML = m.blocked
    .map((mac) => {
      const d = byMac[mac];
      return `<li>
        <div class="who"><div class="name"><span class="dot blocked"></span>${esc(d ? displayName(d) : mac)}</div>
        <div class="sub">${esc(d?.ip || mac)}</div></div>
        <button class="small" data-allow="${esc(mac)}">Allow</button>
      </li>`;
    })
    .join("");
}

function render(snap) {
  renderMeeting(snap);
  const connected = snap.connected;
  $("p-login").hidden = connected;
  $("p-devices").hidden = !connected;
  $("p-status").textContent = connected ? snap.status : "Not connected";
  if (!connected) {
    $("p-online").textContent = "–";
    $("p-speed").hidden = true;
    $("p-offline").textContent = "";
    return;
  }

  const caps = snap.capabilities || {};
  const live = !!caps.live_speed;
  const shown = snap.devices
    .filter((d) => d.online || d.blocked)
    .sort(
      (a, b) =>
        isUp(b) - isUp(a) ||
        b.online - a.online ||
        b.down_bytes_per_sec - a.down_bytes_per_sec ||
        displayName(a).localeCompare(displayName(b)),
    );
  const offline = snap.devices.length - shown.length;
  const online = snap.devices.filter((d) => isUp(d) && !d.blocked).length;

  $("p-online").textContent = online;
  $("p-speed").hidden = !live;
  if (live) {
    $("p-down").textContent = rate(snap.devices.reduce((s, d) => s + d.down_bytes_per_sec, 0));
    $("p-up").textContent = rate(snap.devices.reduce((s, d) => s + d.up_bytes_per_sec, 0));
  }
  $("p-offline").textContent = offline
    ? `+ ${offline} offline devices (open WardenFi to see all)`
    : "";

  $("p-devices").innerHTML = shown
    .map((d) => {
      const me = snap.this_ip && d.ip === snap.this_ip;
      const detail = me
        ? "This computer"
        : d.online && d.reachable === false
          ? "Not responding (probably off)"
          : live && d.online
            ? rate(d.down_bytes_per_sec)
            : d.ip || d.mac;
      const btn =
        !caps.block || me
          ? ""
          : d.blocked
            ? `<button class="small" data-mac="${esc(d.mac)}" data-block="0">Unblock</button>`
            : `<button class="small danger" data-mac="${esc(d.mac)}" data-block="1">Block</button>`;
      return `<li>
        <div class="who">
          <div class="name"><span class="dot ${d.blocked ? "blocked" : isUp(d) ? "" : "idle"}"></span>${esc(displayName(d))}</div>
          <div class="sub">${esc(detail)}</div>
        </div>
        ${btn}
      </li>`;
    })
    .join("");
}

document.addEventListener("click", async (ev) => {
  const cmd = ev.target.closest("[data-cmd]")?.dataset.cmd;
  if (cmd === "open") return invoke("open_main_window");
  if (cmd === "quit") return invoke("quit_app");
  if (cmd === "end-meeting") {
    await invoke("end_meeting_now");
    $("p-status").textContent = "Ending meeting…";
    return;
  }

  const minutes = ev.target.closest("[data-meeting]")?.dataset.meeting;
  if (minutes) {
    await invoke("start_meeting_now", { minutes: Number(minutes) });
    $("p-status").textContent = "Starting meeting…";
    return;
  }

  const allow = ev.target.closest("[data-allow]");
  if (allow) {
    allow.disabled = true;
    try {
      await invoke("meeting_allow", { mac: allow.dataset.allow });
    } catch (e) {
      $("p-status").textContent = String(e);
    }
    render(await invoke("get_snapshot"));
    return;
  }

  const btn = ev.target.closest("[data-mac]");
  if (!btn) return;
  btn.disabled = true;
  try {
    await invoke("set_blocked", { mac: btn.dataset.mac, blocked: btn.dataset.block === "1" });
  } catch (e) {
    $("p-status").textContent = String(e);
  }
  render(await invoke("get_snapshot"));
});

(async () => {
  render(await invoke("get_snapshot"));
  await listen("snapshot", (ev) => render(ev.payload));
  // Devices were just blocked by a meeting: draw attention to the Allow list.
  await listen("meeting-blocked", async () => {
    render(await invoke("get_snapshot"));
    const box = $("p-meeting");
    box.classList.remove("flash");
    void box.offsetWidth;
    box.classList.add("flash");
  });
})();
