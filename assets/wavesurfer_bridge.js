// Pont paresseux (lazy) pour wavesurfer.js v7 :
// le module n'est importé qu'au premier lancement d'une lecture audio.

let waveSurferClass = null;
let activeInstance = null;

function readCssVar(name, fallback) {
  const v = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  return v || fallback;
}

async function ensureWaveSurfer() {
  if (!waveSurferClass) {
    const mod = await import("/assets/vendor/wavesurfer.esm.js");
    waveSurferClass = mod.default || mod.WaveSurfer || mod;
  }
  return waveSurferClass;
}

window.__weddingWaveSurfer = {
  async mount(containerId, audioElementId, peaks) {
    try {
      const container = document.getElementById(containerId);
      const media = document.getElementById(audioElementId);
      if (!container || !media) return false;

      if (activeInstance) {
        try {
          activeInstance.destroy();
        } catch (_) {}
        activeInstance = null;
      }

      const WaveSurfer = await ensureWaveSurfer();
      const waveColor = readCssVar("--border", "#E8DED2");
      const progressColor = readCssVar("--primary", "#C98B7B");
      const cursorColor = readCssVar("--accent", "#C9A96E");

      const opts = {
        container,
        media,
        waveColor,
        progressColor,
        cursorColor,
        cursorWidth: 2,
        barWidth: 3,
        barGap: 2,
        barRadius: 3,
        height: 44,
        normalize: true,
        interact: true,
        dragToSeek: true,
      };
      if (Array.isArray(peaks) && peaks.length > 0) {
        opts.peaks = [peaks];
      }

      activeInstance = WaveSurfer.create(opts);
      return true;
    } catch (err) {
      console.warn("[wavesurfer_bridge] Repli sur barre de progression native :", err);
      return false;
    }
  },

  refreshTheme() {
    if (!activeInstance) return;
    try {
      activeInstance.setOptions({
        waveColor: readCssVar("--border", "#E8DED2"),
        progressColor: readCssVar("--primary", "#C98B7B"),
        cursorColor: readCssVar("--accent", "#C9A96E"),
      });
    } catch (_) {}
  },

  destroy() {
    if (activeInstance) {
      try {
        activeInstance.destroy();
      } catch (_) {}
      activeInstance = null;
    }
  },
};
