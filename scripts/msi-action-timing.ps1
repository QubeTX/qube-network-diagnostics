# Parse native MSI action boundaries without inferring why an action was slow.
# One action name can occur repeatedly/nested during major-upgrade removal.
function Get-MsiActionTiming {
    param([Parameter(Mandatory)][string]$Path)
    $pending = @{}
    $actions = [Collections.Generic.List[object]]::new()
    $day = 0
    $previous = $null
    $sequence = 0
    foreach ($line in [IO.File]::ReadLines($Path)) {
        if ($line -notmatch '^Action (start|ended) (\d{1,2}:\d{2}:\d{2}): (.+?)\.(?: Return value (\d+)\.)?\s*$') { continue }
        $kind, $clock, $name, $result = $Matches[1], $Matches[2], $Matches[3], $Matches[4]
        $seconds = [TimeSpan]::Parse($clock, [Globalization.CultureInfo]::InvariantCulture).TotalSeconds
        if ($null -ne $previous -and $previous - $seconds -gt 43200) { $day++ }
        $previous = $seconds
        $timestamp = $day * 86400 + $seconds
        if ($kind -eq 'start') {
            if (-not $pending.ContainsKey($name)) { $pending[$name] = [Collections.Generic.Stack[object]]::new() }
            $pending[$name].Push([pscustomobject]@{ Start = $timestamp; Clock = $clock; Sequence = $sequence++ })
        } elseif ($pending.ContainsKey($name) -and $pending[$name].Count -gt 0) {
            $start = $pending[$name].Pop()
            $actions.Add([pscustomobject]@{
                action = $name
                sequence = $start.Sequence
                start_clock = $start.Clock
                end_clock = $clock
                elapsed_seconds = $timestamp - $start.Start
                return_value = if ($result) { [int]$result } else { $null }
                completed = $true
            })
        }
    }
    foreach ($name in $pending.Keys) {
        foreach ($start in $pending[$name]) {
            $actions.Add([pscustomobject]@{
                action = $name; sequence = $start.Sequence; start_clock = $start.Clock
                end_clock = $null; elapsed_seconds = $null; return_value = $null; completed = $false
            })
        }
    }
    return @($actions | Sort-Object sequence)
}

function Write-MsiTimingEvidence {
    param(
        [Parameter(Mandatory)][string]$LogPath,
        [Parameter(Mandatory)][string]$Label,
        [Parameter(Mandatory)][double]$ElapsedSeconds,
        [AllowNull()][Nullable[int]]$ExitCode
    )
    $actions = if (Test-Path -LiteralPath $LogPath -PathType Leaf) { @(Get-MsiActionTiming $LogPath) } else { @() }
    [ordered]@{
        label = $Label; elapsed_seconds = $ElapsedSeconds; exit_code = $ExitCode
        source_sha = $env:GITHUB_SHA; run_id = $env:GITHUB_RUN_ID; run_attempt = $env:GITHUB_RUN_ATTEMPT
        log_file = [IO.Path]::GetFileName($LogPath); actions = $actions
    } | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath "$LogPath.timing.json" -Encoding utf8NoBOM
}
