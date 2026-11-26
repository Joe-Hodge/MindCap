@echo off
echo ===================================
echo   MindCap Pro - Clean Slate Tool
echo ===================================
echo.
echo This script will reset the workspace by deleting temporary build artifacts, 
echo node_modules, and Rust compiled binaries. 
echo.
echo NOTE: It does NOT delete your local AppData sessions or downloaded models in Models/.
echo.
pause

echo.
echo [1/2] Cleaning Frontend Dependencies...
if exist "node_modules" rmdir /s /q "node_modules"
if exist "package-lock.json" del /q "package-lock.json"

echo [2/2] Cleaning Backend Rust Artifacts...
cd src-tauri
if exist "target" rmdir /s /q "target"
if exist "Cargo.lock" del /q "Cargo.lock"
cd ..

echo.
echo ===================================
echo Workspace cleaned successfully! 
echo Run 'npm install' to re-bootstrap.
echo ===================================
pause
