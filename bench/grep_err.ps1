param([string]$Pattern, [int]$Limit = 40)
$path = Join-Path $PSScriptRoot "work\javac_err.txt"
$lines = Get-Content $path
$prev = ""
$count = 0
foreach ($l in $lines) {
  if ($l -match $Pattern) {
    Write-Output ("CTX: " + $prev)
    Write-Output ("ERR: " + $l)
    $count++
    if ($count -ge $Limit) { break }
  }
  $prev = $l
}
