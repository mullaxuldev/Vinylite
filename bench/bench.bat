@echo off
rem Decompile a jar with the release build and recompilation-check the
rem output with javac. Usage: bench.bat [path-to.jar]
rem Default jar: bench\work\gson.jar (downloaded by download.ps1).
set "HERE=%~dp0"
set "WORK=%~dp0work"
set "EXE=%~dp0..\target\release\vinylite.exe"
set "JAR=%~1"
if "%JAR%"=="" set "JAR=%WORK%\gson.jar"
if not exist "%WORK%" mkdir "%WORK%"
if not exist "%EXE%" (
  echo vinylite.exe not found at %EXE%
  echo Build it first: cargo build --release
  exit /b 1
)
if not exist "%JAR%" (
  if not "%~1"=="" (
    echo jar not found: %JAR%
    exit /b 1
  )
  powershell -NoProfile -ExecutionPolicy Bypass -File "%HERE%download.ps1"
)
if exist "%WORK%\out" rmdir /s /q "%WORK%\out"
if exist "%WORK%\javac_err.txt" del "%WORK%\javac_err.txt"
if exist "%WORK%\debug.txt" del "%WORK%\debug.txt"
"%EXE%" "%JAR%" -o "%WORK%\out" 2> "%WORK%\debug.txt"
call "%HERE%run_javac.bat"
