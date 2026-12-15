$path = Join-Path $PSScriptRoot "work\javac_err.txt"
$lines = Get-Content $path
$counts = @{}
foreach ($l in $lines) {
  if ($l -match 'symbol:\s+(.*)$') {
    $msg = $Matches[1].Trim()
    if ($counts.ContainsKey($msg)) { $counts[$msg]++ } else { $counts[$msg] = 1 }
  }
}
$counts.GetEnumerator() | Sort-Object Value -Descending | Select-Object -First 60 | ForEach-Object {
  "{0,5}  {1}" -f $_.Value, $_.Key
}
