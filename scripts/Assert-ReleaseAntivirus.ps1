# Analyze release bytes without executing them or changing Defender preferences.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string[]]$Path,
    [Parameter(Mandatory)][string]$ReportDirectory,
    # A fresh hosted runner may still be starting Defender when this runs:
    # wait for it (30 x 10 s) instead of failing on the first look.
    [int]$ReadyAttempts = 30,
    [int]$ReadyDelaySeconds = 10
)
$ErrorActionPreference = 'Stop'

function Get-ReleaseDefenderScanner {
    $platform = Join-Path $env:ProgramData 'Microsoft/Windows Defender/Platform'
    $latest = Get-ChildItem -LiteralPath $platform -Directory -ErrorAction SilentlyContinue |
        Sort-Object LastWriteTime -Descending | Select-Object -First 1
    if ($latest) {
        $candidate = Join-Path $latest.FullName 'MpCmdRun.exe'
        if (Test-Path -LiteralPath $candidate -PathType Leaf) { return $candidate }
    }
    $fallback = Join-Path $env:ProgramFiles 'Windows Defender/MpCmdRun.exe'
    if (-not (Test-Path -LiteralPath $fallback -PathType Leaf)) {
        throw 'Microsoft Defender scanner is unavailable. Use a Windows runner with Defender installed.'
    }
    $fallback
}

function Test-ReleaseDefenderReady($Status) {
    $Status -and $Status.AMServiceEnabled -and $Status.AntivirusEnabled
}

# Waits until Defender's service and real antivirus are both on. It only
# starts the service if it is stopped; it never turns protection settings
# off or on. Still off after the last attempt: verification fails.
function Wait-ReleaseDefender([int]$Attempts, [int]$DelaySeconds) {
    $status = $null
    for ($attempt = 1; $attempt -le [Math]::Max(1, $Attempts); $attempt++) {
        try { $status = Get-MpComputerStatus -ErrorAction Stop } catch { $status = $null }
        if (Test-ReleaseDefenderReady $status) { return $status }
        $detail = if ($status) {
            "service=$($status.AMServiceEnabled) antivirus=$($status.AntivirusEnabled) mode=$($status.AMRunningMode)"
        } else { 'status unavailable' }
        Write-Host "Defender not ready yet ($detail); attempt $attempt of $Attempts."
        try {
            $service = Get-Service -Name WinDefend -ErrorAction Stop
            if ($service.Status -ne 'Running') { Start-Service -Name WinDefend -ErrorAction Stop }
        } catch { Write-Host "Could not start the Defender service: $($_.Exception.Message)" }
        if ($attempt -lt $Attempts -and $DelaySeconds -gt 0) { Start-Sleep -Seconds $DelaySeconds }
    }
    throw 'Microsoft Defender is unavailable or disabled. Antivirus verification cannot be skipped.'
}

# Definitions too old (or unknown) once Defender is up: the earlier update
# step may have run before the service was ready, so try once more.
function Update-ReleaseDefenderDefinitions($Status) {
    if ($null -ne $Status.AntivirusSignatureAge -and $Status.AntivirusSignatureAge -le 1) { return $Status }
    try { Update-MpSignature -ErrorAction Stop } catch { Write-Host "Could not update Defender definitions: $($_.Exception.Message)" }
    try { Get-MpComputerStatus -ErrorAction Stop } catch { $Status }
}

function Invoke-ReleaseDefenderScan([string]$Scanner, [string]$File) {
    # This flag affects only this analysis: it ignores the hosted runner's broad
    # build exclusions and scans archives. Defender itself remains enabled.
    # Detected files are never executed or published; a nonzero result fails CI.
    $PSNativeCommandUseErrorActionPreference = $false
    & $Scanner -Scan -ScanType 3 -File $File -DisableRemediation | Out-Host
    if ($LASTEXITCODE -ne 0) {
        throw "Defender rejected $File or could not complete its analysis (exit $LASTEXITCODE)."
    }
}

function Assert-ReleaseAntivirus([string[]]$Path, [string]$ReportDirectory, [int]$ReadyAttempts = 30, [int]$ReadyDelaySeconds = 10) {
    $report = [ordered]@{ passed = $false; scannedAt = [DateTime]::UtcNow.ToString('o'); files = @() }
    New-Item -ItemType Directory -Path $ReportDirectory -Force | Out-Null
    try {
        $status = Wait-ReleaseDefender -Attempts $ReadyAttempts -DelaySeconds $ReadyDelaySeconds
        $status = Update-ReleaseDefenderDefinitions $status
        $report.engineVersion = [string]$status.AMEngineVersion
        $report.signatureVersion = [string]$status.AntivirusSignatureVersion
        if ($null -eq $status.AntivirusSignatureAge -or $status.AntivirusSignatureAge -gt 1 -or
            [string]::IsNullOrWhiteSpace($report.engineVersion) -or [string]::IsNullOrWhiteSpace($report.signatureVersion)) {
            throw 'Defender definitions are older than one day. Update signatures on the build runner and retry.'
        }
        $scanner = Get-ReleaseDefenderScanner
        foreach ($file in $Path) {
            $resolved = (Resolve-Path -LiteralPath $file -ErrorAction Stop).Path
            $hash = (Get-FileHash -LiteralPath $resolved -Algorithm SHA256).Hash
            $signature = Get-AuthenticodeSignature -LiteralPath $resolved
            $row = [ordered]@{
                file = [IO.Path]::GetFileName($resolved); sha256 = $hash
                fileVersion = [Diagnostics.FileVersionInfo]::GetVersionInfo($resolved).FileVersion
                authenticode = [string]$signature.Status
                publisher = if ($signature.SignerCertificate) { $signature.SignerCertificate.Subject } else { $null }
                passed = $false
            }
            $report.files += $row
            Invoke-ReleaseDefenderScan -Scanner $scanner -File $resolved
            # A removed, quarantined or changed file cannot inherit a clean result.
            if ((Get-FileHash -LiteralPath $resolved -Algorithm SHA256 -ErrorAction Stop).Hash -ne $hash) {
                throw "Release bytes changed during antivirus verification: $resolved"
            }
            $row.passed = $true
        }
        $report.passed = $true
    } catch {
        $report.error = $_.Exception.Message
        throw
    } finally {
        $report | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $ReportDirectory 'antivirus-report.json') -Encoding utf8NoBOM
    }
}

# Dot-sourcing exposes the orchestration for offline tests; normal runs scan.
if ($MyInvocation.InvocationName -ne '.') { Assert-ReleaseAntivirus @PSBoundParameters }
