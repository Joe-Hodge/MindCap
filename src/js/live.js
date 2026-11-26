/* ═══════════════════════════════════════════════════════
   MINDCAP — Live Preview & Recording Transcript Polling
   Standalone live transcription and in-session live draft.
   ═══════════════════════════════════════════════════════ */

import * as state from "./state.js";
import * as api from "./api.js";
import { syncMeetingContextToggle } from "./meeting-context.js";
import {
  buildQuickRecordWavePath,
  quickRecordAnimationEnergy,
  shapeQuickRecordVolume,
  smoothQuickRecordEnergy,
} from "./quick-record-waveform.js";
import { escapeHtml, formatElapsed, showToast } from "./utils.js";

const sessionSpeakerRenameMapping = new Map();
const SHOW_SPECULATIVE_TRANSCRIPT = false;
const liveSequenceState = new Map(); // sequenceId → last rendered run count

const qrWaveSamples = Array.from({ length: 24 }, () => 0.03);
let qrWavePhase = 0;
let qrWaveTargetEnergy = 0.03;
let qrWaveCurrentEnergy = 0.03;
let qrWaveAnimationFrame = null;
let qrWaveLastTick = 0;

function normalizeSessionId(payload) {
  if (!payload) return null;
  if (typeof payload === "string") return payload;
  return payload.session_id || payload.sessionId || payload.id || null;
}

function isViewingActiveLiveSession(sessionId = null) {
  if (!document.querySelector("#view-detail.active")) return false;
  if (!state.liveSessionId || state.currentSessionId !== state.liveSessionId) return false;
  return !sessionId || sessionId === state.liveSessionId;
}

function renderQuickRecordWaveform(energy) {
  const livePath = document.getElementById("qr-wave-live");
  const peakPath = document.getElementById("qr-wave-peak");
  if (!livePath || !peakPath) return;

  qrWaveSamples.shift();
  qrWaveSamples.push(energy);
  qrWavePhase = (qrWavePhase + 0.58) % (Math.PI * 2);

  livePath.setAttribute("d", buildQuickRecordWavePath(qrWaveSamples, { phase: qrWavePhase, amplitude: 14, scale: 1 }));
  peakPath.setAttribute("d", buildQuickRecordWavePath(qrWaveSamples, { phase: qrWavePhase + 0.65, amplitude: 12, scale: 0.72 }));
}

function updateQuickRecordWaveform(micVol, sysVol) {
  const combined = Math.max(Number(micVol) || 0, Number(sysVol) || 0);
  qrWaveTargetEnergy = shapeQuickRecordVolume(combined);
}

function tickQuickRecordWaveform(timestamp = 0) {
  if (timestamp - qrWaveLastTick > 48) {
    const isRecording = Boolean(document.getElementById("quick-record-toggle-btn")?.classList.contains("recording"));
    const targetEnergy = quickRecordAnimationEnergy(qrWaveTargetEnergy, { isRecording });
    qrWaveCurrentEnergy = smoothQuickRecordEnergy(qrWaveCurrentEnergy, targetEnergy);
    renderQuickRecordWaveform(qrWaveCurrentEnergy);
    qrWaveTargetEnergy = smoothQuickRecordEnergy(qrWaveTargetEnergy, 0, 0.1, 0.16);
    qrWaveLastTick = timestamp;
  }

  qrWaveAnimationFrame = window.requestAnimationFrame(tickQuickRecordWaveform);
}

function ensureQuickRecordWaveformLoop() {
  if (qrWaveAnimationFrame !== null) return;
  qrWaveAnimationFrame = window.requestAnimationFrame(tickQuickRecordWaveform);
}

function resetLivePreviewSurface() {
  // Clear per-segment materialization state
  liveSequenceState.clear();

  const content = document.getElementById("transcript-content");
  if (content) {
    content.classList.add("live-transcript-paper");
    content.innerHTML =
      '<div class="live-empty-state"><span class="live-status-dot warming"></span> Loading transcription model…</div>';
  }

  const copyBtn = document.getElementById("live-copy-btn");
  if (copyBtn) copyBtn.style.display = "none";
}

function syncSidebarRecordingButton(isRecording) {
  const btn = document.getElementById("quick-record-toggle-btn");
  const label = btn ? btn.querySelector(".sidebar-record-label") : null;
  if (btn) {
    btn.classList.toggle("recording", Boolean(isRecording));
    btn.dataset.busy = "false";
  }
  if (label) {
    label.textContent = isRecording ? "Recording" : "Quick Record";
  }
}

// ─── Tauri Backend Real-Time Event Hooks ────────────────

export function initLiveEventHooks() {
  if (!window.__TAURI__) return;
  ensureQuickRecordWaveformLoop();
  const listen = window.__TAURI__.event.listen;

  listen("audio-volume", (event) => {
    let payload = event.payload;
    let micVol = 0, sysVol = 0;
    if (typeof payload === "object" && payload !== null) {
      micVol = payload.mic_rms || 0;
      sysVol = payload.sys_rms || 0;
    } else {
      micVol = payload || 0;
    }

    // Drive compact recording header mini-waveform bars
    const micNorm = Math.min(1, micVol / 80);
    const sysNorm = Math.min(1, sysVol / 80);
    updateQuickRecordWaveform(micVol, sysVol);

    // Gold bars (mic) - wf-1, wf-2, wf-3
    const wf1 = document.querySelector('.rec-mini-waveform .wf-1');
    const wf2 = document.querySelector('.rec-mini-waveform .wf-2');
    const wf3 = document.querySelector('.rec-mini-waveform .wf-3');
    if (wf1) wf1.style.transform = `scaleY(${Math.max(0.1, micNorm * 0.6 + Math.random() * 0.2)})`;
    if (wf2) wf2.style.transform = `scaleY(${Math.max(0.2, micNorm * 1.0 + Math.random() * 0.2)})`;
    if (wf3) wf3.style.transform = `scaleY(${Math.max(0.1, micNorm * 0.8 + Math.random() * 0.2)})`;

    // Blue bars (sys) - wf-4, wf-5, wf-6
    const wf4 = document.querySelector('.rec-mini-waveform .wf-4');
    const wf5 = document.querySelector('.rec-mini-waveform .wf-5');
    const wf6 = document.querySelector('.rec-mini-waveform .wf-6');
    if (wf4) wf4.style.transform = `scaleY(${Math.max(0.1, sysNorm * 0.5 + Math.random() * 0.15)})`;
    if (wf5) wf5.style.transform = `scaleY(${Math.max(0.15, sysNorm * 0.9 + Math.random() * 0.15)})`;
    if (wf6) wf6.style.transform = `scaleY(${Math.max(0.1, sysNorm * 0.7 + Math.random() * 0.15)})`;
  });

  function findLiveBubbleForSource(content, source) {
    const bubbles = Array.from(
      content.querySelectorAll(`.live-interim-bubble[data-source="${source}"]`),
    );
    return bubbles[bubbles.length - 1] || null;
  }

  function findSpeculativeBubbleForSource(content, source) {
    const bubbles = Array.from(
      content.querySelectorAll(`.live-speculative-bubble[data-source="${source}"]`),
    );
    return bubbles[bubbles.length - 1] || null;
  }

  function clearSpeculativeBubblesForSource(content, source) {
    content
      .querySelectorAll(`.live-speculative-bubble[data-source="${source}"]`)
      .forEach((bubble) => bubble.remove());
  }

  listen("transcript-speculative", (event) => {
    if (!SHOW_SPECULATIVE_TRANSCRIPT) return;

    const payload = event.payload;
    const txt = escapeHtml(payload.text);

    const content = document.getElementById("transcript-content");
    if (!content || !document.querySelector('#view-detail.active') || state.currentSessionId !== state.liveSessionId) return;

    const emptyState = content.querySelector('.live-empty-state');
    if (emptyState) emptyState.remove();
    content.classList.add("live-transcript-paper");
    document.getElementById("view-detail").style.display = '';

    let bubble = findSpeculativeBubbleForSource(content, payload.source);
    if (!bubble) {
      bubble = document.createElement("div");
      bubble.className = `live-interim-bubble live-speculative-bubble source-${payload.source} fade-in`;
      bubble.setAttribute("data-source", payload.source);
      bubble.dataset.finalized = "false";

      const label = payload.source === "mic" ? "Me" : "Speaker";
      const icon = getSpeakerIcon(payload.source);

      bubble.innerHTML = `
          <div class="bubble-meta">${icon} <span class="speaker-label">${label}</span><span class="speculative-label">Live</span></div>
          <div class="bubble-content"><span class="live-text">${txt}</span></div>
      `;
      content.appendChild(bubble);
    } else {
      const span = bubble.querySelector(".live-text");
      if (span) span.innerHTML = txt;
    }

    initScrollController();
    requestAnimationFrame(autoScroll);
  });

  listen("transcript-delta", (event) => {
    const payload = event.payload;
    const txt = escapeHtml(payload.text);

    const content = document.getElementById("transcript-content");
    // Only update if there's an active recording being viewed
    if (!content || !document.querySelector('#view-detail.active') || state.currentSessionId !== state.liveSessionId) return;

    const emptyState = content.querySelector('.live-empty-state');
    if (emptyState) emptyState.remove();
    content.classList.add("live-transcript-paper");

    // Ensure the live preview area is visible if it was hidden
    document.getElementById("view-detail").style.display = '';

    let last = findLiveBubbleForSource(content, payload.source);
    if (!last) {
        last = document.createElement("div");
        
        last.className = `live-interim-bubble source-${payload.source} fade-in`;
        last.setAttribute('data-source', payload.source);
        last.dataset.finalized = "false";
        
        const label = payload.source === "mic" ? "Me" : "Speaker";
        const icon = getSpeakerIcon(payload.source);
        
        last.innerHTML = `
            <div class="bubble-meta">${icon} <span class="speaker-label">${label}</span></div>
            <div class="bubble-content"><span class="live-text">${txt}</span></div>
        `;
        content.appendChild(last);
    } else {
        const span = last.querySelector('.live-text');
        if (span) {
          const needsSeparator = last.dataset.finalized === "true" && span.textContent.trim().length > 0;
          span.innerHTML += `${needsSeparator ? " " : ""}${txt}`;
          last.dataset.finalized = "false";
        }
    }
    
    initScrollController();
    requestAnimationFrame(autoScroll);
  });

  listen("transcript-segment", (event) => {
    const payload = event.payload;
    const txt = escapeHtml(payload.text);
    const isCommittedOnlyModel = payload.model === "parakeet-tdt-0.6b-v2";
    
    const content = document.getElementById("transcript-content");
    // Only update if there's an active recording being viewed
    if (!content || !document.querySelector('#view-detail.active') || state.currentSessionId !== state.liveSessionId) return;

    // Clear empty state if it's the first time
    const emptyState = content.querySelector('.live-empty-state');
    if (emptyState) emptyState.remove();
    content.classList.add("live-transcript-paper");

    // Ensure the live preview area is visible if it was hidden
    document.getElementById("view-detail").style.display = '';

    if (payload.emitted_at_ms) {
      const uiDelayMs = Date.now() - Number(payload.emitted_at_ms);
      console.debug("[live-stt]", {
        model: payload.model,
        source: payload.source,
        speechStart: payload.speech_start_seconds,
        speechEnd: payload.speech_end_seconds,
        decodeMs: payload.decode_ms,
        uiDelayMs,
        chars: (payload.text || "").length,
      });
    }

    clearSpeculativeBubblesForSource(content, payload.source);

    // Find the last live segment matching this source
    let last = findLiveBubbleForSource(content, payload.source);
    if (!isCommittedOnlyModel && last && last.getAttribute('data-source') === payload.source) {
      // Replace its text with the punctuated, properly-cased version
      const span = last.querySelector('.live-text');
      if (span) {
        const existingText = span.textContent || "";
        const finalText = payload.text || "";
        const existingWords = existingText.trim().split(/\s+/).filter(Boolean).length;
        const finalLooksLikeFragment =
          existingWords >= 3 &&
          finalText.trim().length < existingText.trim().length * 0.55;

        if (!finalLooksLikeFragment) {
          span.innerHTML = txt;
        }
        last.dataset.finalized = "true";
      }
    } else {
      // If no interim bubble exists for this source, create one immediately
      last = document.createElement("div");
      last.className = `live-interim-bubble source-${payload.source} fade-in`;
      last.setAttribute('data-source', payload.source);
      last.dataset.finalized = "true";
      
      const label = payload.source === "mic" ? "Me" : "Speaker";
      const icon = getSpeakerIcon(payload.source);
      
      last.innerHTML = `
          <div class="bubble-meta">${icon} <span class="speaker-label">${label}</span></div>
          <div class="bubble-content"><span class="live-text">${txt}</span></div>
      `;
      content.appendChild(last);
    }
    
    // Keep same-source speech in the same visible bubble so small recognizer
    // revisions do not appear to replace the previous transcript.
    if (last) {
      last.dataset.finalized = "true";
    }

    initScrollController();
    requestAnimationFrame(autoScroll);
  });

  // Smart Scroll Controller
  const scrollCtrl = { userHolding: false, snapTimer: null, container: null };

  function initScrollController() {
    const area = document.getElementById("view-detail");
    if (!area || scrollCtrl.container === area) return;
    scrollCtrl.container = area;

    area.addEventListener("wheel", () => {
      scrollCtrl.userHolding = true;
      clearTimeout(scrollCtrl.snapTimer);
      scrollCtrl.snapTimer = setTimeout(() => {
        scrollCtrl.userHolding = false;
        snapToBottom(true);
      }, 2000);
    }, { passive: true });

    area.addEventListener("pointerdown", () => {
      scrollCtrl.userHolding = true;
      clearTimeout(scrollCtrl.snapTimer);
    });

    const onRelease = () => {
      if (!scrollCtrl.userHolding) return;
      clearTimeout(scrollCtrl.snapTimer);
      scrollCtrl.snapTimer = setTimeout(() => {
        scrollCtrl.userHolding = false;
        snapToBottom(true);
      }, 1500);
    };
    area.addEventListener("pointerup", onRelease);
    window.addEventListener("pointerup", onRelease);
  }

  function snapToBottom(smooth = false) {
    if (!scrollCtrl.container) return;
    if (!isViewingActiveLiveSession()) return;
    if (smooth) {
      scrollCtrl.container.scrollTo({ top: scrollCtrl.container.scrollHeight, behavior: "smooth" });
      return;
    }
    scrollCtrl.container.scrollTop = scrollCtrl.container.scrollHeight;
  }

  function autoScroll() {
    if (!isViewingActiveLiveSession()) return;
    if (scrollCtrl.userHolding) return;
    snapToBottom();
  }

  function parseSequenceId(id) {
    return String(id ?? "").split("-")[0] || "";
  }

  function getSpeakerIcon(source) {
    return source === "mic"
      ? '<svg class="icon icon-sm" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 2a3 3 0 0 0-3 3v7a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3Z"/><path d="M12 22a8 8 0 0 0 8-8v-2h-2v2a6 6 0 0 1-12 0v-2H4v2a8 8 0 0 0 8 8Z"/></svg>'
      : '<svg class="icon icon-sm" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="4" y="2" width="16" height="20" rx="2" ry="2"/><circle cx="12" cy="14" r="4"/><path d="M12 6h.01"/></svg>';
  }

  function getSpeakerLabel(source, rawSpeaker) {
    return source === "mic"
      ? "Me"
      : sessionSpeakerRenameMapping.get(rawSpeaker) || rawSpeaker;
  }

  function ensureBubbleStructure(bubble) {
    let contentEl = bubble.querySelector(".bubble-content");
    if (!contentEl) {
      contentEl = document.createElement("div");
      contentEl.className = "bubble-content";
      bubble.appendChild(contentEl);
    }

    let committedEl = contentEl.querySelector(".committed");
    if (!committedEl) {
      committedEl = document.createElement("span");
      committedEl.className = "committed";
      contentEl.appendChild(committedEl);
    }

    let interimEl = contentEl.querySelector(".interim");
    if (!interimEl) {
      interimEl = document.createElement("span");
      interimEl.className = "interim";
      contentEl.appendChild(interimEl);
    }

    let cursorEl = contentEl.querySelector(".typing-cursor");
    if (!cursorEl) {
      cursorEl = document.createElement("span");
      cursorEl.className = "typing-cursor";
      contentEl.appendChild(cursorEl);
    }

    return { contentEl, committedEl, interimEl, cursorEl };
  }

  function ensureSpeakerRenameHandler(bubble) {
    const labelSpan = bubble.querySelector(".speaker-label");
    if (!labelSpan || labelSpan.hasAttribute("data-editable")) return;

    labelSpan.setAttribute("data-editable", "true");
    labelSpan.style.cursor = "pointer";
    labelSpan.addEventListener("click", () => {
      if (bubble.getAttribute("data-source") !== "sys" || labelSpan.isEditing) return;

      labelSpan.isEditing = true;
      const oldName = labelSpan.textContent;
      const rawSpeaker = labelSpan.getAttribute("data-raw-speaker");
      const input = document.createElement("input");
      input.type = "text";
      input.value = oldName;
      input.className = "speaker-rename-input";
      input.style.cssText = "background: transparent; border: 1px solid var(--am-border); color: inherit; font-size: inherit; font-family: inherit; width: 100px; padding: 0 4px; border-radius: 4px;";

      const save = async () => {
        if (!labelSpan.isEditing) return;

        labelSpan.isEditing = false;
        const newName = input.value.trim() || oldName;
        document.querySelectorAll(".speaker-label").forEach((speakerLabel) => {
          if (speakerLabel.getAttribute("data-raw-speaker") === rawSpeaker) {
            speakerLabel.textContent = newName;
            speakerLabel.isEditing = false;
          }
        });

        if (newName !== oldName) {
          sessionSpeakerRenameMapping.set(rawSpeaker, newName);
          await api.renameSpeaker(rawSpeaker, newName);
        }
      };

      input.addEventListener("blur", save);
      input.addEventListener("keydown", (e) => {
        if (e.key === "Enter") {
          e.preventDefault();
          input.blur();
        } else if (e.key === "Escape") {
          input.value = oldName;
          input.blur();
        }
      });

      labelSpan.textContent = "";
      labelSpan.appendChild(input);
      input.focus();
      input.select();
    });
  }

  function syncBubbleMeta(bubble, run) {
    const { source, speaker, sequenceId } = run;
    const identityChanged =
      bubble.getAttribute("data-speaker") !== speaker ||
      bubble.getAttribute("data-source") !== source;

    bubble.className = `live-interim-bubble source-${source}`;
    bubble.setAttribute("data-sequence-id", sequenceId);
    bubble.setAttribute("data-speaker", speaker);
    bubble.setAttribute("data-source", source);

    let metaEl = bubble.querySelector(".bubble-meta");
    if (!metaEl || identityChanged) {
      if (!metaEl) {
        metaEl = document.createElement("div");
        metaEl.className = "bubble-meta";
        bubble.prepend(metaEl);
      }
      metaEl.innerHTML = `${getSpeakerIcon(source)} <span class="speaker-label" data-raw-speaker="${speaker}">${getSpeakerLabel(source, speaker)}</span>`;
    }

    const labelSpan = bubble.querySelector(".speaker-label");
    if (labelSpan) {
      labelSpan.setAttribute("data-raw-speaker", speaker);
      labelSpan.title = source === "sys" ? "Click to rename speaker" : "";
      if (!labelSpan.isEditing) {
        labelSpan.textContent = getSpeakerLabel(source, speaker);
      }
    }

    ensureSpeakerRenameHandler(bubble);
    ensureBubbleStructure(bubble);

    if (identityChanged) {
      bubble.dataset.renderText = "";
      const { committedEl, interimEl } = ensureBubbleStructure(bubble);
      committedEl.textContent = "";
      interimEl.textContent = "";
    }
  }

  function createSequenceBubble(container, run) {
    const bubble = document.createElement("div");
    bubble.className = `live-interim-bubble source-${run.source} entering is-interim`;
    bubble.setAttribute("data-sequence-id", run.sequenceId);
    bubble.setAttribute("data-speaker", run.speaker);
    bubble.setAttribute("data-source", run.source);
    bubble.dataset.renderText = "";
    bubble.innerHTML = `<div class="bubble-meta">${getSpeakerIcon(run.source)} <span class="speaker-label" data-raw-speaker="${run.speaker}">${getSpeakerLabel(run.source, run.speaker)}</span></div><div class="bubble-content"><span class="committed"></span><span class="interim"></span><span class="typing-cursor"></span></div>`;
    container.appendChild(bubble);
    ensureSpeakerRenameHandler(bubble);
    requestAnimationFrame(() => {
      bubble.classList.remove("entering");
    });
    return bubble;
  }

  function getSequenceBubbles(container, sequenceId) {
    return Array.from(
      container.querySelectorAll(`.live-interim-bubble[data-sequence-id="${sequenceId}"]`),
    );
  }

  function renderBubbleText(bubble, committedText, interimText, isFinal) {
    const { committedEl, interimEl } = ensureBubbleStructure(bubble);
    const previousText = bubble.dataset.renderText || "";
    const nextText = `${committedText || ""}${interimText || ""}`;
    const previousWords = previousText.trim().split(/\s+/).filter(Boolean).length;
    const nextLooksLikeFragment =
      previousWords >= 3 &&
      nextText.trim().length > 0 &&
      nextText.trim().length < previousText.trim().length * 0.55;

    if (nextLooksLikeFragment) {
      bubble.classList.remove("is-typing", "is-interim");
      bubble.classList.add("is-final");
      return;
    }

    committedEl.textContent = committedText || "";
    interimEl.textContent = interimText || "";
    bubble.dataset.renderText = nextText;

    if (isFinal) {
      bubble.classList.remove("is-typing", "is-interim");
      bubble.classList.add("is-final");
      return;
    }

    bubble.classList.remove("is-final");
    bubble.classList.add("is-interim", "is-typing");
  }

  function trimLiveBubbleHistory(container) {
    while (container.children.length > 30) {
      const child = container.firstElementChild;
      if (!child) break;
      const sequenceId = child.getAttribute("data-sequence-id");
      if (
        sequenceId &&
        container.querySelectorAll(`.live-interim-bubble[data-sequence-id="${sequenceId}"]`).length <= 1
      ) {
        liveSequenceState.delete(sequenceId);
      }
      container.removeChild(child);
    }
  }

  function reconcileSequenceRuns(container, envelope) {
    const sequenceId = String(envelope.sequence_id ?? "");
    const runs = Array.isArray(envelope.runs) ? envelope.runs : [];
    if (!sequenceId || runs.length === 0) return;

    let sequenceBubbles = getSequenceBubbles(container, sequenceId);

    for (const bubble of sequenceBubbles) {
      const { interimEl } = ensureBubbleStructure(bubble);
      interimEl.textContent = "";
      bubble.classList.remove("is-typing");
    }

    runs.forEach((run, index) => {
      const speaker = run.speaker || "Speaker";
      let bubble = sequenceBubbles[index];
      if (!bubble) {
        bubble = createSequenceBubble(container, {
          sequenceId,
          source: run.source || envelope.source || "sys",
          speaker,
        });
        sequenceBubbles = getSequenceBubbles(container, sequenceId);
      }

      syncBubbleMeta(bubble, {
        sequenceId,
        source: run.source || envelope.source || "sys",
        speaker,
      });
      renderBubbleText(
        bubble,
        String(run.committed_text || ""),
        String(run.interim_text || ""),
        Boolean(run.is_final),
      );
      bubble.setAttribute("data-run-index", String(index));
    });

    sequenceBubbles.slice(runs.length).forEach((bubble) => bubble.remove());
    liveSequenceState.set(sequenceId, runs.length);
  }

  listen("transcription-live-v2", (event) => {
    const envelope = event.payload;
    if (!envelope || envelope.sequence_id === undefined) return;
    const sessionId = normalizeSessionId(envelope);
    if (!isViewingActiveLiveSession(sessionId)) return;

    const container = document.getElementById("transcript-content");
    if (!container) return;

    const emptyState = container.querySelector(".live-empty-state");
    if (emptyState) emptyState.remove();
    container.classList.add("live-transcript-paper");

    initScrollController();

    reconcileSequenceRuns(container, envelope);

    trimLiveBubbleHistory(container);
    requestAnimationFrame(autoScroll);
  });
  // Global listener for completion
  listen("transcription-finished", (event) => {
    let sessionId = normalizeSessionId(event.payload);
    if (!sessionId) return;
    console.info("Transcription finished for", sessionId);
    if (window.__isTranscribing) window.__isTranscribing.delete(sessionId);
    syncSidebarRecordingButton(false);

    const banner = document.getElementById("recording-banner");
    if (banner) banner.style.display = "none";

    // Don't clear bubbles so they stay on screen
    const container = document.getElementById("transcript-content");
    if (container) {
      // Just ensure no loading state is shown over the bubbles
      const emptyState = container.querySelector(".live-empty-state");
      if (emptyState) emptyState.remove();
      container.classList.add("live-transcript-paper");
    }

    import("./sessions.js").then((m) => {
      m.loadSessions();
      m.openSession(sessionId);
    });

    showToast("Recording finished. Transcript ready!");
  });

  // Auto-navigate to session when recording stops
  listen("recording-stopped", (event) => {
    let session_id = normalizeSessionId(event.payload);
    if (!session_id) return;
    if (event.payload && event.payload.draft_ready) {
      showToast("Draft transcript ready. Improving quality in the background.");
    }
    syncSidebarRecordingButton(false);
    syncLiveActionRail({ isActive: false, hasTranscript: false });
    stopLivePolling();
    if (state.liveSessionId === session_id) {
      state.setLiveSessionId(null);
    }
    syncMeetingContextToggle({ enabled: false, isRecording: false });
    window.__isTranscribing = window.__isTranscribing || new Set();
    window.__isTranscribing.add(session_id);
    import("./sessions.js").then((m) => {
      m.loadSessions();
      m.openSession(session_id);
    });
  });

  listen("live-debug-log", (event) => {
    let msg = event.payload;
    window.liveBackendLogs = window.liveBackendLogs || [];
    window.liveBackendLogs.push(msg);
    if (window.liveBackendLogs.length > 50) window.liveBackendLogs.shift();
  });
}

// ─── Live Transcript Polling (during recording) ──────

export function startLivePolling() {
  // Live transcription is event-driven. The old polling renderer rewrites
  // #transcript-content from stale V1 buffers and can erase active bubbles.
}

export function stopLivePolling() {
  if (state.livePollingInterval) {
    clearInterval(state.livePollingInterval);
    state.setLivePollingInterval(null);
  }
}

export function syncLiveActionRail({ isActive = false, hasTranscript = false } = {}) {
  const controlBar = document.getElementById("live-control-bar");
  const recInfo = document.getElementById("live-rec-info");
  const catchMeUpBtn = document.getElementById("live-catch-me-up-btn");
  const copyBtn = document.getElementById("live-copy-btn");
  const statusEl = document.getElementById("live-preview-status");

  if (controlBar) controlBar.style.display = isActive ? "flex" : "none";
  if (recInfo) recInfo.style.display = isActive ? "flex" : "none";
  if (catchMeUpBtn) catchMeUpBtn.style.display = isActive ? "inline-flex" : "none";
  if (copyBtn) copyBtn.style.display = isActive && hasTranscript ? "inline-flex" : "none";
  if (statusEl) {
    statusEl.innerHTML = isActive
      ? '<span class="live-status-dot"></span> Recording'
      : "Stopped";
  }
}

async function pollLiveTranscript() {
  if (
    !state.currentSessionId ||
    state.currentSessionId !== state.liveSessionId
  ) {
    stopLivePolling();
    return;
  }

  try {
    const data = await api.getLiveTranscript(state.currentSessionId);
    const content = document.getElementById("transcript-content");
    if (!content) return;
    content.classList.add("live-transcript-paper");

    if (data.segments && data.segments.length > 0) {
      let currentSource = null;
      
      const html = data.segments
        .map((s, idx) => {
          const label = s.source === "mic" ? "Me" : (s.speaker || "Speaker");
          const icon = getSpeakerIcon(s.source);
          
          let isConsecutive = false;
          if (s.source === currentSource) {
              isConsecutive = true;
          }
          currentSource = s.source;

          return `
            <div class="live-interim-bubble source-${s.source} fade-in ${isConsecutive ? 'consecutive-bubble' : ''}" data-source="${s.source}">
                <div class="bubble-meta">${icon} <span class="speaker-label">${label}</span></div>
                <div class="bubble-content"><span class="live-text">${escapeHtml(s.text)}</span></div>
            </div>`;
        })
        .join("");

      const statusDot =
        data.status === "listening"
          ? '<span class="live-status-dot"></span> Listening…'
          : data.status === "warming_up"
            ? '<span class="live-status-dot warming"></span> Loading model…'
            : "";

      content.innerHTML = `<div class="live-draft-banner">
                <span class="draft-badge">LIVE DRAFT</span>
                <span class="live-status">${statusDot}</span>
            </div>${html}`;

      const isNearBottom =
        content.scrollHeight - content.scrollTop - content.clientHeight < 250;
      if (isNearBottom) {
        content.scrollTop = content.scrollHeight;
      }
    } else if (data.status === "warming_up") {
      content.innerHTML =
        '<div class="live-draft-banner"><span class="draft-badge">LIVE</span><span class="live-status"><span class="live-status-dot warming"></span> Loading transcription model…</span></div>';
    } else if (data.status === "listening") {
      content.innerHTML =
        '<div class="live-draft-banner"><span class="draft-badge">LIVE</span><span class="live-status"><span class="live-status-dot"></span> Listening… Speak into your microphone.</span></div>';
    }
  } catch (e) {
    console.error("Live transcript poll failed:", e);
  }
}

// ─── Standalone Live Preview ──────────────────────────

export async function toggleLivePreview() {
  if (state.previewRunning) {
    await stopLivePreview();
  } else {
    window.liveBackendLogs = [];
    await startLivePreview();
  }
}

async function startLivePreview() {
  const area = document.getElementById("view-detail");

  resetLivePreviewSurface();

  try {
    const data = await api.startLivePreview();
    if (!data.success) {
      showToast("Failed to start: " + (data.error || "Unknown error"));
      return;
    }
    if (data.session_id) {
      state.setLiveSessionId(data.session_id);
    }
  } catch (e) {
    showToast("Failed to start live preview");
    return;
  }

  state.setPreviewRunning(true);
  state.setPreviewStartTs(Date.now());

  // Show recording info + bubbles area
  syncLiveActionRail({ isActive: true, hasTranscript: false });
  if (area) area.style.display = 'block';
  syncMeetingContextToggle({ enabled: false, isRecording: true });

  state.setPreviewPollInterval(setInterval(pollLivePreview, 800));
  pollLivePreview();
  state.setPreviewElapsedInterval(setInterval(updatePreviewElapsed, 1000));
}

export async function stopLivePreview() {
  if (state.previewPollInterval) {
    clearInterval(state.previewPollInterval);
    state.setPreviewPollInterval(null);
  }
  if (state.previewElapsedInterval) {
    clearInterval(state.previewElapsedInterval);
    state.setPreviewElapsedInterval(null);
  }

  try {
    await api.stopLivePreview();
  } catch (e) { console.warn('stopLivePreview backend call failed:', e); }

  state.setPreviewRunning(false);
  state.setPreviewStartTs(null);
  state.setPreviewModelInfo("");

  // Hide recording info
  syncLiveActionRail({ isActive: false, hasTranscript: false });
  const debugPanel = document.getElementById("live-debug-panel");
  if (debugPanel) debugPanel.style.display = "none";
  syncMeetingContextToggle({ enabled: false, isRecording: false });
}

export async function toggleMeetingContextCapture() {
  const toggle = document.getElementById("live-meeting-context-toggle");
  const desired = Boolean(toggle?.checked);
  const status = await api.setMeetingContextEnabled(desired);

  if (status.error) {
    showToast(`Screen context: ${status.error}`);
  }

  syncMeetingContextToggle({
    enabled: Boolean(status.enabled),
    isRecording: Boolean(status.is_recording),
  });
}

function updatePreviewElapsed() {
  if (!state.previewStartTs) return;
  const el = document.getElementById("live-preview-status");
  if (el && state.previewRunning) {
    el.innerHTML = `<span class="live-status-dot"></span> Recording · ${formatElapsed(state.previewStartTs)}`;
  }
}

export function toggleDebugMode() {
  state.setPreviewDebugMode(
    document.getElementById("live-debug-toggle").checked,
  );
  const area = document.getElementById("transcript-content");
  if (area) area.classList.toggle("hide-debug", !state.previewDebugMode);
  const debugPanel = document.getElementById("live-debug-panel");
  debugPanel.style.display = state.previewDebugMode ? "flex" : "none";
  if (state.previewRunning) pollLivePreview();
}

function updateVolumeMeter(source, rms) {
  const el = document.getElementById(`volume-${source}`);
  if (!el) return;
  const pct =
    rms > 0
      ? Math.min(
          100,
          Math.max(0, (Math.log10(rms * 100 + 1) / Math.log10(11)) * 100),
        )
      : 0;
  el.style.width = `${pct}%`;
  if (rms > 0.05) {
    el.style.background = "#e5b80b";
  } else if (rms > 0.005) {
    el.style.background = "var(--am-success)";
  } else {
    el.style.background = "var(--am-surface)";
  }
}

export async function pollLivePreview() {
  if (!state.previewRunning) return;

  try {
    const data = await api.getLivePreview();
    const content = document.getElementById("transcript-content");
    const statusEl = document.getElementById("live-preview-status");
    const copyBtn = document.getElementById("live-copy-btn");
    const debugPanel = document.getElementById("live-debug-panel");

    if (data.model) state.setPreviewModelInfo(data.model);

    if (data.volume) {
      updateVolumeMeter("mic", data.volume.mic_rms || 0);
      updateVolumeMeter("sys", data.volume.sys_rms || 0);
    }

    if (!content || !statusEl) return;

    const bubbleCount = content.querySelectorAll(".live-segment, .live-interim-bubble").length;
    if (bubbleCount > 0 && copyBtn) {
      copyBtn.style.display = "inline-flex";
    }

    const elapsed = formatElapsed(state.previewStartTs);

    if (data.status === "warming_up") {
      if (bubbleCount === 0) {
        content.innerHTML = `<div class="live-empty-state"><span class="live-status-dot warming"></span> Loading model${state.previewModelInfo ? " (" + state.previewModelInfo + ")" : ""}…</div>`;
      }
      statusEl.textContent = "Loading model…";
      if (data.model) state.setPreviewModelInfo(data.model);
    } else if (data.status === "listening") {
      if (bubbleCount === 0) {
        content.innerHTML =
          '<div class="live-empty-state"><span class="live-status-dot"></span> Listening… Speak into your microphone or play audio.</div>';
      }
      statusEl.innerHTML = `<span class="live-status-dot"></span> ${bubbleCount} segments · ${elapsed}`;
    } else if (data.status === "error") {
      statusEl.textContent = "Error — check logs";
    }

    if (state.previewDebugMode && debugPanel) {
      try {
        const segments = data.segments || [];
        const liveDebug = data.live_debug || null;
        const latencyMs = Number(liveDebug?.latency_ms) || 0;
        const audioMs = Number(liveDebug?.live_audio_ms || liveDebug?.full_audio_ms) || 0;
        const audioS = audioMs / 1000;
        const rtf = audioMs > 0 ? (latencyMs / audioMs).toFixed(2) : "?";
        const staleDropped = Number(liveDebug?.stale_results_dropped) || 0;
        debugPanel.innerHTML = `
                    <span>Model: <span class="debug-val">${state.previewModelInfo || "?"}</span></span>
                    <span>Segments: <span class="debug-val">${segments.length}</span></span>
                    <span>Avg: <span class="debug-val">${latencyMs}ms</span></span>
                    <span>Max: <span class="debug-val">${latencyMs}ms</span></span>
                    <span>Audio: <span class="debug-val">${audioS.toFixed(1)}s</span></span>
                    <span>RTF: <span class="debug-val">${rtf}</span></span>
                    <span>Stale: <span class="debug-val">${staleDropped}</span></span>
                    <span>Poll: <span class="debug-val">800ms</span></span>
                    <div style="width:100%; height:1px; background:rgba(255,255,255,0.1); margin:4px 0;"></div>
                    <div style="width:100%; max-height:80px; overflow-y:auto; font-size:9px; text-align:left; color:#999; word-break:break-all; flex: 1 1 100%;">
                        ${(window.liveBackendLogs || []).map((log) => `<div>${log}</div>`).join("")}
                    </div>
                `;
      } catch (err) {
        debugPanel.innerHTML = `<span>Debug Error: ${err.message}</span>`;
      }
      debugPanel.style.display = "flex";
    }
  } catch (e) {
    console.error("Preview poll failed:", e);
  }
}

export async function copyLiveTranscript() {
  try {
    const data = await api.getLivePreview();
    const segments = data.segments || [];
    if (!segments.length) return;

    const lines = segments.map((segment) => {
      const label =
        segment.source === "mic" ? "Me" : segment.speaker || "Speaker";
      return `[${segment.timestamp}] ${label}: ${segment.text}`;
    });

    await navigator.clipboard.writeText(lines.join("\n"));
    showToast("Transcript copied");
  } catch (e) {
    console.error("Failed to copy live transcript:", e);
    showToast("Failed to copy transcript");
  }
}
