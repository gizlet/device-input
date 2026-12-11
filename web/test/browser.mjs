// Drives a host page and a sandboxed game frame in Chromium, Firefox and
// WebKit: keys, taps, gamepads, a changed mapping, text and isolation.
// Run `npx playwright install chromium firefox webkit` first.
import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import { extname, join, normalize } from "node:path";
import assert from "node:assert/strict";
import { chromium, firefox, webkit } from "playwright";

const root = new URL("..", import.meta.url).pathname;
const types = { ".js": "text/javascript", ".html": "text/html", ".json": "application/json" };
const server = createServer(async (req, res) => {
  const path = normalize(decodeURIComponent(new URL(req.url, "http://x").pathname));
  try {
    const body = await readFile(join(root, path));
    // The game frame's origin is opaque, so its module loads are CORS requests.
    res.writeHead(200, { "content-type": types[extname(path)] ?? "application/octet-stream", "access-control-allow-origin": "*" });
    res.end(body);
  } catch {
    res.writeHead(404).end();
  }
}).listen(0, "127.0.0.1");
await new Promise((r) => server.once("listening", r));
const base = `http://127.0.0.1:${server.address().port}`;

const UP = 1 << 0, DOWN = 1 << 1, A = 1 << 4, B = 1 << 5, SELECT = 1 << 12, START = 1 << 13;
const only = process.argv.slice(2);
let failed = false;

for (const [name, type] of [["chromium", chromium], ["firefox", firefox], ["webkit", webkit]]) {
  if (only.length && !only.includes(name)) continue;
  const browser = await type.launch();
  const page = await browser.newPage();
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  // A fake standard gamepad the test can press.
  await page.addInitScript(() => {
    window.rumbleLog = [];
    window.fakePad = {
      buttons: Array.from({ length: 17 }, () => ({ pressed: false, value: 0 })),
      axes: [0, 0, 0, 0],
      mapping: "standard",
      connected: true,
    };
    window.padOn = false;
    navigator.getGamepads = () => (window.padOn ? [window.fakePad] : []);
    window.addEventListener("message", (event) => { if (event.data?.test) window.seen = event.data.test; });
  });
  const seen = () => page.evaluate(() => window.seen);
  const settle = () => page.waitForTimeout(120);
  const reset = async () => { await page.evaluate(() => document.getElementById("game").contentWindow.postMessage({ test: "reset" }, "*")); await settle(); };
  const step = async (label, fn) => {
    try { await fn(); console.log(`  ✔ ${label}`); } catch (e) { failed = true; console.log(`  ✘ ${label}: ${e.message}`); }
  };
  console.log(name);
  await page.goto(`${base}/test/fixtures/host.html`);
  await page.waitForFunction(() => window.ready && window.seen);
  await page.mouse.click(600, 500);

  await step("the game is hosted and isolated from cookies and storage", async () => {
    const s = await seen();
    assert.equal(s.hosted, true);
    assert.match(String(s.cookie), /^(blocked|)/);
    assert.ok(!String(s.cookie).includes("secret"));
    assert.match(s.storage, /^blocked/);
  });
  await step("the player hands the game its saves and keeps what it writes", async () => {
    assert.equal((await seen()).restored, "level 3");
    assert.deepEqual(await page.evaluate(() => window.saved), { "game.progress": "level 3", "game.best": "42" });
  });
    await step("K holds A", async () => {
    await page.keyboard.down("KeyK"); await settle();
    assert.equal((await seen()).bits & A, A);
    await page.keyboard.up("KeyK"); await settle();
    assert.equal((await seen()).bits & A, 0);
  });
  await step("a tap shorter than a frame still presses", async () => {
    await reset();
    await page.evaluate(() => {
      window.dispatchEvent(new KeyboardEvent("keydown", { code: "KeyJ", key: "j", bubbles: true }));
      window.dispatchEvent(new KeyboardEvent("keyup", { code: "KeyJ", key: "j", bubbles: true }));
    });
    await settle();
    assert.equal((await seen()).presses & B, B);
  });
  await step("O is Select and P is Start", async () => {
    await page.keyboard.down("KeyO"); await page.keyboard.down("KeyP"); await settle();
    assert.equal((await seen()).bits & (SELECT | START), SELECT | START);
    await page.keyboard.up("KeyO"); await page.keyboard.up("KeyP"); await settle();
  });
  await step("Escape and Tab press nothing and are not taken from the browser", async () => {
    const prevented = await page.evaluate(() => ["Escape", "Tab"].map((code) => {
      const e = new KeyboardEvent("keydown", { code, key: code, bubbles: true, cancelable: true });
      window.dispatchEvent(e);
      return e.defaultPrevented;
    }));
    assert.deepEqual(prevented, [false, false]);
    await page.evaluate(() => ["Escape", "Tab"].forEach((code) => window.dispatchEvent(new KeyboardEvent("keyup", { code, key: code }))));
    await settle();
    assert.equal((await seen()).bits, 0);
  });
  await step("Ctrl and ⌘ combinations pass through", async () => {
    const prevented = await page.evaluate(() => [{ ctrlKey: true }, { metaKey: true }].map((mod) => {
      const e = new KeyboardEvent("keydown", { code: "KeyK", key: "k", bubbles: true, cancelable: true, ...mod });
      window.dispatchEvent(e);
      return e.defaultPrevented;
    }));
    assert.deepEqual(prevented, [false, false]);
    await settle();
    assert.equal((await seen()).bits & A, 0);
  });
  await step("a key released while Ctrl is held is released", async () => {
    await page.keyboard.down("KeyK"); await settle();
    assert.equal((await seen()).bits & A, A);
    await page.keyboard.down("Control");
    await page.keyboard.up("KeyK");
    await page.keyboard.up("Control"); await settle();
    assert.equal((await seen()).bits & A, 0);
  });
  await step("Space does not scroll and presses A", async () => {
    const prevented = await page.evaluate(() => {
      const e = new KeyboardEvent("keydown", { code: "Space", key: " ", bubbles: true, cancelable: true });
      window.dispatchEvent(e);
      window.dispatchEvent(new KeyboardEvent("keyup", { code: "Space", key: " " }));
      return e.defaultPrevented;
    });
    assert.equal(prevented, true);
  });
  await step("the gamepad's right face button is A, bottom is B, and L2 is analog", async () => {
    await page.evaluate(() => { window.padOn = true; window.fakePad.buttons[1].pressed = true; window.fakePad.buttons[6].value = 0.75; });
    await settle();
    let s = await seen();
    assert.equal(s.bits & (A | B), A);
    assert.ok(Math.abs(s.l2 - 0.75) < 1e-6);
    await page.evaluate(() => { window.fakePad.buttons[1].pressed = false; window.fakePad.buttons[0].pressed = true; window.fakePad.buttons[6].value = 0; });
    await settle();
    s = await seen();
    assert.equal(s.bits & (A | B), B);
    await page.evaluate(() => { window.fakePad.buttons[0].pressed = false; });
  });
  await step("pulling a trigger is a press", async () => {
    await reset();
    await page.evaluate(() => { window.padOn = true; window.fakePad.buttons[7].value = 1; });
    await settle();
    assert.equal((await seen()).presses & (1 << 11), 1 << 11);
    await page.evaluate(() => { window.fakePad.buttons[7].value = 0; window.padOn = false; });
    await settle();
  });
    await step("the left stick follows the dead zone", async () => {
    await page.evaluate(() => { window.padOn = true; window.fakePad.axes[1] = 0.1; });
    await settle();
    assert.deepEqual((await seen()).left, [0, 0]);
    await page.evaluate(() => { window.fakePad.axes[1] = 1; });
    await settle();
    assert.ok(Math.abs((await seen()).left[1] - 1) < 1e-6);
    await page.evaluate(() => { window.fakePad.axes[1] = 0; window.padOn = false; });
    await settle();
  });
  await step("a changed mapping applies: K moved to B", async () => {
    await page.evaluate(() => window.host.setConfig({ version: 1, keyboard: { a: ["Space", "Enter"], b: ["Backspace", "KeyJ", "KeyK"] } }));
    await page.keyboard.down("KeyK"); await settle();
    assert.equal((await seen()).bits & (A | B), B);
    await page.keyboard.up("KeyK");
    await page.keyboard.down("Enter"); await settle();
    assert.equal((await seen()).bits & (A | B), A);
    await page.keyboard.up("Enter");
    await page.evaluate(() => window.host.setConfig(null));
  });
  await step("on-screen buttons press, and a quick tap counts", async () => {
    await reset();
    await page.evaluate(() => { window.host.press("touch-1", "down"); window.host.release("touch-1"); });
    await settle();
    assert.equal((await seen()).presses & DOWN, DOWN);
    // An on-screen trigger is a trigger pulled all the way.
    await page.evaluate(() => window.host.press("touch-2", "r2"));
    await settle();
    assert.equal((await seen()).r2, 1);
    await page.evaluate(() => window.host.release("touch-2"));
    await settle();
    assert.equal((await seen()).r2, 0);
  });
  await step("setTextMode is a harmless no-op and nextChar returns empty", async () => {
    await reset();
    await page.evaluate(() => document.getElementById("game").contentWindow.postMessage({ test: "text", on: true }, "*"));
    await settle();
    await page.keyboard.down("KeyK"); await settle();
    let s = await seen();
    assert.equal(s.bits & A, A);
    assert.equal(s.chars, "");
    assert.equal(s.keyboardIsGamepad, true);
    await page.keyboard.up("KeyK");
    await page.evaluate(() => document.getElementById("game").contentWindow.postMessage({ test: "text", on: false }, "*"));
    await settle();
  });
  await step("IME composition (isComposing: true) still triggers bound keys", async () => {
    await reset();
    const prevented = await page.evaluate(() => ["KeyK", "KeyW"].map((code) => {
      const e = new KeyboardEvent("keydown", { code, key: "Process", isComposing: true, bubbles: true, cancelable: true });
      window.dispatchEvent(e);
      return e.defaultPrevented;
    }));
    assert.deepEqual(prevented, [true, true]);
    await settle();
    assert.equal((await seen()).bits & (A | UP), A | UP);
    await page.evaluate(() => ["KeyK", "KeyW"].forEach((code) => window.dispatchEvent(new KeyboardEvent("keyup", { code, key: "Process", isComposing: true, bubbles: true }))));
    await settle();
    assert.equal((await seen()).bits & (A | UP), 0);
  });
  await step("connecting a gamepad clears held keys and switches keyboard to pure text", async () => {
    await reset();
    await page.keyboard.down("KeyK"); await settle();
    assert.equal((await seen()).bits & A, A);
    assert.equal((await seen()).keyboardIsGamepad, true);

    await page.evaluate(() => { window.padOn = true; });
    await settle();
    let s = await seen();
    assert.equal(s.keyboardIsGamepad, false);
    assert.equal(s.bits & A, 0, "held key is released when gamepad connects");

    const prevented = await page.evaluate(() => {
      const e = new KeyboardEvent("keydown", { code: "KeyJ", key: "j", bubbles: true, cancelable: true });
      window.dispatchEvent(e);
      return e.defaultPrevented;
    });
    assert.equal(prevented, false);
    await settle();
    assert.equal((await seen()).bits & B, 0);
    await page.evaluate(() => window.dispatchEvent(new KeyboardEvent("keyup", { code: "KeyJ", key: "j", bubbles: true })));

    // allowKeyboardWithPad keeps keyboard mapping active even when a gamepad is present.
    const allowedWithPad = await page.evaluate(async () => {
      let seenButtons = 0;
      const h = window.createHost({ allowKeyboardWithPad: true, onState: (st) => { seenButtons = st.buttons; } });
      window.dispatchEvent(new KeyboardEvent("keydown", { code: "KeyJ", key: "j", bubbles: true }));
      await new Promise((r) => setTimeout(r, 80));
      const downBits = seenButtons;
      window.dispatchEvent(new KeyboardEvent("keyup", { code: "KeyJ", key: "j", bubbles: true }));
      h.stop();
      return downBits;
    });
    assert.equal(allowedWithPad & B, B);

    await page.keyboard.up("KeyK");
    await page.evaluate(() => { window.padOn = false; });
    await settle();
    assert.equal((await seen()).keyboardIsGamepad, true);
  });
  await step("typing inside a host page input is not intercepted", async () => {
    await page.focus("#host-input");
    await page.keyboard.type("kw");
    await settle();
    assert.equal(await page.inputValue("#host-input"), "kw");
    assert.equal((await seen()).bits & (A | UP), 0);
    await page.evaluate(() => document.getElementById("host-input").blur());
    await page.mouse.click(600, 500);
    await settle();
  });
  await step("the game sees whether the player is in front, though its frame never has the focus", async () => {
    await page.evaluate(() => window.focus());
    await settle();
    assert.equal((await seen()).active, true);
    await page.evaluate(() => { Object.defineProperty(document, "hidden", { value: true, configurable: true }); });
    await page.waitForTimeout(250);
    assert.equal((await seen()).active, false);
    await page.evaluate(() => { delete document.hidden; });
    await settle();
  });
    await step("blurring the window releases everything", async () => {
    await page.keyboard.down("KeyK"); await settle();
    await page.evaluate(() => window.dispatchEvent(new Event("blur")));
    await settle();
    assert.equal((await seen()).bits & A, 0);
    await page.keyboard.up("KeyK");
  });
  await step("on its own, the game reads the keyboard itself", async () => {
    const solo = await browser.newPage();
    await solo.goto(`${base}/test/fixtures/guest.html`);
    await solo.waitForFunction(() => window.seen);
    await solo.mouse.click(300, 300);
    await solo.keyboard.down("KeyK");
    await solo.waitForTimeout(120);
    const s = await solo.evaluate(() => window.seen);
    assert.equal(s.hosted, false);
    assert.equal(s.bits & A, A);
    await solo.close();
  });
  await step("rumble capabilities, play, stop, LED no-ops, and auto-stop on blur/visibility/disconnect", async () => {
    assert.deepEqual((await seen()).caps, { rumble: false, ledCount: 0 });
    await page.evaluate(() => {
      window.rumbleLog = [];
      window.fakePad.vibrationActuator = {
        effects: ["dual-rumble"],
        playEffect(type, params) { window.rumbleLog.push(["play", type, params]); return Promise.resolve("complete"); },
        reset() { window.rumbleLog.push(["reset"]); return Promise.resolve("complete"); },
      };
      window.padOn = true;
    });
    await settle();
    assert.deepEqual((await seen()).caps, { rumble: true, ledCount: 0 });

    await page.evaluate(() => {
      document.getElementById("game").contentWindow.postMessage({ test: "rumble", strong: 0.75, weak: 0.25, durationMs: 300 }, "*");
      document.getElementById("game").contentWindow.postMessage({ test: "leds" }, "*");
    });
    await settle();
    assert.equal((await seen()).ledsOk, true);
    let log = await page.evaluate(() => window.rumbleLog);
    assert.deepEqual(log, [["play", "dual-rumble", { startDelay: 0, duration: 300, strongMagnitude: 0.75, weakMagnitude: 0.25 }]]);

    await page.evaluate(() => {
      window.rumbleLog = [];
      document.getElementById("game").contentWindow.postMessage({ test: "stopRumble" }, "*");
    });
    await settle();
    assert.deepEqual(await page.evaluate(() => window.rumbleLog), [["reset"]]);

    // Auto-stop on blur
    await page.evaluate(() => {
      window.rumbleLog = [];
      document.getElementById("game").contentWindow.postMessage({ test: "rumble", strong: 1, weak: 0.5, durationMs: 400 }, "*");
    });
    await settle();
    await page.evaluate(() => { window.rumbleLog = []; window.dispatchEvent(new Event("blur")); });
    await settle();
    assert.deepEqual(await page.evaluate(() => window.rumbleLog), [["reset"]]);

    // Auto-stop on visibilitychange (hidden)
    await page.evaluate(() => {
      window.rumbleLog = [];
      document.getElementById("game").contentWindow.postMessage({ test: "rumble", strong: 0.6, weak: 0.3, durationMs: 400 }, "*");
    });
    await settle();
    await page.evaluate(() => {
      window.rumbleLog = [];
      Object.defineProperty(document, "hidden", { value: true, configurable: true });
      document.dispatchEvent(new Event("visibilitychange"));
    });
    await settle();
    assert.deepEqual(await page.evaluate(() => window.rumbleLog), [["reset"]]);
    await page.evaluate(() => { delete document.hidden; });
    await settle();

    // Auto-stop when frame disconnects / host stops
    await page.evaluate(() => {
      window.rumbleLog = [];
      document.getElementById("game").contentWindow.postMessage({ test: "rumble", strong: 0.5, weak: 0.5, durationMs: 400 }, "*");
    });
    await settle();
    await page.evaluate(() => {
      window.rumbleLog = [];
      document.getElementById("game").remove();
    });
    await settle();
    assert.deepEqual(await page.evaluate(() => window.rumbleLog), [["reset"]]);
    await page.evaluate(() => { window.host.stop(); window.padOn = false; });

    // Standalone guest page reads capabilities and triggers rumble without host
    const solo = await browser.newPage();
    await solo.addInitScript(() => {
      window.soloLog = [];
      window.soloPad = {
        buttons: Array.from({ length: 17 }, () => ({ pressed: false, value: 0 })),
        axes: [0, 0, 0, 0],
        mapping: "standard",
        connected: true,
        vibrationActuator: {
          effects: ["dual-rumble"],
          playEffect(type, params) { window.soloLog.push(["play", type, params]); return Promise.resolve("complete"); },
          reset() { window.soloLog.push(["reset"]); return Promise.resolve("complete"); },
        },
      };
      navigator.getGamepads = () => [window.soloPad];
    });
    await solo.goto(`${base}/test/fixtures/guest.html`);
    await solo.waitForFunction(() => window.seen);
    assert.deepEqual(await solo.evaluate(() => window.seen.caps), { rumble: true, ledCount: 0 });
    await solo.evaluate(() => {
      window.gizletInput.rumble(0.5, 0.25, 150);
      window.gizletInput.stopRumble();
      window.gizletInput.setLed(1, 2, 3);
      window.gizletInput.setLedZone(0, 1, 2, 3);
      window.gizletInput.clearLeds();
    });
    assert.deepEqual(await solo.evaluate(() => window.soloLog), [
      ["play", "dual-rumble", { startDelay: 0, duration: 150, strongMagnitude: 0.5, weakMagnitude: 0.25 }],
      ["reset"],
    ]);
    await solo.close();
  });
  await step("no page errors", async () => assert.deepEqual(errors, []));
  await browser.close();
}
server.close();
process.exit(failed ? 1 : 0);
