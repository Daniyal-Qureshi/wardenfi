// Helpers shared by the full window (main.js) and the menu-bar panel (panel.js).
/* exported invoke, listen, $, rate, bytes, esc, setNickname, displayName, isUp, NOT_RESPONDING */

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);

// Speeds in bits per second, like routers and ISPs show them.
function rate(bytesPerSec) {
  const bits = bytesPerSec * 8;
  if (bits >= 1e6) return (bits / 1e6).toFixed(1) + " Mbps";
  if (bits >= 1e3) return (bits / 1e3).toFixed(0) + " kbps";
  return bits.toFixed(0) + " bps";
}

function bytes(n) {
  if (n >= 1e9) return (n / 1e9).toFixed(2) + " GB";
  if (n >= 1e6) return (n / 1e6).toFixed(1) + " MB";
  if (n >= 1e3) return (n / 1e3).toFixed(0) + " KB";
  return n + " B";
}

// Escape text before putting it into HTML; device names come from the network.
function esc(s) {
  return String(s).replace(
    /[&<>"']/g,
    (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c],
  );
}

// Nicknames live in localStorage, which both windows share.
function loadNicknames() {
  return JSON.parse(localStorage.getItem("nicknames") || "{}");
}

function setNickname(mac, name) {
  const nicknames = loadNicknames();
  if (name) nicknames[mac] = name;
  else delete nicknames[mac];
  localStorage.setItem("nicknames", JSON.stringify(nicknames));
}

function displayName(d) {
  return loadNicknames()[d.mac] || d.name || d.mac;
}

// The router keeps turned-off devices "online" for minutes; trust the app's own check.
const isUp = (d) => d.online && d.reachable !== false;
const NOT_RESPONDING =
  "The router still lists this device, but it doesn't answer. It's probably turned off or asleep. The router updates its list after a few minutes.";
