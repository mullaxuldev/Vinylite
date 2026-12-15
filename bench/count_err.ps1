$path = Join-Path $PSScriptRoot "work\javac_err.txt"
$counts = @{}
if (Test-Path $path) {
  foreach ($line in Get-Content $path) {
    if ($line -match 'error: (.*)$') {
      $msg = $Matches[1].Trim()
      if ($counts.ContainsKey($msg)) { $counts[$msg]++ } else { $counts[$msg] = 1 }
    }
  }
}
$total = 0
$counts.GetEnumerator() | Sort-Object Value -Descending | ForEach-Object {
  "{0,5}  {1}" -f $_.Value, $_.Key
  $total += $_.Value
}
"TOTAL: $total"
