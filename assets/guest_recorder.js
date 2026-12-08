// Moteur paresseux d'enregistrement, détection WebView, IndexedDB et upload résumable TUS (6 Mo)
// Chargé dynamiquement uniquement à l'arrivée sur les étapes d'enregistrement / réécoute / envoi.

const DB_NAME = "wedding_guest_db";
const STORE_NAME = "drafts";
const DRAFT_KEY = "pending_voeu";

let activeStream = null;
let mediaRecorder = null;
let recordedChunks = [];
let activeAudioCtx = null;
let analyserNode = null;
let meterTimer = null;
let tickTimer = null;
let wakeLock = null;
let startTimestamp = 0;
let accumulatedMs = 0;
let isPaused = false;
let currentFacingMode = "user";
let currentMediaType = "audio";
let currentMaxSeconds = 120;
let lowVolumeMs = 0;
let quietNotified = false;
let collectedPeaks = [];
let beforeUnloadHandler = null;
let visibilityHandler = null;
let lastBlob = null;
let lastMime = "audio/webm";
let lastObjectUrl = null;
let callbacksRef = null;

export function detectEnvironment() {
  const ua = navigator.userAgent || "";
  const isIOS = /iPhone|iPad|iPod/i.test(ua);
  const isAndroid = /Android/i.test(ua);

  let inAppBrowser = null;
  if (/WhatsApp/i.test(ua)) inAppBrowser = "WhatsApp";
  else if (/Instagram/i.test(ua)) inAppBrowser = "Instagram";
  else if (/FBAN|FBAV|FB_IAB/i.test(ua)) inAppBrowser = "Facebook";
  else if (/Messenger/i.test(ua)) inAppBrowser = "Messenger";
  else if (/BytedanceWebview|TikTok|musical_ly/i.test(ua)) inAppBrowser = "TikTok";
  else if (/LinkedInApp/i.test(ua)) inAppBrowser = "LinkedIn";

  const hasGetUserMedia = !!(navigator.mediaDevices && navigator.mediaDevices.getUserMedia);
  const hasMediaRecorder = typeof window.MediaRecorder !== "undefined";

  let androidIntentUrl = null;
  if (isAndroid) {
    const clean = window.location.href.replace(/^https?:\/\//, "");
    const scheme = window.location.protocol === "https:" ? "https" : "http";
    androidIntentUrl = `intent://${clean}#Intent;scheme=${scheme};package=com.android.chrome;end`;
  }

  return {
    isIOS,
    isAndroid,
    inAppBrowser,
    browserGuide: isIOS
      ? "Dans Safari : touchez « aA » ou l'icône de cadenas à côté de l'adresse, puis Réglages du site web → Autoriser le micro et la caméra."
      : isAndroid
        ? "Dans Chrome : touchez le cadenas ou les réglages à gauche de la barre d'adresse → Autorisations → Activez Micro et Caméra."
        : "Cliquez sur l'icône de cadenas à gauche de la barre d'adresse pour autoriser le microphone (et la caméra).",
    hasGetUserMedia,
    hasMediaRecorder,
    androidIntentUrl,
  };
}

export function pickSupportedMime(mediaType) {
  if (typeof window.MediaRecorder === "undefined") {
    return mediaType === "video" ? "video/mp4" : "audio/mp4";
  }
  const candidates =
    mediaType === "video"
      ? [
          "video/webm;codecs=vp8,opus",
          "video/webm;codecs=vp9,opus",
          "video/webm",
          "video/mp4;codecs=h264,aac",
          "video/mp4",
        ]
      : [
          "audio/webm;codecs=opus",
          "audio/webm",
          "audio/mp4",
          "audio/ogg;codecs=opus",
        ];

  for (const mime of candidates) {
    try {
      if (MediaRecorder.isTypeSupported(mime)) return mime;
    } catch (_) {}
  }
  return mediaType === "video" ? "video/mp4" : "audio/mp4";
}

export async function requestMediaPermission(mediaType, facingMode = "user") {
  currentMediaType = mediaType;
  currentFacingMode = facingMode;
  stopPreviewStream();

  if (!navigator.mediaDevices || !navigator.mediaDevices.getUserMedia) {
    return { ok: false, reason: "unsupported" };
  }

  const constraints =
    mediaType === "video"
      ? {
          audio: { echoCancellation: true, noiseSuppression: true },
          video: { facingMode: { ideal: facingMode }, width: { ideal: 1280 }, height: { ideal: 720 } },
        }
      : {
          audio: { echoCancellation: true, noiseSuppression: true },
          video: false,
        };

  try {
    activeStream = await navigator.mediaDevices.getUserMedia(constraints);
    return { ok: true, reason: null };
  } catch (err) {
    const name = err && err.name ? err.name : "";
    if (name === "NotFoundError" || name === "DevicesNotFoundError") {
      return { ok: false, reason: "not_found" };
    }
    if (name === "NotAllowedError" || name === "PermissionDeniedError" || name === "SecurityError") {
      return { ok: false, reason: "denied" };
    }
    return { ok: false, reason: "error", detail: err?.message || name };
  }
}

export function attachVideoPreview(videoElementId) {
  const el = document.getElementById(videoElementId);
  if (!el || !activeStream) return false;
  el.srcObject = activeStream;
  el.muted = true;
  el.playsInline = true;
  el.play().catch(() => {});
  return true;
}

export async function switchCamera(videoElementId) {
  const next = currentFacingMode === "user" ? "environment" : "user";
  const res = await requestMediaPermission("video", next);
  if (res.ok) {
    attachVideoPreview(videoElementId);
  }
  return { ok: res.ok, facingMode: currentFacingMode };
}

export function stopPreviewStream() {
  cleanupTimersAndGuards();
  if (activeStream) {
    for (const track of activeStream.getTracks()) {
      try {
        track.stop();
      } catch (_) {}
    }
    activeStream = null;
  }
}

function cleanupTimersAndGuards() {
  if (meterTimer) {
    clearInterval(meterTimer);
    meterTimer = null;
  }
  if (tickTimer) {
    clearInterval(tickTimer);
    tickTimer = null;
  }
  if (activeAudioCtx) {
    try {
      activeAudioCtx.close();
    } catch (_) {}
    activeAudioCtx = null;
    analyserNode = null;
  }
  if (wakeLock) {
    try {
      wakeLock.release();
    } catch (_) {}
    wakeLock = null;
  }
  if (beforeUnloadHandler) {
    window.removeEventListener("beforeunload", beforeUnloadHandler);
    beforeUnloadHandler = null;
  }
  if (visibilityHandler) {
    document.removeEventListener("visibilitychange", visibilityHandler);
    visibilityHandler = null;
  }
}

function vibrateLight() {
  try {
    if (navigator.vibrate) navigator.vibrate(35);
  } catch (_) {}
}

export async function startRecording(maxSeconds, cbs) {
  callbacksRef = cbs || {};
  currentMaxSeconds = maxSeconds || 120;
  recordedChunks = [];
  collectedPeaks = [];
  accumulatedMs = 0;
  isPaused = false;
  lowVolumeMs = 0;
  quietNotified = false;

  if (!activeStream) {
    const perm = await requestMediaPermission(currentMediaType, currentFacingMode);
    if (!perm.ok) return { ok: false, reason: perm.reason };
  }

  lastMime = pickSupportedMime(currentMediaType);
  try {
    mediaRecorder = new MediaRecorder(activeStream, { mimeType: lastMime });
  } catch (_) {
    mediaRecorder = new MediaRecorder(activeStream);
    lastMime = mediaRecorder.mimeType || (currentMediaType === "video" ? "video/mp4" : "audio/mp4");
  }

  mediaRecorder.ondataavailable = (ev) => {
    if (ev.data && ev.data.size > 0) {
      recordedChunks.push(ev.data);
    }
  };

  mediaRecorder.onstop = async () => {
    cleanupTimersAndGuards();
    vibrateLight();
    const blob = new Blob(recordedChunks, { type: lastMime });
    lastBlob = blob;
    if (lastObjectUrl) URL.revokeObjectURL(lastObjectUrl);
    lastObjectUrl = URL.createObjectURL(blob);

    const totalMs = accumulatedMs + (isPaused ? 0 : Date.now() - startTimestamp);
    const durationSec = Math.max(1, Math.round(totalMs / 1000));
    const peaks = normalizePeaks(collectedPeaks, 48);

    if (callbacksRef && callbacksRef.onFinish) {
      callbacksRef.onFinish({
        objectUrl: lastObjectUrl,
        mimeType: lastMime,
        sizeBytes: blob.size,
        durationSeconds: durationSec,
        peaks,
      });
    }
  };

  // Wake Lock API pour éviter la mise en veille pendant le vœu
  try {
    if ("wakeLock" in navigator && navigator.wakeLock.request) {
      wakeLock = await navigator.wakeLock.request("screen");
    }
  } catch (_) {}

  // Confirmation si fermeture en cours d'enregistrement
  beforeUnloadHandler = (ev) => {
    ev.preventDefault();
    ev.returnValue = "Votre enregistrement est en cours. Voulez-vous vraiment quitter ?";
    return ev.returnValue;
  };
  window.addEventListener("beforeunload", beforeUnloadHandler);

  // Interruption (appel entrant, verrouillage, changement d'onglet)
  visibilityHandler = () => {
    if (document.visibilityState === "hidden" && mediaRecorder && mediaRecorder.state === "recording") {
      try {
        pauseRecording();
      } catch (_) {}
      if (callbacksRef && callbacksRef.onInterrupted) {
        callbacksRef.onInterrupted();
      }
    }
  };
  document.addEventListener("visibilitychange", visibilityHandler);

  // AnalyserNode pour le niveau sonore en temps réel
  try {
    const AudioCtx = window.AudioContext || window.webkitAudioContext;
    if (AudioCtx) {
      activeAudioCtx = new AudioCtx();
      if (activeAudioCtx.state === "suspended") {
        await activeAudioCtx.resume().catch(() => {});
      }
      const src = activeAudioCtx.createMediaStreamSource(activeStream);
      analyserNode = activeAudioCtx.createAnalyser();
      analyserNode.fftSize = 256;
      src.connect(analyserNode);

      const buf = new Uint8Array(analyserNode.frequencyBinCount);
      meterTimer = setInterval(() => {
        if (!analyserNode || isPaused) return;
        analyserNode.getByteTimeDomainData(buf);
        let sum = 0;
        for (let i = 0; i < buf.length; i++) {
          const v = (buf[i] - 128) / 128;
          sum += v * v;
        }
        const rms = Math.sqrt(sum / buf.length);
        const level = Math.min(1, rms * 4.5);
        collectedPeaks.push(Math.max(0.15, level));

        if (level < 0.06) {
          lowVolumeMs += 150;
          if (lowVolumeMs >= 3000 && !quietNotified) {
            quietNotified = true;
            if (callbacksRef && callbacksRef.onQuietWarning) callbacksRef.onQuietWarning(true);
          }
        } else {
          lowVolumeMs = 0;
          if (quietNotified) {
            quietNotified = false;
            if (callbacksRef && callbacksRef.onQuietWarning) callbacksRef.onQuietWarning(false);
          }
        }

        if (callbacksRef && callbacksRef.onLevel) callbacksRef.onLevel(level);
      }, 150);
    }
  } catch (_) {}

  startTimestamp = Date.now();
  mediaRecorder.start(500);
  vibrateLight();

  tickTimer = setInterval(() => {
    if (isPaused) return;
    const elapsedMs = accumulatedMs + (Date.now() - startTimestamp);
    const elapsedSec = Math.floor(elapsedMs / 1000);
    if (callbacksRef && callbacksRef.onTick) callbacksRef.onTick(elapsedSec);
    if (elapsedSec >= currentMaxSeconds) {
      stopRecording(true);
    }
  }, 250);

  return { ok: true, canPause: typeof mediaRecorder.pause === "function" };
}

export function pauseRecording() {
  if (!mediaRecorder || mediaRecorder.state !== "recording") return false;
  try {
    mediaRecorder.pause();
    accumulatedMs += Date.now() - startTimestamp;
    isPaused = true;
    return true;
  } catch (_) {
    return false;
  }
}

export function resumeRecording() {
  if (!mediaRecorder || mediaRecorder.state !== "paused") return false;
  try {
    mediaRecorder.resume();
    startTimestamp = Date.now();
    isPaused = false;
    return true;
  } catch (_) {
    return false;
  }
}

export function stopRecording(autoReachedLimit = false) {
  if (!mediaRecorder || mediaRecorder.state === "inactive") return false;
  try {
    if (autoReachedLimit && callbacksRef && callbacksRef.onAutoStopped) {
      callbacksRef.onAutoStopped();
    }
    mediaRecorder.stop();
    return true;
  } catch (_) {
    return false;
  }
}

function normalizePeaks(raw, count) {
  if (!raw || raw.length === 0) {
    return Array.from({ length: count }, (_, i) => 0.35 + 0.35 * Math.abs(Math.sin(i * 0.5)));
  }
  const out = [];
  const step = raw.length / count;
  for (let i = 0; i < count; i++) {
    const start = Math.floor(i * step);
    const end = Math.min(raw.length, Math.max(start + 1, Math.floor((i + 1) * step)));
    let maxV = 0.18;
    for (let j = start; j < end; j++) {
      if (raw[j] > maxV) maxV = raw[j];
    }
    out.push(Math.min(1, Math.max(0.18, Number(maxV.toFixed(3)))));
  }
  return out;
}

export async function validateImportedFile(file, maxAudioBytes, maxVideoBytes) {
  if (!file) return { ok: false, error: "Aucun fichier sélectionné." };
  const rawType = (file.type || "").toLowerCase();
  const isVideo = rawType.startsWith("video/") || /\.(mp4|mov|webm)$/i.test(file.name);
  const isAudio = rawType.startsWith("audio/") || /\.(m4a|mp3|wav|ogg|aac)$/i.test(file.name);

  if (!isVideo && !isAudio) {
    return {
      ok: false,
      error: "Ce fichier ne semble pas être un audio ni une vidéo. Choisissez un enregistrement vocal ou vidéo.",
    };
  }

  const mediaType = isVideo ? "video" : "audio";
  const maxAllowed = mediaType === "video" ? maxVideoBytes : maxAudioBytes;
  if (file.size > maxAllowed) {
    const maxMo = Math.round(maxAllowed / (1024 * 1024));
    return {
      ok: false,
      error: `Ce fichier dépasse la taille maximale autorisée (${maxMo} Mo).`,
    };
  }

  const mime = rawType || (isVideo ? "video/mp4" : "audio/mp4");
  if (lastObjectUrl) URL.revokeObjectURL(lastObjectUrl);
  lastObjectUrl = URL.createObjectURL(file);
  lastBlob = file;
  lastMime = mime;

  const durationSeconds = await probeMediaDuration(lastObjectUrl, isVideo);
  return {
    ok: true,
    mediaType,
    mimeType: mime,
    sizeBytes: file.size,
    durationSeconds: Math.max(1, Math.round(durationSeconds || 15)),
    objectUrl: lastObjectUrl,
    peaks: normalizePeaks([], 48),
  };
}

function probeMediaDuration(url, isVideo) {
  return new Promise((resolve) => {
    const el = document.createElement(isVideo ? "video" : "audio");
    el.preload = "metadata";
    const done = (val) => {
      el.src = "";
      resolve(val);
    };
    const timer = setTimeout(() => done(15), 3000);
    el.onloadedmetadata = () => {
      clearTimeout(timer);
      done(Number.isFinite(el.duration) && el.duration > 0 ? el.duration : 15);
    };
    el.onerror = () => {
      clearTimeout(timer);
      done(15);
    };
    el.src = url;
  });
}

// ============================================================================
// IndexedDB : sauvegarde locale jusqu'à confirmation serveur
// ============================================================================

function openDb() {
  return new Promise((resolve, reject) => {
    if (!("indexedDB" in window)) {
      reject(new Error("IndexedDB indisponible"));
      return;
    }
    const req = indexedDB.open(DB_NAME, 1);
    req.onupgradeneeded = () => {
      const db = req.result;
      if (!db.objectStoreNames.contains(STORE_NAME)) {
        db.createObjectStore(STORE_NAME);
      }
    };
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}

export async function saveCurrentDraftToDb(meta) {
  if (!lastBlob) return false;
  try {
    const db = await openDb();
    await new Promise((resolve, reject) => {
      const tx = db.transaction(STORE_NAME, "readwrite");
      tx.objectStore(STORE_NAME).put({ ...meta, blob: lastBlob, savedAt: Date.now() }, DRAFT_KEY);
      tx.oncomplete = () => resolve(true);
      tx.onerror = () => reject(tx.error);
    });
    return true;
  } catch (_) {
    return false;
  }
}

export async function loadPendingDraftFromDb() {
  try {
    const db = await openDb();
    const record = await new Promise((resolve, reject) => {
      const tx = db.transaction(STORE_NAME, "readonly");
      const req = tx.objectStore(STORE_NAME).get(DRAFT_KEY);
      req.onsuccess = () => resolve(req.result || null);
      req.onerror = () => reject(req.error);
    });
    if (!record || !record.blob) return null;
    lastBlob = record.blob;
    lastMime = record.mimeType || record.blob.type || "audio/webm";
    if (lastObjectUrl) URL.revokeObjectURL(lastObjectUrl);
    lastObjectUrl = URL.createObjectURL(lastBlob);
    return {
      guestName: record.guestName,
      relation: record.relation || null,
      mediaType: record.mediaType || "audio",
      mimeType: lastMime,
      sizeBytes: lastBlob.size,
      durationSeconds: record.durationSeconds || 10,
      themePrompt: record.themePrompt || null,
      replaceMessageId: record.replaceMessageId || null,
      guestSlug: record.guestSlug || null,
      peaks: record.peaks || normalizePeaks([], 48),
      objectUrl: lastObjectUrl,
    };
  } catch (_) {
    return null;
  }
}

export async function clearPendingDraftFromDb() {
  try {
    const db = await openDb();
    await new Promise((resolve) => {
      const tx = db.transaction(STORE_NAME, "readwrite");
      tx.objectStore(STORE_NAME).delete(DRAFT_KEY);
      tx.oncomplete = () => resolve(true);
      tx.onerror = () => resolve(false);
    });
  } catch (_) {}
}

// ============================================================================
// Upload direct vers Supabase Storage (TUS 6 Mo pour vidéos / PUT signé) + Backoff
// ============================================================================

export async function uploadCurrentDraft(initParams, onProgress) {
  if (!lastBlob) {
    throw new Error("Aucun enregistrement à envoyer.");
  }

  // 1. Sauvegarde IndexedDB immédiate (zéro perte)
  await saveCurrentDraftToDb(initParams);

  if (!navigator.onLine) {
    throw new Error("Vous semblez hors ligne. Votre message est gardé en sécurité sur cet appareil.");
  }

  // 2. Init côté serveur
  const initResp = await fetchWithBackoff("/api/public/upload/init", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      guest_name: initParams.guestName,
      relation: initParams.relation || null,
      media_type: initParams.mediaType,
      original_mime_type: lastMime,
      size_bytes: lastBlob.size,
      duration_seconds: initParams.durationSeconds || 1,
      theme_prompt: initParams.themePrompt || null,
      edit_token: initParams.editToken || null,
      replace_message_id: initParams.replaceMessageId || null,
      guest_slug: initParams.guestSlug || null,
      website: initParams.honeypot || "",
      turnstile_token: initParams.turnstileToken || null,
    }),
  });

  const initJson = await initResp.json();
  if (!initResp.ok) {
    throw new Error(initJson.error || "Impossible de préparer l'envoi.");
  }

  try {
    localStorage.setItem("wedding_guest_edit_token", initJson.edit_token);
  } catch (_) {}

  if (onProgress) onProgress(8);

  // 3. Upload direct Storage (TUS par morceaux de 6 Mo pour vidéos, sinon PUT signé)
  const useTus =
    initJson.tus_endpoint &&
    initJson.tus_token &&
    (initParams.mediaType === "video" || lastBlob.size > 6 * 1024 * 1024);

  let uploadedViaTus = false;
  if (useTus) {
    try {
      await uploadViaTus(
        initJson.tus_endpoint,
        initJson.tus_token,
        initJson.bucket_name || "voeux",
        initJson.storage_path,
        lastBlob,
        lastMime,
        initJson.chunk_size_bytes || 6 * 1024 * 1024,
        (pct) => {
          if (onProgress) onProgress(10 + Math.round(pct * 0.8));
        }
      );
      uploadedViaTus = true;
    } catch (tusErr) {
      console.warn("[guest_recorder] Repli TUS -> PUT signé :", tusErr);
    }
  }

  if (!uploadedViaTus) {
    await uploadViaSignedPut(initJson.signed_upload_url, lastBlob, lastMime, (pct) => {
      if (onProgress) onProgress(10 + Math.round(pct * 0.8));
    });
  }

  if (onProgress) onProgress(94);

  // 4. Finalisation & activation côté serveur
  const completeResp = await fetchWithBackoff("/api/public/upload/complete", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      message_id: initJson.message_id,
      edit_token: initJson.edit_token,
      duration_seconds: initParams.durationSeconds || 1,
      waveform_peaks: initParams.peaks || null,
      replace_message_id: initParams.replaceMessageId || null,
      guest_slug: initParams.guestSlug || null,
    }),
  });

  const completeJson = await completeResp.json();
  if (!completeResp.ok) {
    throw new Error(completeJson.error || "La validation finale a échoué.");
  }

  if (onProgress) onProgress(100);
  await clearPendingDraftFromDb();
  return {
    editToken: initJson.edit_token,
    messageId: completeJson.message.id,
    signedUrl: completeJson.signed_url,
  };
}

function uploadViaSignedPut(url, blob, mime, onPct) {
  return new Promise((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    xhr.open("PUT", url, true);
    xhr.setRequestHeader("Content-Type", mime);
    xhr.upload.onprogress = (ev) => {
      if (ev.lengthComputable && onPct) {
        onPct(Math.round((ev.loaded / ev.total) * 100));
      }
    };
    xhr.onload = () => {
      if (xhr.status >= 200 && xhr.status < 300) resolve(true);
      else reject(new Error(`Erreur d'envoi (${xhr.status})`));
    };
    xhr.onerror = () => reject(new Error("Connexion interrompue pendant l'envoi."));
    xhr.send(blob);
  });
}

async function uploadViaTus(endpoint, token, bucketName, objectName, blob, mime, chunkSize, onPct) {
  const b64 = (s) => btoa(unescape(encodeURIComponent(s)));
  const metadata = [
    `bucketName ${b64(bucketName)}`,
    `objectName ${b64(objectName)}`,
    `contentType ${b64(mime)}`,
    `cacheControl ${b64("3600")}`,
  ].join(",");

  const createResp = await fetch(endpoint, {
    method: "POST",
    headers: {
      "Tus-Resumable": "1.0.0",
      "Upload-Length": String(blob.size),
      "Upload-Metadata": metadata,
      "x-signature": token,
      Authorization: `Bearer ${token}`,
    },
  });

  if (!createResp.ok) {
    throw new Error(`TUS create ${createResp.status}`);
  }

  const location = createResp.headers.get("Location");
  if (!location) throw new Error("Location TUS absente");
  const uploadUrl = location.startsWith("http")
    ? location
    : new URL(location, endpoint).toString();

  let offset = 0;
  while (offset < blob.size) {
    const end = Math.min(blob.size, offset + chunkSize);
    const slice = blob.slice(offset, end);

    const patchResp = await fetchWithBackoff(uploadUrl, {
      method: "PATCH",
      headers: {
        "Tus-Resumable": "1.0.0",
        "Upload-Offset": String(offset),
        "Content-Type": "application/offset+octet-stream",
        "x-signature": token,
        Authorization: `Bearer ${token}`,
      },
      body: slice,
    });

    if (!patchResp.ok) {
      throw new Error(`TUS chunk ${patchResp.status}`);
    }

    const serverOffset = Number(patchResp.headers.get("Upload-Offset"));
    offset = Number.isFinite(serverOffset) && serverOffset > offset ? serverOffset : end;
    if (onPct) onPct(Math.round((offset / blob.size) * 100));
  }
}

async function fetchWithBackoff(url, options, maxAttempts = 4) {
  let delay = 800;
  let lastErr = null;
  for (let attempt = 0; attempt < maxAttempts; attempt++) {
    try {
      const resp = await fetch(url, options);
      if (resp.status < 500) return resp;
      lastErr = new Error(`Erreur serveur (${resp.status})`);
    } catch (err) {
      lastErr = err;
    }
    if (attempt < maxAttempts - 1) {
      await new Promise((r) => setTimeout(r, delay));
      delay *= 2;
    }
  }
  throw lastErr || new Error("Réseau indisponible.");
}

export async function mountReviewWaveSurfer(containerId, audioId, peaks) {
  if (window.__weddingWaveSurfer && window.__weddingWaveSurfer.mount) {
    return window.__weddingWaveSurfer.mount(containerId, audioId, peaks);
  }
  return false;
}

export async function shareInviteLink(title, text, url) {
  if (navigator.share) {
    try {
      await navigator.share({ title, text, url });
      return "shared";
    } catch (err) {
      if (err && err.name === "AbortError") return "cancelled";
    }
  }
  try {
    if (navigator.clipboard && navigator.clipboard.writeText) {
      await navigator.clipboard.writeText(url);
      return "copied";
    }
  } catch (_) {}
  return "unavailable";
}
