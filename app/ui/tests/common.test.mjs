import assert from "node:assert/strict";
import { test } from "node:test";
import { device, openPage } from "./harness.mjs";

const page = () => openPage("panel.html", ["common.js"]);

test("rate shows bits per second like routers do", async () => {
  const { run } = await page();
  assert.equal(run("rate(100)"), "800 bps");
  assert.equal(run("rate(1000)"), "8 kbps");
  assert.equal(run("rate(125000)"), "1.0 Mbps");
});

test("bytes picks a readable unit", async () => {
  const { run } = await page();
  assert.equal(run("bytes(512)"), "512 B");
  assert.equal(run("bytes(2500)"), "3 KB");
  assert.equal(run("bytes(1500000)"), "1.5 MB");
  assert.equal(run("bytes(1250000000)"), "1.25 GB");
});

test("esc neutralises every HTML special character", async () => {
  const { run } = await page();
  assert.equal(
    run(`esc("<a href='x'>&\\"</a>")`),
    "&lt;a href=&#39;x&#39;&gt;&amp;&quot;&lt;/a&gt;",
  );
  assert.equal(run("esc(42)"), "42");
});

test("nicknames win over router names and can be cleared", async () => {
  const { run, window } = await page();
  window.dev = device({ mac: "aa:aa:aa:aa:aa:01", name: "android-1234" });
  assert.equal(run("displayName(dev)"), "android-1234");
  run('setNickname("aa:aa:aa:aa:aa:01", "Sara\'s phone")');
  assert.equal(run("displayName(dev)"), "Sara's phone");
  run('setNickname("aa:aa:aa:aa:aa:01", "")');
  assert.equal(run("displayName(dev)"), "android-1234");
  window.dev = device({ mac: "aa:aa:aa:aa:aa:09", name: "" });
  assert.equal(run("displayName(dev)"), "aa:aa:aa:aa:aa:09");
});

test("isUp trusts the app's own check over the router", async () => {
  const { run, window } = await page();
  window.devices = [
    device({ online: true, reachable: null }),
    device({ online: true, reachable: true }),
    device({ online: true, reachable: false }),
    device({ online: false, reachable: true }),
  ];
  assert.deepEqual(Array.from(run("devices.map(isUp)")), [true, true, false, false]);
});
