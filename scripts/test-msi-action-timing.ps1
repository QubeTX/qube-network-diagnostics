Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/msi-action-timing.ps1"
$fixture = [IO.Path]::GetTempFileName()
try {
    @'
Action start 23:59:58: InstallFiles.
Action start 23:59:59: NestedAction.
Action start 0:00:01: NestedAction.
Action ended 0:00:03: NestedAction. Return value 1.
Action ended 0:00:05: NestedAction. Return value 3.
Action ended 0:00:09: InstallFiles. Return value 1.
Action start 0:00:10: IncompleteAction.
'@ | Set-Content -LiteralPath $fixture
    $actions = @(Get-MsiActionTiming $fixture)
    if ($actions.Count -ne 4 -or $actions[0].elapsed_seconds -ne 11 -or
        $actions[1].elapsed_seconds -ne 6 -or $actions[1].return_value -ne 3 -or
        $actions[2].elapsed_seconds -ne 2 -or $actions[3].completed) {
        throw "MSI nested/midnight/incomplete timing fixture failed: $($actions | ConvertTo-Json -Compress)"
    }
    Write-MsiTimingEvidence -LogPath $fixture -Label 'synthetic timing fixture' -ElapsedSeconds 12.25 -ExitCode 1602
    $evidence = Get-Content -LiteralPath "$fixture.timing.json" -Raw | ConvertFrom-Json
    if ($evidence.exit_code -ne 1602 -or $evidence.elapsed_seconds -ne 12.25 -or $evidence.actions.Count -ne 4) {
        throw 'MSI timing evidence lost the actual process result or action boundaries'
    }
    Write-Host 'MSI action timing fixtures: PASS'
} finally {
    Remove-Item -LiteralPath $fixture, "$fixture.timing.json" -Force -ErrorAction SilentlyContinue
}
