const canvas = document.querySelector("canvas");
const statusText = document.querySelector("#status");

function bytesFromBase64(b64) {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

/** Deterministic 128-bit content hash + byte length so distinct ROMs on the same origin never share saves. */
function hashRomId(bytes) {
  let h1 = 0xcbf29ce484222325n;
  let h2 = 0x84222325cbf29ce4n;
  const p1 = 0x100000001b3n;
  const p2 = 0x100000001c5n;
  const mask = 0xffffffffffffffffn;
  for (let i = 0; i < bytes.length; i++) {
    const b = BigInt(bytes[i]);
    h1 = ((h1 ^ b) * p1) & mask;
    h2 = ((h2 ^ ((b + BigInt(i & 0xff)) & 0xffn)) * p2) & mask;
  }
  const lenHex = bytes.length.toString(16);
  return `${h1.toString(16).padStart(16, "0")}${h2.toString(16).padStart(16, "0")}-${lenHex}`;
}

var Module = {
  canvas,
  arguments: ["run", "--save", "/save", "/rom/rom.bin"],
  preRun: [
    function preloadRomAndSaves() {
      Module.addRunDependency("rag-rom");
      const romUrl = new URLSearchParams(location.search).get("rom") || "./rom.bin";
      fetch(romUrl)
        .then((res) => {
          if (!res.ok) throw new Error(`HTTP ${res.status} fetching ${romUrl}`);
          return res.arrayBuffer();
        })
        .then((buf) => {
          const romBytes = new Uint8Array(buf);
          const romId = hashRomId(romBytes);
          const saveKey = `io.gizlet.rag.save.v2.${romId}`;
          globalThis.ragRomId = romId;
          globalThis.ragSaveKey = saveKey;
          canvas.dataset.romId = romId;

          const fs = Module.FS || FS;
          fs.mkdirTree("/rom");
          fs.writeFile("/rom/rom.bin", romBytes);
          fs.mkdirTree("/save/saves");
          fs.mkdirTree("/save/states");
          try {
            const raw = globalThis.gizletInput?.storage?.getItem(saveKey);
            if (raw) {
              const bundle = JSON.parse(raw);
              for (const [relPath, b64] of Object.entries(bundle)) {
                if (!relPath.startsWith("/save/") || relPath.includes("..")) continue;
                const dir = relPath.slice(0, relPath.lastIndexOf("/"));
                fs.mkdirTree(dir);
                fs.writeFile(relPath, bytesFromBase64(b64));
              }
            }
          } catch (err) {
            console.warn("RAG: could not restore saves:", err?.message || err);
          }
          Module.removeRunDependency("rag-rom");
        })
        .catch((err) => {
          statusText.hidden = false;
          statusText.textContent = `ROM load failed: ${err?.message || err}`;
        });
    },
  ],
  onAbort(reason) {
    statusText.hidden = false;
    statusText.textContent = `RAG aborted: ${reason}`;
  },
};

globalThis.ragReady = function (coreName, modeName) {
  if (!canvas.dataset.ragReady && !globalThis.gizletInput?.hosted) canvas.focus();
  canvas.dataset.ragReady = "true";
  canvas.dataset.core = coreName;
  canvas.dataset.mode = modeName;
  statusText.hidden = true;
};

function checkpointOnLifecycle() {
  if (canvas.dataset.ragReady !== "true") return;
  try {
    Module._rag_web_checkpoint?.();
  } catch (err) {
    console.warn("RAG: lifecycle checkpoint failed:", err?.message || err);
  }
}

window.addEventListener("pagehide", checkpointOnLifecycle);
document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "hidden") checkpointOnLifecycle();
});
