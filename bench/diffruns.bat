@echo off
rem Determinism check: decompile the default jar twice and diff the outputs.
rem Usage: diffruns.bat [path-to.jar]
set "WORK=%~dp0work"
set "EXE=%~dp0..\target\release\vinylite.exe"
set "JAR=%~1"
if "%JAR%"=="" set "JAR=%WORK%\gson.jar"
if exist "%WORK%\outA" rmdir /s /q "%WORK%\outA"
if exist "%WORK%\outB" rmdir /s /q "%WORK%\outB"
"%EXE%" "%JAR%" -o "%WORK%\outA" > nul 2> nul
"%EXE%" "%JAR%" -o "%WORK%\outB" > nul 2> nul
powershell -NoProfile -ExecutionPolicy Bypass -Command "$a='%WORK%\outA'; $b='%WORK%\outB'; $diff=@(); Get-ChildItem -Recurse -File $a | ForEach-Object { $rel=$_.FullName.Substring($a.Length); $other=Join-Path $b $rel; if (-not (Test-Path $other)) { $diff += \"ONLY_A $rel\" } elseif ((Get-FileHash $_.FullName).Hash -ne (Get-FileHash $other).Hash) { $diff += \"DIFF $rel\" } }; $diff | Select-Object -First 40; \"DIFF_COUNT \" + $diff.Count"
