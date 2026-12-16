import { chromium } from "playwright";
import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import { readFileSync } from "node:fs";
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

function makeVariantRom(origBytes) {
  const alt = new Uint8Array(origBytes);
  // iNES (NES)
  if (alt.length >= 64 && alt[0] === 0x4e && alt[1] === 0x45 && alt[2] === 0x53 && alt[3] === 0x1a) {
    alt[48] ^= 0xff;
    return alt;
  }
  // GBA (fixed value 0x96 at 0xB2, complement checksum at 0xBD over 0xA0..0xBD)
  if (alt.length >= 0xc0 && alt[0xb2] === 0x96) {
    alt[0xa0] ^= 0x01;
    let sum = 0;
    for (let i = 0xa0; i < 0xbd; i++) sum = (sum + alt[i]) & 0xff;
    alt[0xbd] = (-(sum + 0x19)) & 0xff;
    return alt;
  }
  // GB / GBC (header complement checksum at 0x14D over 0x134..0x14D)
  if (alt.length >= 0x150) {
    alt[0x134] ^= 0x01;
    let check = 0;
    for (let i = 0x134; i < 0x14d; i++) check = (check - alt[i] - 1) & 0xff;
    alt[0x14d] = check;
    return alt;
  }
  alt[alt.length - 1] ^= 0xff;
  return alt;
}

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
  if (rel === "rom2.bin") {
    try {
      const orig = await readFile(join(templateDir, "rom.bin"));
      res.writeHead(200, { "Content-Type": "application/octet-stream", "Access-Control-Allow-Origin": "*" });
      return res.end(makeVariantRom(orig));
    } catch {
      return res.writeHead(404).end();
    }
  }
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
const chromeLog = join(templateDir, "chromium.log");
const extraArgs = process.env.RAG_JS_FLAGS ? [`--js-flags=${process.env.RAG_JS_FLAGS}`] : [];
const browser = await chromium.launch({
  args: [
    "--use-gl=angle",
    "--use-angle=swiftshader",
    "--enable-unsafe-swiftshader",
    "--disable-dev-shm-usage",
    "--enable-logging",
    "--v=0",
    ...extraArgs,
  ],
  env: {
    ...process.env,
    CHROME_LOG_FILE: chromeLog,
  },
});

try {
  const page = await browser.newPage({ viewport: { width: 560, height: 700 }, deviceScaleFactor: 1 });
  const errors = [];
  const recentLogs = [];
  const pushLog = (line) => {
    recentLogs.push(line);
    if (recentLogs.length > 40) recentLogs.shift();
  };
  page.on("crash", () => {
    console.error("[playtest] Renderer crashed! Recent browser console:");
    for (const line of recentLogs) console.error(`  ${line}`);
    try {
      const logTxt = readFileSync(chromeLog, "utf8");
      const tail = logTxt.trim().split("\n").slice(-50).join("\n");
      if (tail) console.error(`[playtest] Chromium log tail:\n${tail}`);
    } catch {}
  });
  page.on("pageerror", (e) => {
    console.error(`[playtest] pageerror: ${e.stack || e.message}`);
    errors.push(e.message);
  });
  page.on("requestfailed", (req) => {
    const msg = `requestfailed: ${req.url()} (${req.failure()?.errorText})`;
    pushLog(msg);
    console.error(`[playtest] ${msg}`);
  });
  page.on("console", (m) => {
    const t = m.type();
    pushLog(`${t}: ${m.text()}`);
    if (t === "error") {
      console.error(`[playtest] console.error: ${m.text()}`);
      errors.push(m.text());
    } else if (t === "warning") {
      console.error(`[playtest] console.warn: ${m.text()}`);
    } else if (m.text().includes("[rag-diag]")) {
      console.error(`[playtest] ${m.text()}`);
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
      romId: c?.dataset.romId,
      w: c?.width,
      h: c?.height,
    };
  });
  if (info.ready !== "true" || !info.core || !info.romId || info.w < 100 || info.h < 100) {
    throw Error(`Unexpected RAG web canvas state: ${JSON.stringify(info)}`);
  }

  // 1. Reload the same ROM and verify pagehide checkpoint persisted auto.state under its ROM-scoped key.
  await page.reload();
  await page.locator('canvas[data-rag-ready="true"]').waitFor({ timeout: 60_000 });
  await page.waitForTimeout(500);

  const rom1Key = `io.gizlet.rag.save.v2.${info.romId}`;
  const rom1Saved = await page.evaluate((k) => localStorage.getItem(k), rom1Key);
  const rom1Files = rom1Saved ? Object.keys(JSON.parse(rom1Saved)) : [];
  if (!rom1Files.includes("/save/states/auto.state")) {
    throw Error(`Browser reload did not persist /save/states/auto.state under ${rom1Key} (got: ${JSON.stringify(rom1Files)})`);
  }

  // 2. Switch to a distinct second ROM on the same origin (?rom=./rom2.bin) and verify zero save collision.
  // Inject a sentinel entry into ROM 1's bundle after navigating away from ROM 1 (or right before loading ROM 2)
  // so we verify ROM 2 neither loads ROM 1's saves nor overwrites ROM 1's storage key.
  await page.goto(`http://127.0.0.1:${server.address().port}/rag/?rom=./rom2.bin`);
  await page.locator('canvas[data-rag-ready="true"]').waitFor({ timeout: 60_000 });
  const rom1SnapshotBeforeRom2Save = await page.evaluate((k1) => {
    const raw = localStorage.getItem(k1);
    const bundle = raw ? JSON.parse(raw) : {};
    bundle["/save/rom1-sentinel.txt"] = btoa("rom1-only");
    const updated = JSON.stringify(bundle);
    localStorage.setItem(k1, updated);
    return updated;
  }, rom1Key);
  await page.waitForTimeout(800);
  await page.reload();
  await page.locator('canvas[data-rag-ready="true"]').waitFor({ timeout: 60_000 });

  const rom2State = await page.evaluate((k1) => {
    const rom2Id = document.querySelector("canvas")?.dataset.romId;
    const k2 = rom2Id ? `io.gizlet.rag.save.v2.${rom2Id}` : null;
    const raw2 = k2 ? localStorage.getItem(k2) : null;
    return {
      rom2Id,
      rom2Files: raw2 ? Object.keys(JSON.parse(raw2)) : [],
      rom1StillRaw: localStorage.getItem(k1),
    };
  }, rom1Key);
  if (!rom2State.rom2Id || rom2State.rom2Id === info.romId) {
    throw Error(`Distinct ROMs collided on romId: ${info.romId} vs ${rom2State.rom2Id}`);
  }
  if (!rom2State.rom2Files.includes("/save/states/auto.state")) {
    throw Error(`Second ROM did not persist /save/states/auto.state (got: ${JSON.stringify(rom2State.rom2Files)})`);
  }
  if (rom2State.rom2Files.includes("/save/rom1-sentinel.txt")) {
    throw Error("Second ROM inherited first ROM's save files!");
  }
  if (rom2State.rom1StillRaw !== rom1SnapshotBeforeRom2Save) {
    throw Error("Switching to second ROM modified or overwrote first ROM's saves!");
  }

  if (errors.length > 0) {
    throw Error(`Browser console/page errors: ${errors.join("; ")}`);
  }
  console.log(
    `Playwright WebGL2 OK: core=${info.core} mode=${info.mode} canvas=${info.w}x${info.h} rom_saves=isolated`
  );
} finally {
  await browser.close();
  server.close();
}
