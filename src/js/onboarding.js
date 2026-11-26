import * as api from './api.js';
import { saveSettings } from './settings.js';

let currentLlmRec = null;
let currentSttRec = null;

const MODEL_URLS = {
    "gemma-4-E4B-it-Q4_K_M.gguf": "https://huggingface.co/ggml-org/gemma-4-E4B-it-GGUF/resolve/main/gemma-4-E4B-it-Q4_K_M.gguf",
    "gemma-4-12b-it-Q4_K_M.gguf": "https://huggingface.co/unsloth/gemma-4-12b-it-GGUF/resolve/main/gemma-4-12b-it-Q4_K_M.gguf",
    "Ministral-3-3B-Instruct-2512-Q4_K_M.gguf": "https://huggingface.co/mistralai/Ministral-3-3B-Instruct-2512-GGUF/resolve/main/Ministral-3-3B-Instruct-2512-Q4_K_M.gguf",
    "Qwen2.5-1.5B-Instruct-Q4_K_M.gguf": "https://huggingface.co/Qwen/Qwen2.5-1.5B-Instruct-GGUF/resolve/main/qwen2.5-1.5b-instruct-q4_k_m.gguf",
    "Llama-3.2-3B-Instruct-Q4_K_M.gguf": "https://huggingface.co/bartowski/Llama-3.2-3B-Instruct-GGUF/resolve/main/Llama-3.2-3B-Instruct-Q4_K_M.gguf",
    "Llama-3.1-8B-Instruct-Q4_K_M.gguf": "https://huggingface.co/bartowski/Meta-Llama-3.1-8B-Instruct-GGUF/resolve/main/Meta-Llama-3.1-8B-Instruct-Q4_K_M.gguf",
};

export function shouldSkipOnboarding({ demoMode = false, onboarded = false } = {}) {
    return demoMode || onboarded;
}

export function initOnboarding({ skip = false } = {}) {
    if (shouldSkipOnboarding({
        demoMode: skip,
        onboarded: localStorage.getItem('mindcap_onboarded') === 'true',
    })) {
        const wizard = document.getElementById('onboarding-wizard');
        const sidebar = document.querySelector('.app-sidebar');
        const content = document.querySelector('.app-content');
        if (wizard) wizard.style.display = 'none';
        if (sidebar) sidebar.style.display = 'flex';
        if (content) content.style.display = 'flex';
        return false; // Skip
    }
    
    const wizard = document.getElementById('onboarding-wizard');
    const sidebar = document.querySelector('.app-sidebar');
    const content = document.querySelector('.app-content');
    if (wizard) wizard.style.display = 'flex';
    if (sidebar) sidebar.style.display = 'none';
    if (content) content.style.display = 'none';
    return true; // Wizard active
}

function showStep(num) {
    document.querySelectorAll('.ob-step').forEach(el => {
        el.classList.remove('active');
        el.style.display = 'none';
    });
    const step = document.getElementById(`ob-step-${num}`);
    if (step) {
        step.style.display = 'flex';
        // Need to force reflow for animation
        void step.offsetWidth; 
        step.classList.add('active');
    }
}

export async function obStartHardwareScan() {
    showStep(2);
    
    try {
        const hardware = await api.getHardwareProfile();
        // Simulate a tiny delay for effect
        setTimeout(() => {
            document.getElementById('ob-scanning').style.display = 'none';
            document.getElementById('ob-results').style.display = 'block';
            
            // Map hardware
            let ramGb = hardware.total_ram_gb.toFixed(1);
            let desc = `Detected: ${hardware.os} with ${ramGb}GB RAM`;
            if (hardware.gpu_vram_gb > 0) {
                let vramGb = hardware.gpu_vram_gb.toFixed(1);
                desc += ` & ${vramGb}GB VRAM`;
            }
            document.getElementById('ob-hardware-desc').textContent = desc;
            
            // Display recommendations
            currentLlmRec = hardware.recommended_llm_model;
            document.getElementById('ob-rec-llm').textContent = formatModelName(currentLlmRec);
            
            currentSttRec = hardware.recommended_stt_model;
            document.getElementById('ob-rec-stt').textContent = formatModelName(currentSttRec);
            
        }, 1200);
    } catch (e) {
        console.error("Hardware scan failed", e);
        // Fallback
        currentLlmRec = "gemma-4-E4B-it-Q4_K_M.gguf";
        currentSttRec = "Cohere Transcribe";
        
        document.getElementById('ob-hardware-desc').textContent = "Unable to scan hardware. Showing generic recommendations.";
        document.getElementById('ob-rec-llm').textContent = formatModelName(currentLlmRec);
        document.getElementById('ob-rec-stt').textContent = formatModelName(currentSttRec);
        
        document.getElementById('ob-scanning').style.display = 'none';
        document.getElementById('ob-results').style.display = 'block';
    }
}

function formatModelName(filename) {
    if (!filename) return 'Unknown';
    if (filename.includes('gemma-4') && filename.includes('E4B')) return 'Gemma 4 E4B (Native)';
    if (filename.includes('gemma-4') && filename.toLowerCase().includes('12b')) return 'Gemma 4 12B IT (Native)';
    if (filename.includes('Ministral-3-3B')) return 'Ministral 3 3B (Native)';
    if (filename.includes('Qwen3.5')) return 'Qwen 3.5 4B (Native)';
    if (filename.includes('Qwen2.5')) return 'Qwen 2.5 (Native)';
    if (filename.includes('Cohere')) return 'Cohere Transcribe';
    return filename;
}

export async function obSelectMode(mode) {
    showStep(3);
    
    if (mode === 'local') {
        document.getElementById('ob-downloading-view').style.display = 'block';
        const llmModeEl = document.getElementById('set-llm-mode');
        if (llmModeEl) llmModeEl.value = 'managed';
        
        // Update DOM elements for settings so saveSettings captures them
        const llmModelEl = document.getElementById('set-llm-local-model');
        if (llmModelEl && currentLlmRec) llmModelEl.value = currentLlmRec;
        const sttModelEl = document.getElementById('set-stt-model');
        if (sttModelEl && currentSttRec) sttModelEl.value = currentSttRec;
        
        // Download the chosen LLM GGUF automatically
        if (currentLlmRec && MODEL_URLS[currentLlmRec]) {
            downloadInBackground(currentLlmRec);
        }
    } else {
        document.getElementById('ob-cloud-view').style.display = 'block';
        const llmModeEl = document.getElementById('set-llm-mode');
        if (llmModeEl) llmModeEl.value = 'custom';
    }
    
    try { saveSettings(); } catch(e) { console.warn('Settings save during onboarding failed:', e); }
}

async function downloadInBackground(filename) {
    const url = MODEL_URLS[filename];
    if (!url) return;
    
    // Bind to the exact UI in the onboarding
    const listener = (event) => {
        if (event.filename === filename) {
            const fill = document.getElementById('ob-progress-fill');
            const text = document.getElementById('ob-progress-text');
            if (fill) fill.style.width = `${event.percentage}%`;
            if (text) {
                const mb = (event.downloaded_bytes / 1024 / 1024).toFixed(1);
                const totalMb = (event.total_bytes / 1024 / 1024).toFixed(1);
                text.textContent = `${event.percentage.toFixed(1)}% (${mb}MB / ${totalMb}MB)`;
            }
        }
    };
    
    window.__MIndCapEvents = window.__MIndCapEvents || {};
    window.__MIndCapEvents.downloadProgress = listener;

    try {
        await api.download_model(url, filename);
        // Turn the UI completely full when done
        document.getElementById('ob-progress-fill').style.width = '100%';
        document.getElementById('ob-progress-text').textContent = 'Ready!';
        document.getElementById('ob-skip-hint').textContent = 'Download complete.';
    } catch (e) {
        console.error("BG Download errored", e);
    }
}

export function obFinish() {
    localStorage.setItem('mindcap_onboarded', 'true');
    
    const wizard = document.getElementById('onboarding-wizard');
    const sidebar = document.querySelector('.app-sidebar');
    const content = document.querySelector('.app-content');
    if (wizard) wizard.style.display = 'none';
    if (sidebar) sidebar.style.display = 'flex';
    if (content) content.style.display = 'flex';
}

// Global exposure
window.obStartHardwareScan = obStartHardwareScan;
window.obSelectMode = obSelectMode;
window.obFinish = obFinish;
