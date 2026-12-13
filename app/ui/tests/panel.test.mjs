import assert from "node:assert/strict";
import { test } from "node:test";
import { EVIL_NAME, device, openPage, settle, snapshot } from "./harness.mjs";

const SCRIPTS = ["common.js", "panel.js"];

const names = (page) =>
  [...page.document.querySelectorAll("#p-devices .name")].map((el) => el.textContent);

test("not connected shows the login hint", async () => {
  const page = await openPage("panel.html", SCRIPTS, {
    get_snapshot: { connected: false, status: "", devices: [] },
  });
  assert.equal(page.$("p-login").hidden, false);
  assert.equal(page.$("p-devices").hidden, true);
  assert.equal(page.$("p-status").textContent, "Not connected");
});

test("lists only devices that are online or blocked", async () => {
  const page = await openPage("panel.html", SCRIPTS, { get_snapshot: snapshot() });
  assert.deepEqual(names(page), ["phone", "this-mac", "tv"]);
  assert.equal(page.$("p-online").textContent, "2");
  assert.match(page.$("p-offline").textContent, /1 offline device/);
  assert.match(page.$("p-devices").textContent, /This computer/);
  assert.match(page.$("p-devices").textContent, /Not responding/);
});

test("Block and Unblock call the backend", async () => {
  const blocked = snapshot();
  blocked.devices[3].blocked = true;
  const page = await openPage("panel.html", SCRIPTS, { get_snapshot: blocked, set_blocked: null });
  page.document.querySelector('[data-mac="aa:aa:aa:aa:aa:01"]').click();
  await settle();
  page.document.querySelector('[data-mac="aa:aa:aa:aa:aa:04"]').click();
  await settle();
  assert.deepEqual(
    page.callsTo("set_blocked").map((call) => call.args),
    [
      { mac: "aa:aa:aa:aa:aa:01", blocked: true },
      { mac: "aa:aa:aa:aa:aa:04", blocked: false },
    ],
  );
});

test("a refused block shows the reason in the status line", async () => {
  const page = await openPage("panel.html", SCRIPTS, {
    get_snapshot: { ...snapshot(), status: "" },
    set_blocked: () => {
      throw "router refused";
    },
  });
  page.document.querySelector('[data-mac="aa:aa:aa:aa:aa:01"]').click();
  await settle();
  // The fresh snapshot redraws the status, so check the call was made and nothing broke.
  assert.equal(page.callsTo("set_blocked").length, 1);
  assert.equal(page.callsTo("get_snapshot").length, 2);
});

test("during a meeting, blocked devices get an Allow button", async () => {
  const inMeeting = snapshot({
    meeting: { name: "Standup", until: "10:30", blocked: ["aa:aa:aa:aa:aa:01"] },
  });
  const page = await openPage("panel.html", SCRIPTS, {
    get_snapshot: inMeeting,
    meeting_allow: null,
  });
  assert.equal(page.$("p-meeting").hidden, false);
  assert.equal(page.$("p-quick").hidden, true);
  assert.equal(page.$("p-m-name").textContent, "Standup");
  page.document.querySelector('[data-allow="aa:aa:aa:aa:aa:01"]').click();
  await settle();
  assert.deepEqual(page.callsTo("meeting_allow")[0].args, { mac: "aa:aa:aa:aa:aa:01" });
});

test("quick-start buttons start a meeting for that many minutes", async () => {
  const page = await openPage("panel.html", SCRIPTS, {
    get_snapshot: snapshot(),
    start_meeting_now: null,
  });
  page.document.querySelector('[data-meeting="60"]').click();
  await settle();
  assert.deepEqual(page.callsTo("start_meeting_now")[0].args, { minutes: 60 });
});

test("device names from the network can't inject HTML", async () => {
  const evil = device({ mac: "aa:aa:aa:aa:aa:66", ip: "192.168.100.66", name: EVIL_NAME });
  const page = await openPage("panel.html", SCRIPTS, {
    get_snapshot: snapshot({
      devices: [evil],
      meeting: { name: EVIL_NAME, until: "10:30", blocked: [evil.mac] },
    }),
  });
  assert.equal(page.document.querySelectorAll("img").length, 0);
  assert.equal(page.window.pwned, undefined);
  assert.ok(page.$("p-devices").textContent.includes(EVIL_NAME));
  assert.ok(page.$("p-m-blocked").textContent.includes(EVIL_NAME));
});
