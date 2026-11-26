const { invoke } = window.__TAURI__.core;

document.addEventListener('DOMContentLoaded', () => {
    // Extract app name from query params
    const params = new URLSearchParams(window.location.search);
    const appName = params.get('app') || 'a Meeting';
    const appNameEl = document.getElementById('app-name');
    
    if (appNameEl) {
        appNameEl.textContent = appName;
    }

    async function dismissToast() {
        document.body.classList.add('is-closing');
        setTimeout(async () => {
            try {
                await invoke('close_meeting_toast');
            } catch (e) {
                console.error('Failed to close meeting toast:', e);
            }
        }, 120);
    }

    const btnIgnore = document.getElementById('btn-ignore');
    if (btnIgnore) {
        btnIgnore.addEventListener('click', dismissToast);
    }

    const btnStart = document.getElementById('btn-start');
    if (btnStart) {
        btnStart.addEventListener('click', async () => {
            btnStart.textContent = 'Starting...';
            btnStart.disabled = true;
            try {
                // start headless recording (no UI changes required locally, main window updates via state)
                await invoke('start_recording', { recordVideo: false, isLive: true });
                // We also want to show the dashboard window if they started recording
                const { Window } = window.__TAURI__.window;
                const mainWindow = new Window('main');
                await mainWindow.show();
                await mainWindow.setFocus();
                
                await dismissToast();
            } catch (e) {
                console.error("Failed to start recording:", e);
                btnStart.textContent = 'Error';
                setTimeout(dismissToast, 1000);
            }
        });
    }
});
