@echo off
echo Starting MindCap v2 Development Server...

if not exist "node_modules\" (
    echo node_modules not found. Installing dependencies...
    call npm install
)

call npm run tauri dev
pause
