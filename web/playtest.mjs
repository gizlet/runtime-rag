import { chromium } from "playwright";
import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import { extname, join } from "node:path";

const sdk = process.env.GIZLET_INPUT_SDK;
if (!sdk) throw Error("Set GIZLET_INPUT_SDK to gizlet/device-input's web/src");

const templateDir = process.env.RAG_WEB_DIR;
if (!templateDir) throw Error("Set RAG_WEB_DIR to a built rag-*-web directory containing index.html + rag.js + rag.wasm + rom.bin");

const types = {
  ".html": "text/html",
  ".css": "text/css",
  ".js": "text/javascript",
  ".wasm": "application/wasm",
  ".bin": "application/octet-stream",
};

const server = createServer(async (req, res) => {
  const path = new URL(req.url, "http://localhost").pathname;
  const sdkFile = /^\/sdk\/input\/(?:\d+\.\d+\.\d+\/)?([\w.-]+\.js)$/.exec(path)?.[1];
  if (sdkFile) {
    try {
      const body = await readFile(join(sdk, sdkFile === "1.js" ? "index.js" : sdkFile));
      res.writeHead(200, { "Content-Type": "text/javascript", "Access-Control-Allow-Origin": "*" });
      return res.end(body);
    } catch {
      return res.writeHead(404).end();
    }
  }
  const rel = path === "/" || path === "/rag/" ? "index.html" : path.replace(/^\/rag\//, "").replace(/^\//, "");
  if (!rel || rel.includes("..") || !types[extname(rel)]) {
    return res.writeHead(404).end();
  }
  try {
    const bytes = await readFile(join(templateDir, rel));
    res.writeHead(200, { "Content-Type": types[extname(rel)], "Access-Control-Allow-Origin": "*" });
    res.end(bytes);
  } catch {
    res.writeHead(404).end();
  }
});

await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const browser = await chromium.launch({
  args: [
    "--use-gl=angle",
    "--use-angle=swiftshader",
    "--enable-unsafe-swiftshader",
    "--disable-dev-shm-usage",
  ],
});

try {
  const page = await browser.newPage({ viewport: { width: 560, height: 700 }, deviceScaleFactor: 1 });
  const errors = [];
  page.on("crash", () => {
    console.error("[playtest] Renderer crashed!");
  });
  page.on("pageerror", (e) => {
    console.error(`[playtest] pageerror: ${e.stack || e.message}`);
    errors.push(e.message);
  });
  page.on("requestfailed", (req) => {
    console.error(`[playtest] requestfailed: ${req.url()} (${req.failure()?.errorText})`);
  });
  page.on("console", (m) => {
    const t = m.type();
    if (t === "error") {
      console.error(`[playtest] console.error: ${m.text()}`);
      errors.push(m.text());
    } else if (t === "warning") {
      console.error(`[playtest] console.warn: ${m.text()}`);
    }
  });
  await page.goto(`http://127.0.0.1:${server.address().port}/rag/`);
  await page.locator('canvas[data-rag-ready="true"]').waitFor({ timeout: 60_000 });
  await page.waitForTimeout(1000);

  const info = await page.evaluate(() => {
    const c = document.querySelector("canvas");
    return {
      ready: c?.dataset.ragReady,
      core: c?.dataset.core,
      mode: c?.dataset.mode,
      w: c?.width,
      h: c?.height,
    };
  });
  if (info.ready !== "true" || !info.core || info.w < 100 || info.h < 100) {
    throw Error(`Unexpected RAG web canvas state: ${JSON.stringify(info)}`);
  }

  // Reload the page to verify pagehide checkpoint persists auto.state across browser reloads!
  await page.reload();
  await page.locator('canvas[data-rag-ready="true"]').waitFor({ timeout: 60_000 });
  await page.waitForTimeout(500);

  const savedKeys = await page.evaluate(() => {
    const raw = localStorage.getItem("io.gizlet.rag.save.v1");
    return raw ? Object.keys(JSON.parse(raw)) : [];
  });
  if (!savedKeys.includes("/save/states/auto.state")) {
    throw Error(`Browser reload did not persist /save/states/auto.state (got: ${JSON.stringify(savedKeys)})`);
  }

  if (errors.length > 0) {
    throw Error(`Browser console/page errors: ${errors.join("; ")}`);
  }
  console.log(
    `Playwright WebGL2 OK: core=${info.core} mode=${info.mode} canvas=${info.w}x${info.h} auto_resume=persisted`
  );
} finally {
  await browser.close();
  server.close();
}
