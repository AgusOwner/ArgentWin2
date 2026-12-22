# Select a signing lane before building. Test signatures never reach Releases.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('push', 'workflow_dispatch')][string]$EventName,
    [Parameter(Mandatory)][string]$Version,
    [string]$RefName = '',
    [string]$Organization = '',
    [string]$Project = '',
    [string]$Policy = '',
    [string]$ProductionThumbprint = '',
    [bool]$TokenPresent = $false
)
$ErrorActionPreference = 'Stop'
if ($Version -cnotmatch '\A(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)\z') {
    throw 'A stable workspace version is required.'
}
if ($EventName -eq 'push' -and $RefName -cne "v$Version") {
    throw "Tag $RefName does not match the workspace version $Version"
}
$hasOrganization = -not [string]::IsNullOrWhiteSpace($Organization)
$hasProject = -not [string]::IsNullOrWhiteSpace($Project)
$hasAnySignPathConfig = $hasOrganization -or $hasProject -or $TokenPresent
$hasCompleteSignPathConfig = $hasOrganization -and $hasProject -and $TokenPresent
if ($EventName -eq 'workflow_dispatch') {
    if (-not $hasAnySignPathConfig) {
        return [pscustomobject]@{ Mode = 'UnsignedTest'; Policy = ''; Version = $Version }
    }
    if (-not $hasCompleteSignPathConfig) {
        throw 'Test signing requires SIGNPATH_ORGANIZATION_ID, SIGNPATH_PROJECT_SLUG and SIGNPATH_API_TOKEN; leave all unset for an unsigned test build.'
    }
    return [pscustomobject]@{ Mode = 'Test'; Policy = 'test-signing'; Version = $Version }
}
if ($EventName -eq 'push' -and -not $hasAnySignPathConfig) {
    return [pscustomobject]@{ Mode = 'Unsigned'; Policy = ''; Version = $Version }
}
if (-not $hasCompleteSignPathConfig) {
    throw 'Configure SIGNPATH_ORGANIZATION_ID, SIGNPATH_PROJECT_SLUG and the SIGNPATH_API_TOKEN secret before requesting signing.'
}
if ($Policy -cne 'release-signing') {
    throw 'A public release requires SIGNPATH_SIGNING_POLICY_SLUG=release-signing.'
}
if ($ProductionThumbprint -cnotmatch '\A[0-9A-Fa-f]{40}\z' -or
    $ProductionThumbprint -eq '3A93532146A10D3B1FA8DEAF4192AD4A232FFCAC') {
    throw 'Set SIGNPATH_PRODUCTION_CERTIFICATE_THUMBPRINT to the production certificate thumbprint confirmed in SignPath.'
}
[pscustomobject]@{ Mode = 'Production'; Policy = $Policy; Version = $Version }
