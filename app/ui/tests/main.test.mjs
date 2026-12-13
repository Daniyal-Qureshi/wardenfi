import assert from "node:assert/strict";
import { test } from "node:test";
import { EVIL_NAME, device, openPage, settle, snapshot } from "./harness.mjs";

const SCRIPTS = ["common.js", "main.js"];

function backend(fields = {}) {
  return {
    get_rules: [],
    get_meetings: [],
    get_whitelist: [],
    get_log: [],
    get_snapshot: snapshot(),
    ...fields,
  };
}

const rowNames = (page) =>
  [...page.document.querySelectorAll("#devices .name")].map((el) =>
    el.firstChild.textContent.trim(),
  );

test("shows the login form until connected", async () => {
  const page = await openPage(
    "index.html",
    SCRIPTS,
    backend({ get_snapshot: { connected: false, status: "Not logged in", devices: [] } }),
  );
  assert.equal(page.$("login-view").hidden, false);
  assert.equal(page.$("dash-view").hidden, true);
  assert.equal(page.$("login-error").hidden, true);
});

test("logging in sends the form and forgets the typed password", async () => {
  let connected = false;
  const page = await openPage(
    "index.html",
    SCRIPTS,
    backend({
      get_snapshot: () => (connected ? snapshot() : { connected: false, status: "", devices: [] }),
      login: () => {
        connected = true;
      },
    }),
  );
  page.$("username").value = "admin";
  page.$("password").value = "hunter2";
  page.submit(page.$("login-form"));
  await settle();
  const [call] = page.callsTo("login");
  assert.equal(call.args.username, "admin");
  assert.equal(call.args.password, "hunter2");
  assert.equal(page.$("password").value, "");
  assert.equal(page.$("dash-view").hidden, false);
});

test("a failed login shows the router's error", async () => {
  const page = await openPage(
    "index.html",
    SCRIPTS,
    backend({
      get_snapshot: { connected: false, status: "", devices: [] },
      login: () => {
        throw "wrong username or password";
      },
    }),
  );
  page.submit(page.$("login-form"));
  await settle();
  assert.equal(page.$("login-error").hidden, false);
  assert.equal(page.$("login-error").textContent, "wrong username or password");
});

test("lists responding devices first, then silent and offline ones", async () => {
  const page = await openPage("index.html", SCRIPTS, backend());
  assert.deepEqual(rowNames(page), ["phone", "this-mac", "tv", "old-tablet"]);
  assert.equal(page.$("device-count").textContent, "2 online / 4");
  assert.match(page.$("devices").textContent, /Not responding/);
});

test("this computer can't be blocked from the app", async () => {
  const page = await openPage("index.html", SCRIPTS, backend());
  const blockButtons = [...page.document.querySelectorAll('[data-act="block"]')];
  const macs = blockButtons.map((b) => b.dataset.mac);
  assert.ok(!macs.includes("aa:aa:aa:aa:aa:02"));
  assert.ok(macs.includes("aa:aa:aa:aa:aa:01"));
});

test("Block asks the backend to block that device", async () => {
  const page = await openPage("index.html", SCRIPTS, backend({ set_blocked: null }));
  page.document.querySelector('[data-act="block"][data-mac="aa:aa:aa:aa:aa:01"]').click();
  await settle();
  assert.deepEqual(page.callsTo("set_blocked")[0].args, {
    mac: "aa:aa:aa:aa:aa:01",
    blocked: true,
  });
});

test("a refused block is shown in a dialog", async () => {
  const page = await openPage(
    "index.html",
    SCRIPTS,
    backend({
      set_blocked: () => {
        throw "router refused: turn on the MAC filter";
      },
    }),
  );
  page.document.querySelector('[data-act="block"]').click();
  await settle();
  assert.equal(page.$("modal").hidden, false);
  assert.match(page.$("modal-text").textContent, /MAC filter/);
});

test("device names from the network can't inject HTML", async () => {
  const evil = device({ mac: "aa:aa:aa:aa:aa:66", ip: "192.168.100.66", name: EVIL_NAME });
  const page = await openPage(
    "index.html",
    SCRIPTS,
    backend({
      get_snapshot: snapshot({ devices: [evil] }),
      get_log: [{ at: 0, mac: evil.mac, action: EVIL_NAME, reason: EVIL_NAME, ok: true }],
    }),
  );
  await settle();
  assert.equal(page.document.querySelectorAll("img").length, 0);
  assert.equal(page.window.pwned, undefined);
  assert.ok(page.$("devices").textContent.includes(EVIL_NAME), "shown as text");
  assert.ok(page.$("m-devices").textContent.includes(EVIL_NAME), "meeting picker too");
  assert.ok(page.$("log").textContent.includes(EVIL_NAME), "activity log too");
});

test("a new rule converts Mbps to bytes per second", async () => {
  const page = await openPage("index.html", SCRIPTS, backend({ save_rules: null }));
  page.$("r-name").value = "Big downloads";
  page.$("r-metric").value = "down_rate";
  page.$("r-threshold").value = "5";
  page.$("r-for").value = "30";
  page.$("r-action").value = "block";
  page.$("r-duration").value = "10";
  page.submit(page.$("rule-form"));
  await settle();
  const [rule] = page.callsTo("save_rules")[0].args.rules;
  assert.equal(rule.threshold, 625000);
  assert.deepEqual(rule.action, { type: "block" });
  assert.equal(rule.duration_mins, 10);
  assert.match(page.$("rules").textContent, /download ≥ 5\.0 Mbps for 30s → block for 10 min/);
});

test("a meeting needs at least one day", async () => {
  const page = await openPage("index.html", SCRIPTS, backend({ save_meetings: null }));
  page.$("m-name").value = "Standup";
  for (const box of page.$("m-days").querySelectorAll("input")) box.checked = false;
  page.submit(page.$("meeting-form"));
  await settle();
  assert.equal(page.callsTo("save_meetings").length, 0);
  assert.equal(page.$("modal-title").textContent, "Pick a day");
});

test("a meeting is saved with its days, times and devices", async () => {
  const page = await openPage("index.html", SCRIPTS, backend({ save_meetings: null }));
  page.$("m-name").value = "Standup";
  for (const box of page.$("m-days").querySelectorAll("input")) box.checked = box.value === "1";
  page.$("m-start").value = "09:30";
  page.$("m-end").value = "10:00";
  page.$("m-mode").value = "only_selected";
  page.$("m-devices").querySelector('input[value="aa:aa:aa:aa:aa:04"]').checked = true;
  page.submit(page.$("meeting-form"));
  await settle();
  const [meeting] = page.callsTo("save_meetings")[0].args.meetings;
  assert.deepEqual(meeting.days, [1]);
  assert.equal(meeting.start_min, 570);
  assert.equal(meeting.end_min, 600);
  assert.deepEqual(meeting.devices, ["aa:aa:aa:aa:aa:04"]);
  assert.match(page.$("meetings").textContent, /Mon · 09:30–10:00 · blocks 1 selected device/);
});

test("live snapshots from the backend redraw the list", async () => {
  const page = await openPage("index.html", SCRIPTS, backend());
  const blocked = snapshot();
  blocked.devices[0].blocked = true;
  page.listeners.snapshot({ payload: blocked });
  await settle();
  assert.ok(page.document.querySelector('[data-act="unblock"][data-mac="aa:aa:aa:aa:aa:01"]'));
});
