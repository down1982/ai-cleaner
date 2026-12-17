@echo off
setlocal
if not exist C:\Windows\AIC-Lab\identity.json exit /b 61
if /i not "%COMPUTERNAME:~0,7%"=="AIC-QA-" exit /b 62
if not exist "%~dp0job.json" exit /b 63
title AI Cleaner - Disposable VM
"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy RemoteSigned -File "%~dp0start.ps1"
echo AI Cleaner guest tests exited with code %ERRORLEVEL%
timeout /t 20 /nobreak >nul
