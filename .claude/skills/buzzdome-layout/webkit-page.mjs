// WebKitGTK as an engine for `check-layout.mjs`: the engine family of the
// macOS app (WKWebView) and of the app on Linux. It lays some things out
// differently from Chromium (a flex item's basis in a shrink-to-fit parent,
// the system's selects and number boxes), so a screen can be broken on a Mac
// and fine in Chromium.
//
// Needs Linux with `apt-get install webkit2gtk-driver xvfb`: WebKitWebDriver
// drives WebKit's own MiniBrowser. The page it gives has the few methods of
// a Playwright page that the check uses.

import { spawn } from "node:child_process";
import { existsSync, readdirSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";

const LIBS = `/usr/lib/${process.arch === "arm64" ? "aarch64" : "x86_64"}-linux-gnu`;

function miniBrowser() {
  const folder = existsSync(LIBS) && readdirSync(LIBS).find((name) => name.startsWith("webkit2gtk-") && existsSync(`${LIBS}/${name}/MiniBrowser`));
  if (!folder) throw new Error("WebKit's MiniBrowser is missing: apt-get install webkit2gtk-driver xvfb");
  return `${LIBS}/${folder}/MiniBrowser`;
}

const pause = (ms) => new Promise((done) => setTimeout(done, ms));

const freePort = () =>
  new Promise((done) => {
    const server = createServer();
    server.listen(0, "127.0.0.1", () => {
      const { port } = server.address();
      server.close(() => done(port));
    });
  });

export async function launchWebKit() {
  const binary = miniBrowser();
  const port = await freePort();
  // Its own process group, so that the X server and the browser end with it.
  const driver = spawn("xvfb-run", ["-a", "-s", "-screen 0 4000x2400x24", "WebKitWebDriver", `--port=${port}`], { stdio: "ignore", detached: true });
  const stop = () => {
    try {
      process.kill(-driver.pid);
    } catch {
      // Already gone.
    }
  };
  process.on("exit", stop);
  // Node ends without `exit` when a signal stops it.
  for (const signal of ["SIGINT", "SIGTERM"]) process.once(signal, () => process.exit(1));
  const call = async (method, path, body) => {
    const response = await fetch(`http://127.0.0.1:${port}${path}`, { method, body: body && JSON.stringify(body) });
    const { value } = await response.json();
    if (value?.error) throw new Error(`WebKit: ${value.error}: ${value.message}`);
    return value;
  };
  for (let tries = 0; ; tries++) {
    try {
      await call("GET", "/status");
      break;
    } catch (e) {
      if (tries > 50) throw e;
      await pause(200);
    }
  }
  return {
    /** A new window whose page is `viewport` large; the device scale is always 1. */
    async newPage({ viewport }) {
      const { sessionId } = await call("POST", "/session", {
        capabilities: { alwaysMatch: { "webkitgtk:browserOptions": { binary, args: ["--automation"] } } },
      });
      const session = `/session/${sessionId}`;
      const evaluate = (fn, arg) => call("POST", `${session}/execute/sync`, { script: `return (${fn}).apply(null, arguments)`, args: arg === undefined ? [] : [arg] });
      let before = null;
      return {
        evaluate,
        waitForTimeout: pause,
        /** Runs `fn(arg)` before the page's first render: loads the page, runs it, loads the page again. */
        async addInitScript(fn, arg) {
          before = [fn, arg];
        },
        // Page errors are Chromium's to report.
        on() {},
        async goto(url) {
          await call("POST", `${session}/window/rect`, { width: viewport.width, height: viewport.height });
          await call("POST", `${session}/url`, { url });
          // The window's rectangle counts the browser's own bar.
          const inner = await evaluate(() => [innerWidth, innerHeight]);
          await call("POST", `${session}/window/rect`, { width: 2 * viewport.width - inner[0], height: 2 * viewport.height - inner[1] });
          await pause(150);
          const now = await evaluate(() => [innerWidth, innerHeight]);
          if (now[0] !== viewport.width || now[1] !== viewport.height) throw new Error(`WebKit: the page is ${now.join("x")}, not ${viewport.width}x${viewport.height}`);
          if (before) {
            await evaluate(...before);
            await call("POST", `${session}/url`, { url });
          }
        },
        async screenshot({ path }) {
          writeFileSync(path, Buffer.from(await call("GET", `${session}/screenshot`), "base64"));
        },
        close: () => call("DELETE", session),
      };
    },
    async close() {
      stop();
    },
  };
}
