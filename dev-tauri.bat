@echo off
rem Dev launcher: Vite hot-reload (http://localhost:5173) + the Tauri app.
rem UI edits under rust-tauri\ui-src\client\src reload live; Rust changes need
rem an app restart (close the app window, run this again).
setlocal
cd /d "%~dp0rust-tauri\ui-src"

where node >nul 2>nul
if errorlevel 1 (
  echo Node.js is not installed or not on PATH - install it from nodejs.org.
  goto :fail
)

if not exist node_modules (
  echo Installing UI dependencies ^(one time^)...
  call npm install --no-audit --no-fund
  if errorlevel 1 goto :fail
)

rem Kill any stale dev server still holding the dev port (strictPort makes a
rem second Vite fail hard, and Windows signals do not always reap the first).
for /f "tokens=5" %%p in ('netstat -aon 2^>nul ^| findstr ":5173 " ^| findstr "LISTENING"') do taskkill /PID %%p /T /F >nul 2>nul

echo Starting Vite dev server...
start "Vite dev server" /min cmd /c "npm run dev -w client"

echo Starting the Tauri app ^(Rust compiles first, then the window opens^)...
cd ..\src-tauri
call cargo run
set APP_EXIT=%errorlevel%

echo Stopping Vite...
for /f "tokens=5" %%p in ('netstat -aon 2^>nul ^| findstr ":5173 " ^| findstr "LISTENING"') do taskkill /PID %%p /T /F >nul 2>nul

if not "%APP_EXIT%"=="0" (
  echo.
  echo The app exited with an error - check the output above.
  pause
)
exit /b %APP_EXIT%

:fail
echo.
echo Dev launch failed - check the output above.
pause
exit /b 1