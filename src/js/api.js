/* ═══════════════════════════════════════════════════════
   MINDCAP v2 — Tauri IPC API Wrapper
   Complete Rust backend integration.
   ═══════════════════════════════════════════════════════ */

export const invoke = window.__TAURI__.core.invoke;
const listen = window.__TAURI__.event.listen;

export async function getRuntimeInfo() {
  return invoke('get_runtime_info');
}

// Global event callback map — notes.js and other modules register handlers here
if (!window.__MIndCapEvents) {
  window.__MIndCapEvents = {
    transcriptionProgress: null,
    liveTranscript: null,
    audioVolume: null,
    transcriptionInterim: null,
    transcriptionFinished: null,
    recordingStopped: null,
    notesGenerated: null,
    notesError: null,
    noteGenerationChunk: null,
    liveDebugLog: null,
  };
}

let currentMicVol = 0;
let currentSysVol = 0;
let lastTranscriptionProgress = { stage: "idle", percent: 0, message: "" };
let currentLiveSegments = [];
let currentLiveSequences = new Map();
let currentLiveDebug = null;
let lastNotesGeneration = { stage: "idle", sessionId: null, error: "" };
let currentImportProgress = { stage: "idle", percent: 0, message: "" };

function resetCurrentLiveState() {
  currentLiveSegments = [];
  currentLiveSequences = new Map();
  currentLiveDebug = null;
}

function normalizeSessionId(payload) {
  if (!payload) return null;
  if (typeof payload === "string") return payload;
  if (typeof payload === "object") {
    return payload.session_id || payload.sessionId || payload.id || null;
  }
  return null;
}

function rebuildCurrentLiveSegments() {
  const envelopes = Array.from(currentLiveSequences.values()).sort((a, b) => {
    const seqDiff = Number(a.sequence_id || 0) - Number(b.sequence_id || 0);
    if (seqDiff !== 0) return seqDiff;
    return String(a.source || "").localeCompare(String(b.source || ""));
  });

  const nextSegments = [];
  envelopes.forEach((envelope) => {
    const runs = Array.isArray(envelope.runs) ? envelope.runs : [];
    runs.forEach((run, runIndex) => {
      const committedText = String(run.committed_text || "");
      const interimText = String(run.interim_text || "");
      const text = `${committedText}${interimText}`;
      if (!text.trim()) return;

      nextSegments.push({
        id: run.id || `${envelope.sequence_id}-${runIndex}`,
        index: nextSegments.length,
        source: run.source || envelope.source || "sys",
        speaker: run.speaker || null,
        text,
        timestamp: new Date().toLocaleTimeString([], {
          hour: "2-digit",
          minute: "2-digit",
        }),
        duration_s: Number(envelope.live_audio_ms || envelope.full_audio_ms || 0) / 1000,
        latency_ms: Number(envelope.latency_ms || 0),
        is_final: Boolean(run.is_final),
        sequence_id: envelope.sequence_id,
        revision: envelope.revision,
      });
    });
  });

  currentLiveSegments = nextSegments;
  currentLiveDebug = envelopes.length > 0 ? envelopes[envelopes.length - 1] : null;
}

// Listen to Rust backend volume emissions
if (listen) {
  listen("audio-volume", (event) => {
    if (typeof event.payload === "object" && event.payload !== null) {
      if (event.payload.mic_rms !== undefined)
        currentMicVol = event.payload.mic_rms;
    } else {
      currentMicVol = event.payload;
    }
  });
  listen("sys-volume", (event) => {
    if (typeof event.payload === "object" && event.payload !== null) {
      if (event.payload.sys_rms !== undefined)
        currentSysVol = event.payload.sys_rms;
    } else {
      currentSysVol = event.payload;
    }
  });
  listen("transcription-progress", (event) => {
    lastTranscriptionProgress = event.payload;
  });

  listen("transcription-finished", (event) => {
    lastTranscriptionProgress = {
      stage: "complete",
      percent: 100,
      message: "Transcription complete",
    };
    if (window.__MIndCapEvents && window.__MIndCapEvents.transcriptionFinished) {
      window.__MIndCapEvents.transcriptionFinished(event.payload);
    }
  });

  listen("transcription-error", (event) => {
    lastTranscriptionProgress = {
      stage: "error",
      percent: 0,
      message: String(event.payload || "Transcription failed"),
    };
  });

  listen("notes-generated", (event) => {
    lastNotesGeneration = {
      stage: "complete",
      sessionId: String(event.payload),
      error: "",
    };
    // Forward to UI callback (notes.js streaming handler)
    if (window.__MIndCapEvents && window.__MIndCapEvents.notesGenerated) {
      window.__MIndCapEvents.notesGenerated(event.payload);
    }
  });

  listen("notes-error", (event) => {
    lastNotesGeneration = {
      stage: "error",
      sessionId: null,
      error: String(event.payload || "Note generation failed"),
    };
    // Forward to UI callback (notes.js error handler)
    if (window.__MIndCapEvents && window.__MIndCapEvents.notesError) {
      window.__MIndCapEvents.notesError(event.payload);
    }
  });

  listen("note-generation-chunk", (event) => {
    // Forward streaming chunks to the notes.js UI handler
    if (window.__MIndCapEvents && window.__MIndCapEvents.noteGenerationChunk) {
      window.__MIndCapEvents.noteGenerationChunk(event.payload);
    }
  });

  listen("chat-generation-chunk", (event) => {
    if (window.__MIndCapEvents && window.__MIndCapEvents.chatGenerationChunk) {
      window.__MIndCapEvents.chatGenerationChunk(event.payload);
    }
  });

  listen("import-progress", (event) => {
    currentImportProgress = event.payload || { stage: "idle", percent: 0, message: "" };
  });

  // Bridge transcription-progress events into import progress when an import
  // is actively running. The parakeet worker emits real per-chunk progress
  // via this event, and we map it to the import progress bar's 45-95% range.
  listen("transcription-progress", (event) => {
    if (currentImportProgress.stage === "transcribing") {
      const p = event.payload || {};
      const rawPercent = p.percent || 0;
      const importPercent = Math.min(95, 45 + Math.round((rawPercent / 100) * 50));
      currentImportProgress = {
        stage: "transcribing",
        percent: importPercent,
        message: p.message || "Transcribing...",
      };
    }
  });

  listen("transcription-live-v2", (event) => {
    const envelope = event.payload;
    if (!envelope || envelope.sequence_id === undefined) return;

    const key = `${envelope.source || "sys"}:${envelope.sequence_id}`;
    const existing = currentLiveSequences.get(key);
    if (existing && Number(existing.revision || 0) > Number(envelope.revision || 0)) {
      return;
    }

    currentLiveSequences.set(key, envelope);
    currentLiveDebug = envelope;
    rebuildCurrentLiveSegments();
  });

  listen("transcription-interim", (event) => {
    if (currentLiveSequences.size > 0) {
      return;
    }

    let payloads = Array.isArray(event.payload) ? event.payload : [event.payload];
    
    if (payloads.length > 0) {
      const firstId = String(payloads[0].id);
      const baseId = firstId.includes("-") ? firstId.split("-")[0] : firstId;
      const incomingIds = payloads.map(p => String(p.id));
      
      // Cleanup ghost sub-segments that Whisper merged away
      currentLiveSegments = currentLiveSegments.filter(s => {
        const sid = String(s.id);
        const sBase = sid.includes("-") ? sid.split("-")[0] : sid;
        if (sBase === baseId) {
          return incomingIds.includes(sid);
        }
        return true;
      });
    }

    for (const payload of payloads) {
      const text = typeof payload === "object" ? payload.text : payload;
      if (text && text.trim().length > 0) {
        const id = typeof payload === "object" ? payload.id : currentLiveSegments.length;
        const index = currentLiveSegments.findIndex((s) => s.id === id);

        const segment = {
          id: id,
          index: index >= 0 ? index : currentLiveSegments.length,
          source: typeof payload === "object" ? payload.source : "mic",
          speaker: typeof payload === "object" ? payload.speaker : null,
          text: text,
          timestamp: new Date().toLocaleTimeString([], {
            hour: "2-digit",
            minute: "2-digit",
          }),
          duration_s: 1.0,
          latency_ms: typeof payload === "object" ? payload.latency_ms : 100,
          is_final: typeof payload === "object" ? payload.is_final : true,
        };

        if (index >= 0) {
          currentLiveSegments[index] = segment;
        } else {
          currentLiveSegments.push(segment);
        }
      }
    }
  });

  listen("recording-stopped", (event) => {
    currentLiveSegments = [];
    currentLiveSequences = new Map();
    currentLiveDebug = null;
    if (window.__MIndCapEvents && window.__MIndCapEvents.recordingStopped) {
      window.__MIndCapEvents.recordingStopped(event.payload);
    }
  });

  listen("meeting-detected", (event) => {
    // The native toast window is handled in Rust. We can log it here.
    console.log("Meeting detected payload arrived:", event.payload);
  });
}

// ── Sessions ──────────────────────────────────────────

export async function getSessions() {
  return await invoke("get_all_sessions");
}

export async function getSessionDetail(sessionId) {
  return await invoke("get_session_detail", { id: sessionId });
}

export async function deleteSession(sessionId) {
  await invoke("delete_session", { id: sessionId });
  return { success: true };
}

export async function updateSession(sessionId, updates = {}) {
  await invoke("update_session", {
    id: sessionId,
    title: updates.title ?? null,
    attendees: updates.attendees ?? null,
    meetingType: updates.meetingType ?? null,
  });
  return { success: true };
}

export async function searchSessions(query) {
  return await invoke("search_sessions", { query });
}

export async function searchSemantic(query) {
  try {
    return await invoke("search_semantic", { query });
  } catch (e) {
    console.error("Semantic search failed:", e);
    return [];
  }
}

export async function getOpenSessionId() {
  return null; // No deep-link support yet
}

// ── Labels & Speakers ───────────────────────────────────

export async function addLabel(sessionId, label) {
  await invoke("add_label", { id: sessionId, label });
  return { success: true };
}

export async function removeLabel(sessionId, label) {
  await invoke("remove_label", { id: sessionId, label });
  return { success: true };
}

export async function getAllLabels() {
  return await invoke("get_all_labels");
}

export async function updateUserNote(sessionId, userNote) {
  await invoke("update_user_note", { id: sessionId, userNote });
}

export async function renameSpeaker(oldId, newName) {
  try {
    await invoke("rename_speaker", { oldId, newName });
    return { success: true };
  } catch (e) {
    return { success: false, error: String(e) };
  }
}

// ── Recording & Live ──────────────────────────────────

export async function getRecordingStatus() {
  return await invoke("get_active_recording");
}

export async function getLiveTranscript(sessionId) {
  return { status: "listening", segments: currentLiveSegments };
}

export async function startLivePreview() {
  resetCurrentLiveState();
  try {
    const payload = await invoke("start_recording", { recordVideo: false, isLive: true });
    await new Promise((r) => setTimeout(r, 600));
    return { success: true, session_id: normalizeSessionId(payload), payload };
  } catch (e) {
    return { success: false, error: String(e) };
  }
}

export async function startRecording(recordVideo = false, isLive = true) {
  try {
    resetCurrentLiveState();
    const payload = await invoke("start_recording", { recordVideo, isLive });
    return { success: true, session_id: normalizeSessionId(payload), payload };
  } catch (e) {
    return { success: false, error: e };
  }
}

export async function startHeadlessRecording() {
    return startRecording(false, false);
}

export async function stopLivePreview() {
  try {
    await invoke("stop_recording");
    return { success: true };
  } catch (e) {
    return { success: false, error: String(e) };
  }
}

export async function getLivePreview() {
  return {
    status: "listening",
    segments: currentLiveSegments,
    sequences: Array.from(currentLiveSequences.values()),
    volume: { mic_rms: currentMicVol, sys_rms: currentSysVol },
    live_debug: currentLiveDebug,
    model: "Sherpa-ONNX Zipformer"
  };
}

export async function getTranscriptionProgress(sessionId) {
  return lastTranscriptionProgress;
}

// ── Notes & Transcription ─────────────────────────────

export async function retroTranscribe(sessionId) {
  try {
    await invoke("retro_transcribe", { id: sessionId });
    return { success: true };
  } catch (e) {
    return { success: false, error: String(e) };
  }
}

export async function generateNotes(sessionId) {
  try {
    lastNotesGeneration = { stage: "running", sessionId, error: "" };
    await invoke("generate_notes", { id: sessionId });
    return { success: true };
  } catch (e) {
    lastNotesGeneration = { stage: "error", sessionId, error: String(e) };
    return { success: false, error: String(e) };
  }
}

export async function generateRoughNotes(sessionId) {
  try {
    lastNotesGeneration = { stage: "running", sessionId, error: "" };
    await invoke("generate_rough_notes", { id: sessionId });
    return { success: true };
  } catch (e) {
    lastNotesGeneration = { stage: "error", sessionId, error: String(e) };
    return { success: false, error: String(e) };
  }
}

export async function getNotesGenerationStatus(sessionId) {
  if (lastNotesGeneration.sessionId && lastNotesGeneration.sessionId !== sessionId && lastNotesGeneration.stage === "complete") {
    return { stage: "idle", error: "" };
  }

  return {
    stage: lastNotesGeneration.stage,
    error: lastNotesGeneration.error,
  };
}

export async function refineNotes(sessionId, instruction) {
  try {
    return await invoke("refine_notes", { id: sessionId, instruction });
  } catch (e) {
    return { error: String(e) };
  }
}

export async function chatAsk(question, scope, history = []) {
  try {
    return await invoke("chat_ask", { question, scope: scope || "", history });
  } catch (e) {
    return { error: String(e) };
  }
}

export async function catchMeUp() {
  try {
    return { success: true, text: await invoke("catch_me_up") };
  } catch (e) {
    return { success: false, error: String(e) };
  }
}

// ── Export & Clipboard ────────────────────────────────

export async function exportNotes(sessionId, format) {
  try {
    await invoke("export_notes", { id: sessionId, format: format || "md" });
    return { success: true };
  } catch (e) {
    return { success: false, error: String(e) };
  }
}

export async function importFile() {
  try {
    const sessionId = await invoke("import_file");
    return { success: true, sessionId };
  } catch (e) {
    return { success: false, error: String(e) };
  }
}

export function getImportProgress() {
  return currentImportProgress;
}

export async function copyToClipboard(text) {
  try {
    await navigator.clipboard.writeText(text);
    return { success: true };
  } catch (e) {
    return { success: false, error: String(e) };
  }
}

// ── Settings ──────────────────────────────────────────

export async function getSettings() {
  return await invoke("get_config");
}

export async function getHardwareProfile() {
  return await invoke("get_hardware_profile");
}

export async function download_model(url, filename) {
  return await invoke("download_model", { url, filename });
}

export async function saveSettings(settings) {
  try {
    await invoke("save_config", { config: settings });
    return { success: true };
  } catch (e) {
    return { success: false, error: String(e) };
  }
}

export async function getVersion() {
  return "2.0.0-beta";
}

export async function getModelTiers() {
  try {
    return await invoke("get_model_tiers");
  } catch (e) {
    console.error("Failed to get model tiers:", e);
    return [];
  }
}

export async function getUsageStatus() {
  try {
    return await invoke("get_usage_status");
  } catch (e) {
    console.error("Failed to get usage status:", e);
    return {
      name: "MindCap v2",
      model_name: "Unknown Model",
      used: 0,
      chat_used: 0,
      limit: 999,
      byok: false,
      tier: "advanced",
    };
  }
}

export async function setModelTier(tier) {
  try {
    return await invoke("set_model_tier", { tier });
  } catch (e) {
    console.error("Failed to set model tier:", e);
    return { success: false, error: String(e) };
  }
}

// ── Lenses ───────────────────────────────────────────
export async function getAvailableModels() {
  try {
    return await invoke("get_available_models");
  } catch (e) {
    console.error("Failed to get models:", e);
    return { models: [], active: "" };
  }
}

export async function getActiveLlmStatus() {
  try {
    return await invoke("get_active_llm_status");
  } catch (e) {
    console.error("Failed to get active LLM status:", e);
    return {
      filename: "",
      display_name: "Unknown Model",
      path: "",
      configured_filename: "",
      loaded_filename: null,
      is_loaded: false,
      exists: false,
      storage: "Unknown",
      execution: "Unknown",
    };
  }
}

export async function getAvailableLenses() {
  try {
    return await invoke("get_available_lenses");
  } catch (e) {
    console.error("Failed to get lenses:", e);
    return { lenses: [], active: "" };
  }
}
export async function setActiveLens(filename) {
  try {
    await invoke("set_active_lens", { filename });
    return { success: true };
  } catch (e) {
    return { success: false, error: String(e) };
  }
}

// ── Ledger ───────────────────────────────────────────
export async function clearLedgerData() {
  try {
    await invoke("clear_ledger_data");
    return { success: true };
  } catch (e) {
    return { success: false, error: String(e) };
  }
}

export async function setLedgerEnabled(enabled) {
  try {
    await invoke("set_ledger_enabled", { enabled });
    return { success: true };
  } catch (e) {
    return { success: false, error: String(e) };
  }
}

export async function getLedgerStatus() {
  try {
    return await invoke("get_ledger_status");
  } catch (e) {
    console.error("Failed to get ledger status:", e);
    return { enabled: false, available: false, error: String(e) };
  }
}

export async function captureLedgerNow() {
  try {
    return { success: true, entry: await invoke("capture_ledger_now") };
  } catch (e) {
    return { success: false, error: String(e) };
  }
}

export async function getLedgerTimeline(dateStr) {
  try {
    return await invoke("get_ledger_timeline", { dateStr });
  } catch (e) {
    console.error("Failed to fetch ledger timeline:", e);
    return [];
  }
}

export async function getMeetingContextStatus() {
  try {
    return await invoke("get_meeting_context_status");
  } catch (e) {
    return { enabled: false, available: false, is_recording: false, error: String(e) };
  }
}

export async function setMeetingContextEnabled(enabled) {
  try {
    return await invoke("set_meeting_context_enabled", { enabled });
  } catch (e) {
    return { enabled: false, available: false, is_recording: false, error: String(e) };
  }
}

// ── Prep & Slides ─────────────────────────────────────
export async function generateSlides(sessionId) {
  try {
    await invoke("generate_slides", { id: sessionId });
    return { success: true };
  } catch (e) {
    return { success: false, error: String(e) };
  }
}
export async function getSlides(sessionId) {
  try {
    return await invoke("get_slides", { id: sessionId });
  } catch (e) {
    return null;
  }
}
export async function exportSlidesHTML(sessionId) {
  try {
    await invoke("export_slides_html", { id: sessionId });
    return { success: true };
  } catch (e) {
    return { success: false, error: String(e) };
  }
}

// ── People & Relationship Intelligence ──────────────
export async function getPeople() {
  try {
    return await invoke("get_people");
  } catch (e) {
    console.error("Failed to get people:", e);
    return [];
  }
}

export async function getPersonDetail(name) {
  try {
    return await invoke("get_person_detail", { name });
  } catch (e) {
    console.error("Failed to get person detail:", e);
    return null;
  }
}

export async function updateActionItemStatus(itemId, status) {
  try {
    await invoke("update_action_item_status", { itemId, status });
    return { success: true };
  } catch (e) {
    return { success: false, error: String(e) };
  }
}

export async function updatePersonNotes(personId, notes) {
  try {
    await invoke("update_person_notes", { personId, notes });
    return { success: true };
  } catch (e) {
    return { success: false, error: String(e) };
  }
}

export async function extractSessionEntities(sessionId) {
  try {
    await invoke("extract_session_entities", { sessionId });
    return { success: true };
  } catch (e) {
    console.error("Entity extraction failed:", e);
    return { success: false, error: String(e) };
  }
}

// ── Global Search (Cmd+K) ────────────────────────────
export async function searchGlobal(query) {
  try {
    return await invoke("search_global", { query });
  } catch (e) {
    console.error("Global search failed:", e);
    return [];
  }
}
