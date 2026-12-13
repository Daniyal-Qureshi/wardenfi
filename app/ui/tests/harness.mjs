// Loads a UI page into a simulated browser (jsdom) with a fake Tauri backend.

import { JSDOM } from "jsdom";
import { readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const UI_DIR = path.join(path.dirname(fileURLToPath(import.meta.url)), "..");

/** Waits for pending promises and timers in the page to run. */
export const settle = () => new Promise((resolve) => setTimeout(resolve, 10));

/**
 * Opens `page` and runs `scripts` in order, as the real page does. Each Tauri
 * command is answered from `responses`: a value, or a function of the
 * arguments (throw from it to make the command fail).
 */
export async function openPage(page, scripts, responses = {}) {
  const html = readFileSync(path.join(UI_DIR, page), "utf8").replace(
    /<script[^>]*><\/script>/g,
    "",
  );
  const dom = new JSDOM(html, { runScripts: "outside-only", url: "http://localhost/" });
  const calls = [];
  const listeners = {};
  dom.window.__TAURI__ = {
    core: {
      invoke: async (command, args) => {
        // Copy into Node's realm so assertions can compare with plain objects.
        calls.push({
          command,
          args: args === undefined ? undefined : JSON.parse(JSON.stringify(args)),
        });
        const response = responses[command];
        return typeof response === "function" ? response(args) : structuredClone(response);
      },
    },
    event: {
      listen: async (name, handler) => {
        listeners[name] = handler;
        return () => {};
      },
    },
  };
  // Scripts, not eval, so top-level `const`s are shared between files like in a browser.
  const context = dom.getInternalVMContext();
  for (const script of scripts) {
    const file = path.join(UI_DIR, script);
    new vm.Script(readFileSync(file, "utf8"), { filename: file }).runInContext(context);
  }
  await settle();
  const document = dom.window.document;
  return {
    window: dom.window,
    document,
    $: (id) => document.getElementById(id),
    calls,
    callsTo: (command) => calls.filter((call) => call.command === command),
    listeners,
    run: (code) => new vm.Script(code).runInContext(context),
    submit: (form) => form.dispatchEvent(new dom.window.Event("submit", { cancelable: true })),
  };
}

export function device(fields) {
  return {
    ip: null,
    link: "wifi24",
    online: true,
    reachable: null,
    down_bytes_per_sec: 0,
    up_bytes_per_sec: 0,
    down_total_bytes: 0,
    up_total_bytes: 0,
    blocked: false,
    speed_limit_kbps: null,
    ...fields,
  };
}

/** A logged-in snapshot: a phone, this computer, an offline tablet and a TV that's off. */
export function snapshot(fields = {}) {
  return {
    connected: true,
    status: "Connected",
    brand: "huawei",
    capabilities: { live_speed: false, totals: false, block: true, speed_limit: false },
    this_ip: "192.168.100.5",
    meeting: null,
    devices: [
      device({ mac: "aa:aa:aa:aa:aa:01", ip: "192.168.100.10", name: "phone" }),
      device({ mac: "aa:aa:aa:aa:aa:02", ip: "192.168.100.5", name: "this-mac" }),
      device({ mac: "aa:aa:aa:aa:aa:03", name: "old-tablet", online: false }),
      device({ mac: "aa:aa:aa:aa:aa:04", ip: "192.168.100.30", name: "tv", reachable: false }),
    ],
    ...fields,
  };
}

/** A host name an attacker on the WiFi could pick to inject HTML. */
export const EVIL_NAME = '<img src=x onerror="window.pwned=1">';
