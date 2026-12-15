$ErrorActionPreference = "Stop"
$work = Join-Path $PSScriptRoot "work"
New-Item -ItemType Directory -Force -Path $work | Out-Null
$url = "https://repo1.maven.org/maven2/com/google/code/gson/gson/2.11.0/gson-2.11.0.jar"
$dest = Join-Path $work "gson.jar"
Invoke-WebRequest -Uri $url -OutFile $dest
Write-Output ("downloaded " + (Get-Item $dest).Length + " bytes to " + $dest)
