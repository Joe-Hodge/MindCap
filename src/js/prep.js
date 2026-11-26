import { startRecording, getRecordingStatus } from './api.js';
import * as api from './api.js';

let prepInterval = null;
let prepStartTime = null;
let activeSessionId = null;

export async function startPrepRecording() {
    document.getElementById('prep-record-btn').style.display = 'none';
    document.getElementById('prep-recording-ui').style.display = 'flex';
    document.getElementById('prep-preview-area').style.display = 'none';
    document.getElementById('prep-action-ui').style.display = 'none';
    
    const res = await startRecording(false, false);
    if (!res.success) {
        alert("Failed to start prep recording: " + res.error);
        return;
    }
    
    setTimeout(async () => {
        const { invoke } = window.__TAURI__.core;
        const status = await getRecordingStatus();
        if (status.active) {
            activeSessionId = status.session_id;
            await invoke('update_session', {
                id: activeSessionId, title: "Pre-Meeting Prep", attendees: [], meetingType: "prep"
            });
        }
    }, 1000);

    prepStartTime = Date.now();
    prepInterval = setInterval(() => {
        const elapsed = Math.floor((Date.now() - prepStartTime) / 1000);
        const m = String(Math.floor(elapsed / 60)).padStart(2, '0');
        const s = String(elapsed % 60).padStart(2, '0');
        const el = document.getElementById('prep-timer');
        if (el) el.innerText = `${m}:${s}`;
    }, 1000);
}

export async function stopPrepRecording() {
    const { invoke } = window.__TAURI__.core;
    await invoke('stop_recording');
    clearInterval(prepInterval);
    
    document.getElementById('prep-recording-ui').style.display = 'none';
    
    // We need to transcribe it first before generating slides natively, but right now generate_slides
    // expects a transcript.
    // Actually our backend retro transcription does it asynchronously via event.
    // For simplicity, let's just wait for transcription to finish. 
    // We can just ask them to click "Generate Slides". When they do, we'll kick it off.
    document.getElementById('prep-action-ui').style.display = 'flex';
}

export async function generatePrepSlides() {
    if (!activeSessionId) return;

    document.getElementById('prep-action-ui').style.display = 'none';
    document.getElementById('prep-generating-ui').style.display = 'flex';
    document.getElementById('prep-preview-area').style.display = 'none';

    // Must retro-transcribe first
    const { invoke } = window.__TAURI__.core;
    await invoke('retro_transcribe', { id: activeSessionId });
    
    // We listen to transcription-finished and then call generateSlides.
}

export async function loadPrepSlides(sessionId) {
    activeSessionId = sessionId;
    const data = await api.getSlides(sessionId);
    if (!data) return;

    document.getElementById('prep-generating-ui').style.display = 'none';
    document.getElementById('prep-preview-area').style.display = 'block';

    const carousel = document.getElementById('prep-carousel');
    carousel.innerHTML = '';
    
    data.slides.forEach(slide => {
        let bulletsHtml = slide.bullets.map(b => `<li>${b}</li>`).join('');
        carousel.innerHTML += `
            <div class="prep-slide-card">
                <div class="prep-slide-title">${slide.title}</div>
                <ul class="prep-slide-bullets">${bulletsHtml}</ul>
                <div class="prep-slide-notes-header">Presenter Notes</div>
                <div class="prep-slide-notes">${slide.notes}</div>
            </div>
        `;
    });
}

export function scrollPrepCarousel(dir) {
    const carousel = document.getElementById('prep-carousel');
    carousel.scrollBy({ left: dir * 365, behavior: 'smooth' });
}

export async function exportSlidesHTML() {
    if (!activeSessionId) return;
    await api.exportSlidesHTML(activeSessionId);
}

export async function launchPresenter() {
    if (!activeSessionId) return;
    
    const { WebviewWindow } = window.__TAURI__.webviewWindow;
    const presenter = new WebviewWindow('presenter', {
        url: `presenter.html?sessionId=${activeSessionId}`,
        title: 'MindCap Presenter',
        fullscreen: true,
        decorations: false
    });
}

// Bind event listeners
if (window.__TAURI__?.event?.listen) {
    window.__TAURI__.event.listen('transcription-finished', async (event) => {
        if (event.payload === activeSessionId) {
            // Kick off slide generation
            const res = await api.generateSlides(activeSessionId);
            if (!res.success) {
                alert("Failed to generate slides: " + res.error);
                document.getElementById('prep-generating-ui').style.display = 'none';
                document.getElementById('prep-action-ui').style.display = 'flex';
            }
        }
    });

    window.__TAURI__.event.listen('slides-generated', (event) => {
        if (event.payload === activeSessionId) {
            loadPrepSlides(event.payload);
        }
    });
}
