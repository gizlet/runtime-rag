const canvas = document.querySelector("canvas");
const statusText = document.querySelector("#status");

function bytesFromBase64(b64) {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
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
          const fs = Module.FS || FS;
          fs.mkdirTree("/rom");
          fs.writeFile("/rom/rom.bin", new Uint8Array(buf));
          fs.mkdirTree("/save/saves");
          fs.mkdirTree("/save/states");
          try {
            const raw = globalThis.gizletInput?.storage?.getItem("io.gizlet.rag.save.v1");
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
