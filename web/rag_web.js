addToLibrary({
  rag_web_heap_check(step) {
    try {
      const fn =
        (typeof Module !== "undefined" && Module._emmalloc_validate_memory_regions) ||
        (typeof _emmalloc_validate_memory_regions === "function" ? _emmalloc_validate_memory_regions : null);
      const rc = fn ? fn() : -1;
      console.log(`[rag-diag] step=${step} heap_check=${rc}`);
    } catch (e) {
      console.log(`[rag-diag] step=${step} err=${e?.message || e}`);
    }
  },
  rag_web_screen_pixels(axis) {
    const viewport = globalThis.gizletViewport;
    if (viewport) return axis === 0 ? viewport.pixelWidth : viewport.pixelHeight;
    const canvas = document.querySelector("#canvas");
    const size = axis === 0 ? canvas.clientWidth : canvas.clientHeight;
    return Math.max(1, Math.round(size * (globalThis.devicePixelRatio || 1)));
  },
  rag_web_notify_ready__deps: ["$UTF8ToString"],
  rag_web_notify_ready(corePtr, modePtr) {
    try {
      const core = UTF8ToString(corePtr);
      const mode = UTF8ToString(modePtr);
      globalThis.ragReady?.(core, mode);
    } catch {}
  },
  rag_web_restore_saves__deps: ["$FS"],
  rag_web_restore_saves() {
    // Saves are already restored into /save in player.js preRun before main() starts;
    // keep this symbol present as a safe fallback if invoked again.
    try {
      FS.mkdirTree("/save/saves");
      FS.mkdirTree("/save/states");
    } catch {}
  },
  rag_web_flush_saves__deps: ["$FS"],
  rag_web_flush_saves() {
    try {
      const storage = globalThis.gizletInput?.storage;
      const saveKey = globalThis.ragSaveKey;
      if (!storage || !saveKey) return;
      const bundle = {};
      function collect(dir) {
        let entries;
        try {
          entries = FS.readdir(dir);
        } catch {
          return;
        }
        for (const name of entries) {
          if (name === "." || name === "..") continue;
          const full = dir + "/" + name;
          const st = FS.stat(full);
          if (FS.isDir(st.mode)) {
            if (name === "screenshots" || name === "replays") continue;
            collect(full);
          } else {
            if (name.endsWith(".png")) continue;
            const bytes = FS.readFile(full);
            if (bytes.length > 1024 * 1024) continue;
            let bin = "";
            for (let i = 0; i < bytes.length; i++) bin += String.fromCharCode(bytes[i]);
            bundle[full] = btoa(bin);
          }
        }
      }
      collect("/save");
      storage.setItem(saveKey, JSON.stringify(bundle));
    } catch (err) {
      console.warn("RAG: flush saves failed:", err?.message || err);
    }
  },
});
