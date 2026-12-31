@echo off
set "app=%LOCALAPPDATA%\Programs\WX-DynamicDesktop\wx-dynamicdesktop.exe"
if not exist "%app%" (
  echo Install WX-DynamicDesktop first, then open this again.
  pause
  exit /b 1
)
start "" "%app%" --measure
