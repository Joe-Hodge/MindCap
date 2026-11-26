/* ═══════════════════════════════════════════════════════
   MINDCAP — Settings, Usage & Model Selector
   ═══════════════════════════════════════════════════════ */

import * as api from './api.js';
import { showToast } from './utils.js';

const DEFAULT_LOCAL_LLM = 'gemma-4-E4B-it-Q4_K_M.gguf';

// ─── Settings Load / Save ─────────────────────────────

export async function loadSettings() {
    try {
        const cfg = await api.getSettings();

        if(document.getElementById('set-llm-mode')) document.getElementById('set-llm-mode').value = cfg?.llm?.mode || 'managed';
        if(document.getElementById('set-licence-key')) document.getElementById('set-licence-key').value = cfg?.llm?.licence_key || '';
        if(document.getElementById('set-api-key')) document.getElementById('set-api-key').value = cfg?.llm?.api_key || '';
        if(document.getElementById('set-model')) document.getElementById('set-model').value = cfg?.llm?.model || 'google/gemini-2.5-flash';
        if(document.getElementById('set-base-url')) document.getElementById('set-base-url').value = cfg?.llm?.base_url || 'https://openrouter.ai/api/v1';
        
        if(document.getElementById('set-llm-local-model')) document.getElementById('set-llm-local-model').value = cfg?.llm?.local_model || DEFAULT_LOCAL_LLM;
        if(document.getElementById('set-language')) document.getElementById('set-language').value = cfg?.transcription?.language || 'auto';
        if(document.getElementById('set-fps')) document.getElementById('set-fps').value = cfg?.recording?.screen_fps || 30;

        if(document.getElementById('set-template-general')) document.getElementById('set-template-general').value = cfg?.templates?.general || '';
        if(document.getElementById('set-template-client')) document.getElementById('set-template-client').value = cfg?.templates?.client || '';
        if(document.getElementById('set-template-standup')) document.getElementById('set-template-standup').value = cfg?.templates?.standup || '';
        if(document.getElementById('set-template-interview')) document.getElementById('set-template-interview').value = cfg?.templates?.interview || '';

        toggleLlmMode();

        if(document.getElementById('set-kolab-enabled')) document.getElementById('set-kolab-enabled').checked = cfg?.kolab?.enabled || false;
        if(document.getElementById('set-kolab-url')) document.getElementById('set-kolab-url').value = cfg?.kolab?.push_url || '';
        if(document.getElementById('set-kolab-key')) document.getElementById('set-kolab-key').value = cfg?.kolab?.api_key || '';

        if(document.getElementById('set-ledger-enabled')) document.getElementById('set-ledger-enabled').checked = cfg?.ledger?.enabled || false;
        if(document.getElementById('set-ledger-retention')) document.getElementById('set-ledger-retention').value = cfg?.ledger?.retention_hours || 168;


        loadModelSelector();
        loadLocalModelsDropdown();
        loadLensesPanel();
        setTimeout(initSettingsScrollSpy, 100);
    } catch (e) {
        console.error('Failed to load settings:', e);
    }
}

export async function loadLocalModelsDropdown() {
    try {
        const data = await api.getAvailableModels();
        const models = data.models || [];
        const active = data.active;
        
        const select = document.getElementById('set-llm-local-model');
        if (!select) return;
        
        if (models.length === 0) {
            select.innerHTML = `<option value="${active}" selected>${active || 'Default Model'} (Missing from disk)</option>`;
            return;
        }

        select.innerHTML = models.map(m => {
            const sizeMB = (m.size_bytes / 1024 / 1024).toFixed(0);
            return `<option value="${m.filename}" ${m.filename === active ? 'selected' : ''}>${m.filename} (${sizeMB} MB)</option>`;
        }).join('');
        
    } catch (e) {
        console.error('Failed to load local models:', e);
        showToast('Failed to load local models dropdown');
    }
}

export async function saveSettings() {
    const settings = {
        llm: {
            mode: document.getElementById('set-llm-mode') ? document.getElementById('set-llm-mode').value : 'managed',
            licence_key: document.getElementById('set-licence-key') ? document.getElementById('set-licence-key').value : '',
            provider: 'openrouter',
            api_key: document.getElementById('set-api-key') ? document.getElementById('set-api-key').value : '',
            model: document.getElementById('set-model') ? document.getElementById('set-model').value : 'google/gemini-2.5-flash',
            base_url: document.getElementById('set-base-url') ? document.getElementById('set-base-url').value : 'https://openrouter.ai/api/v1',
            local_model: document.getElementById('set-llm-local-model') ? document.getElementById('set-llm-local-model').value : DEFAULT_LOCAL_LLM,
        },
        transcription: {
            model_size: 'sherpa-onnx/cohere-int8',
            language: document.getElementById('set-language') ? document.getElementById('set-language').value : 'auto',
            device: 'cuda',
            compute_type: 'float16',
        },
        recording: {
            screen_fps: document.getElementById('set-fps') ? parseInt(document.getElementById('set-fps').value, 10) : 30,
        },
        gpu_acceleration: true,
        templates: {
            general: document.getElementById('set-template-general') ? document.getElementById('set-template-general').value : '',
            client: document.getElementById('set-template-client') ? document.getElementById('set-template-client').value : '',
            standup: document.getElementById('set-template-standup') ? document.getElementById('set-template-standup').value : '',
            interview: document.getElementById('set-template-interview') ? document.getElementById('set-template-interview').value : '',
        },
        kolab: {
            enabled: document.getElementById('set-kolab-enabled') ? document.getElementById('set-kolab-enabled').checked : false,
            push_url: document.getElementById('set-kolab-url') ? document.getElementById('set-kolab-url').value : '',
            api_key: document.getElementById('set-kolab-key') ? document.getElementById('set-kolab-key').value : ''
        },
        ledger: {
            enabled: document.getElementById('set-ledger-enabled') ? document.getElementById('set-ledger-enabled').checked : false,
            retention_hours: document.getElementById('set-ledger-retention') ? parseInt(document.getElementById('set-ledger-retention').value, 10) : 168
        }
    };

    try {
        const data = await api.saveSettings(settings);
        if (data.success) {
            showToast('Settings saved');
            loadUsageStatus();
        } else {
            showToast(`Error: ${data.error}`);
        }
    } catch (e) {
        showToast('Failed to save settings');
        console.error(e);
    }
}

export async function loadUsageStatus() {
    try {
        const llmStatus = await api.getActiveLlmStatus();
        const cfg = await api.getSettings().catch(() => null);
        
        const counter = document.getElementById('usage-counter');
        const modelName = document.getElementById('usage-model-name');
        
        // Source this from the backend resolver so the UI reflects the model
        // MindCap will actually use, including config overrides and loaded state.
        let llm = llmStatus?.filename || cfg?.llm?.local_model || 'Unknown model';
        let llmDisplay = llmStatus?.display_name || formatModelString(llm);
        let asr = 'sherpa-onnx/zipformer';
        let stt = 'sherpa-onnx/cohere-int8';
        const sidebarModelSummary = document.getElementById('sidebar-model-summary');
        if (sidebarModelSummary) {
            sidebarModelSummary.textContent = llmDisplay;
            sidebarModelSummary.title = llmStatus?.path || llm;
            sidebarModelSummary.dataset.modelFilename = llm;
            sidebarModelSummary.dataset.modelLoaded = String(Boolean(llmStatus?.is_loaded));
        }
        const sidebarStorageSummary = document.getElementById('sidebar-storage-summary');
        if (sidebarStorageSummary) sidebarStorageSummary.textContent = llmStatus?.storage || 'Local';
        const sidebarAiSummary = document.getElementById('sidebar-ai-summary');
        if (sidebarAiSummary) sidebarAiSummary.textContent = llmStatus?.execution || 'On-device';

        if (!counter || !modelName) return;
        
        counter.style.display = 'flex';
        
        modelName.innerHTML = `<span style="opacity: 0.6; font-weight: normal;">ASR:</span> <span style="color: var(--am-gold-warm); font-family: monospace; font-size: 0.95em;">${asr}</span> &nbsp;&nbsp;&middot;&nbsp;&nbsp; <span style="opacity: 0.6; font-weight: normal;">STT:</span> <span style="color: var(--am-gold-warm); font-family: monospace; font-size: 0.95em;">${stt}</span> &nbsp;&nbsp;&middot;&nbsp;&nbsp; <span style="opacity: 0.6; font-weight: normal;">LLM:</span> <span style="color: var(--am-gold-warm); font-family: monospace; font-size: 0.95em;" title="${llmStatus?.path || llm}">${llm}</span>`;

        const lensData = await api.getAvailableLenses();
        if (lensData.active && lensData.active.trim() !== '') {
            const lensFileName = lensData.active;
            modelName.innerHTML += ` &nbsp;&middot;&nbsp; <span style="opacity: 0.6; font-weight: normal;">LENS:</span> <span style="color: var(--am-gold-warm); font-family: monospace; font-size: 0.95em;">${lensFileName}</span>`;
        }
    } catch (e) {
        console.error('Failed to load usage status:', e);
        const sidebarModelSummary = document.getElementById('sidebar-model-summary');
        if (sidebarModelSummary) {
            sidebarModelSummary.textContent = 'Unknown Model';
            sidebarModelSummary.title = 'Unable to read active LLM status';
        }
        const sidebarStorageSummary = document.getElementById('sidebar-storage-summary');
        if (sidebarStorageSummary) sidebarStorageSummary.textContent = 'Unknown';
        const sidebarAiSummary = document.getElementById('sidebar-ai-summary');
        if (sidebarAiSummary) sidebarAiSummary.textContent = 'Unknown';
    }
}

// Keeping this around generically just in case it's used elsewhere
function formatModelString(filename) {
    if (!filename) return "Unknown Model";
    if (filename.includes('gemma-4') && filename.includes('E4B')) return 'Gemma 4 E4B IT';
    if (filename.includes('gemma-4') && filename.toLowerCase().includes('12b')) return 'Gemma 4 12B IT';
    if (filename.includes('Ministral-3-3B')) return 'Ministral 3 3B';
    if (filename.includes('Qwen3.5')) return 'Qwen 3.5 (Native)';
    if (filename.includes('Qwen2.5')) return 'Qwen 2.5 (Native)';
    if (filename.includes('Llama')) return 'Llama (Native)';
    return filename.split('.')[0];
}

// ─── Model Selector ──────────────────────────────────

async function loadModelSelector() {
    try {
        const tiers = await api.getModelTiers();
        const container = document.getElementById('model-selector');
        if (!container) return;

        container.innerHTML = tiers.map(t => `
            <div class="model-card ${t.selected ? 'selected' : ''}" onclick="window.__mindcap.selectModelTier('${t.id}')">
                <div class="model-card-header">
                    <div class="model-card-radio">${t.selected ? '\u25C9' : '\u25CB'}</div>
                    <div class="model-card-name">${t.name}</div>
                    <div class="model-card-limit">${t.monthly_limit} notes/mo</div>
                </div>
                <div class="model-card-model">${t.model_name}</div>
                <div class="model-card-desc">${t.description}</div>
            </div>
        `).join('');
    } catch (e) {
        console.error('Failed to load model tiers:', e);
    }
}

export async function selectModelTier(tier) {
    try {
        const data = await api.setModelTier(tier);
        if (data.success) {
            showToast(`Switched to ${data.usage.name} (${data.usage.model_name})`);
            renderUsageCounter(data.usage);
            loadModelSelector();
        } else {
            showToast(`Error: ${data.error}`);
        }
    } catch (e) {
        showToast('Failed to switch model');
        console.error(e);
    }
}

// ─── LLM Mode Toggle ────────────────────────────────

export function toggleLlmMode() {
    const modeEl = document.getElementById('set-llm-mode');
    const managedSection = document.getElementById('managed-section');
    const customSection = document.getElementById('custom-section');

    if (!modeEl || !managedSection || !customSection) return;

    const mode = modeEl.value;

    if (mode === 'managed') {
        managedSection.style.display = 'block';
        customSection.style.display = 'none';
    } else {
        managedSection.style.display = 'none';
        customSection.style.display = 'block';
    }
}

// ─── Local Model Downloader UI ──────────────────────

const MODEL_URLS = {
    "gemma-4-E4B-it-Q4_K_M.gguf": "https://huggingface.co/ggml-org/gemma-4-E4B-it-GGUF/resolve/main/gemma-4-E4B-it-Q4_K_M.gguf",
    "gemma-4-12b-it-Q4_K_M.gguf": "https://huggingface.co/unsloth/gemma-4-12b-it-GGUF/resolve/main/gemma-4-12b-it-Q4_K_M.gguf",
    "Ministral-3-3B-Instruct-2512-Q4_K_M.gguf": "https://huggingface.co/mistralai/Ministral-3-3B-Instruct-2512-GGUF/resolve/main/Ministral-3-3B-Instruct-2512-Q4_K_M.gguf",
    "Qwen2.5-1.5B-Instruct-Q4_K_M.gguf": "https://huggingface.co/Qwen/Qwen2.5-1.5B-Instruct-GGUF/resolve/main/qwen2.5-1.5b-instruct-q4_k_m.gguf",
    "Llama-3.2-3B-Instruct-Q4_K_M.gguf": "https://huggingface.co/bartowski/Llama-3.2-3B-Instruct-GGUF/resolve/main/Llama-3.2-3B-Instruct-Q4_K_M.gguf",
    "Llama-3.1-8B-Instruct-Q4_K_M.gguf": "https://huggingface.co/bartowski/Meta-Llama-3.1-8B-Instruct-GGUF/resolve/main/Meta-Llama-3.1-8B-Instruct-Q4_K_M.gguf",
};

export async function handleModelSwap(type, filename) {
    if (type === 'llm') {
        showToast("Model switched to " + filename + " — will load on next generation");
        saveSettings();
        loadUsageStatus();
        return;
    }

    const url = MODEL_URLS[filename];
    if (!url) {
        showToast("Model URL not found");
        return;
    }

    const bar = document.getElementById('model-download-bar');
    const fill = document.getElementById('model-download-fill');
    const text = document.getElementById('model-download-text');
    
    bar.style.display = 'block';
    text.style.display = 'block';
    
    const listener = (event) => {
        if (event.filename === filename) {
            fill.style.width = `${event.percentage}%`;
            const mb = (event.downloaded_bytes / 1024 / 1024).toFixed(1);
            const totalMb = (event.total_bytes / 1024 / 1024).toFixed(1);
            text.textContent = `Downloading ${filename}... ${mb}MB / ${totalMb}MB (${event.percentage.toFixed(1)}%)`;
        }
    };
    
    // Bind temporary listener
    window.__MIndCapEvents.downloadProgress = listener;

    try {
        const res = await api.download_model(url, filename);
        if (res.success) {
            fill.style.width = '100%';
            text.textContent = res.message || `${filename} ready!`;
            setTimeout(() => {
                bar.style.display = 'none';
                text.style.display = 'none';
                saveSettings(); // Save the new selection into config
            }, 3000);
        } else {
            text.textContent = `Error: ${res.message}`;
        }
    } catch (e) {
        text.textContent = `Download failed. Check your connection.`;
        console.error(e);
    }
}

export async function loadLensesPanel() {
    const container = document.getElementById('lenses-panel');
    if (!container) return;
    
    try {
        const data = await api.getAvailableLenses();
        const lenses = data.lenses || [];
        const active = data.active || "";
        
        if (lenses.length === 0) {
            container.innerHTML = `
                <div class="lenses-empty">
                    <p style="opacity: 0.6; margin-bottom: 8px;">No lenses installed.</p>
                    <p style="font-size: 0.85em; opacity: 0.5;">Place <code>.gguf</code> LoRA files in <code>%APPDATA%/MindCap/models/lenses/</code></p>
                </div>
            `;
            return;
        }
        
        container.innerHTML = `
            <div class="lenses-list">
                <div class="lens-card ${!active ? 'selected' : ''}" onclick="window.__mindcap.setActiveLens('')">
                    <div class="lens-radio">${!active ? '◉' : '○'}</div>
                    <div class="lens-info">
                        <div class="lens-name">No Lens (Base Model)</div>
                        <div class="lens-desc">Use the base LLM without specialisation</div>
                    </div>
                </div>
                ${lenses.map(l => `
                    <div class="lens-card ${active === l.filename ? 'selected' : ''}" onclick="window.__mindcap.setActiveLens('${l.filename}')">
                        <div class="lens-radio">${active === l.filename ? '◉' : '○'}</div>
                        <div class="lens-info">
                            <div class="lens-name">${l.display_name}</div>
                            <div class="lens-desc">${(l.size_bytes / 1024 / 1024).toFixed(0)} MB</div>
                        </div>
                    </div>
                `).join('')}
            </div>
        `;
    } catch (e) {
        console.error('Failed to load lenses:', e);
    }
}
export async function setActiveLens(filename) {
    const res = await api.setActiveLens(filename);
    if (res.success) {
        showToast(filename ? `Lens activated: ${filename.replace('.gguf', '')}` : 'Lens deactivated');
        loadLensesPanel();
        loadUsageStatus();
    } else {
        showToast(`Error: ${res.error}`);
    }
}

export async function clearLedgerData() {
    if (confirm("Are you sure you want to delete all historical screen context? This cannot be undone.")) {
        const res = await api.clearLedgerData();
        if (res.success) {
            showToast("Screen context successfully cleared.");
        } else {
            showToast("Failed to clear context: " + res.error);
        }
    }
}

export async function handleLedgerToggle() {
    const enabled = document.getElementById('set-ledger-enabled').checked;
    const res = await api.setLedgerEnabled(enabled);
    if (res.success) {
        showToast(enabled ? "Screen context enabled" : "Screen context disabled");
    } else {
        showToast("Failed to update setting");
    }
}

// ─── Scroll Spy ───────────────────────────────────────
function initSettingsScrollSpy() {
    const content = document.getElementById('settings-content');
    const sections = content ? content.querySelectorAll('.settings-section') : [];
    const navItems = document.querySelectorAll('.settings-nav-item');

    if (!content || sections.length === 0 || navItems.length === 0) return;

    const observer = new IntersectionObserver((entries) => {
        let activeId = null;
        entries.forEach(entry => {
            if (entry.isIntersecting) {
                activeId = entry.target.id;
            }
        });
        
        if (activeId) {
            navItems.forEach(n => {
                if(n.getAttribute('href') === `#${activeId}`) {
                    n.classList.add('active');
                } else {
                    n.classList.remove('active');
                }
            });
        }
    }, {
        root: content,
        rootMargin: '0px 0px -60% 0px',
        threshold: 0
    });

    sections.forEach(sec => observer.observe(sec));
}
