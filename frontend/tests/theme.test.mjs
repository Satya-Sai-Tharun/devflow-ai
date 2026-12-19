import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { expect, test } from "vitest";

const source = readFileSync(new URL("../public/theme.js", import.meta.url), "utf8");

function load({ stored = null, systemDark = false, broken = false } = {}) {
  const classes = new Set();
  const listeners = [];
  const media = { matches: systemDark, addEventListener: (_, fn) => listeners.push(fn) };
  const fail = () => {
    if (broken) throw new Error("blocked");
  };
  const window = {
    matchMedia: () => media,
    localStorage: { getItem: () => (fail(), stored), setItem: (_, value) => (fail(), (stored = value)) },
    document: {
      documentElement: { classList: { toggle: (name, on) => (on ? classes.add(name) : classes.delete(name)) } },
    },
  };
  window.window = window;
  runInNewContext(source, window);
  return {
    dark: () => classes.has("dark"),
    theme: window.devflowTheme,
    stored: () => stored,
    system(value) {
      media.matches = value;
      listeners.forEach((fn) => fn());
    },
  };
}

test("a stored choice wins over the system", () => {
  expect(load({ stored: "dark" }).dark()).toBe(true);
  expect(load({ stored: "light", systemDark: true }).dark()).toBe(false);
});

test("no choice, a bad one or blocked storage follows the system", () => {
  expect(load({ systemDark: true }).dark()).toBe(true);
  expect(load({ stored: "purple", systemDark: true }).dark()).toBe(true);
  expect(load({ broken: true, systemDark: true }).dark()).toBe(true);
  expect(load({ broken: true }).dark()).toBe(false);
});

test("set applies and stores, and works when storage is blocked", () => {
  const page = load();
  page.theme.set("dark");
  expect([page.dark(), page.stored(), page.theme.get()]).toEqual([true, "dark", "dark"]);
  const blocked = load({ broken: true });
  blocked.theme.set("dark");
  expect(blocked.dark()).toBe(true);
});

test("a system change applies only under system", () => {
  const following = load();
  following.system(true);
  expect(following.dark()).toBe(true);
  const pinned = load({ stored: "light" });
  pinned.system(true);
  expect(pinned.dark()).toBe(false);
});
