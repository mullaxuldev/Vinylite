@echo off
rem Recompile bench\work\out with javac and print the error count.
set "WORK=%~dp0work"
cd /d "%WORK%"
if exist classes rmdir /s /q classes
mkdir classes
dir /s /b out\*.java > sources.txt
javac -nowarn -Xmaxerrs 5000 -d classes @sources.txt 2> javac_err.txt
set RC=%ERRORLEVEL%
echo JAVAC_EXIT %RC%
findstr /C:"error:" javac_err.txt > nul
if errorlevel 1 (
  echo ERRORS 0
) else (
  for /f %%C in ('findstr /C:"error:" javac_err.txt ^| find /c /v ""') do echo ERRORS %%C
)
