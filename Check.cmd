@echo off
setlocal
"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -STA -ExecutionPolicy Bypass -File "%~dp0Install.ps1" -CheckOnly
set "result=%errorlevel%"
if not "%result%"=="0" echo CHECK FAILED. Review the message above.
pause
exit /b %result%
