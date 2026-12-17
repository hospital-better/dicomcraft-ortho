# Compatible with the optional DV_SIGN_* inputs of DICOMcraft Neurospine.
# Credentials are local to this process. Hosted Microsoft signing uses OIDC.
function Get-DvSignTool {
    if ($env:DV_SIGNTOOL) {
        return (Get-Item -LiteralPath $env:DV_SIGNTOOL -ErrorAction Stop).FullName
    }
    foreach ($base in @(${env:ProgramFiles(x86)}, $env:ProgramFiles)) {
        $sdk = Get-ChildItem "$base\Windows Kits\10\bin\*\x64\signtool.exe" -ErrorAction SilentlyContinue |
            Sort-Object { [version]$_.Directory.Parent.Name } -Descending | Select-Object -First 1
        if ($sdk) { return $sdk.FullName }
    }
    return (Get-Command signtool.exe -CommandType Application -ErrorAction Stop).Source
}

function Invoke-DvSigning {
    param([Parameter(Mandatory)][string[]]$Files, [switch]$Required)
    $ErrorActionPreference = 'Stop'
    if (!$env:DV_SIGN_PFX -and !$env:DV_SIGN_SHA1 -and !$env:DV_SIGN_ARGS) {
        if ($Required -or $env:DV_SIGN_PASS) { throw 'Missing DV_SIGN_* signing credentials.' }
        Write-Host 'No DV signing configuration. This local build is unsigned.'
        return
    }
    if ($env:DV_SIGN_PFX -and $env:DV_SIGN_SHA1) { throw 'Select a PFX or a store certificate, not both.' }
    if ($env:DV_SIGN_PASS -and !$env:DV_SIGN_PFX) { throw 'DV_SIGN_PASS requires DV_SIGN_PFX.' }
    $timestamp = if ($env:DV_SIGN_TS) { $env:DV_SIGN_TS } else { 'http://timestamp.acs.microsoft.com' }
    $params = @('sign','/fd','SHA256','/tr',$timestamp,'/td','SHA256')
    if ($env:DV_SIGN_PFX) {
        $params += @('/f', (Get-Item -LiteralPath $env:DV_SIGN_PFX).FullName)
        if ($env:DV_SIGN_PASS) { $params += @('/p',$env:DV_SIGN_PASS) }
    } elseif ($env:DV_SIGN_SHA1) {
        $id = $env:DV_SIGN_SHA1 -replace '\s',''
        if ($id -notmatch '^[a-fA-F0-9]{40}$') { throw 'Invalid certificate thumbprint.' }
        $params += @('/sha1',$id)
    }
    if ($env:DV_SIGN_ARGS) {
        # Supports /dlib "C:\path with spaces\client.dll" /dmdf "C:\path\metadata.json".
        # Pass each token as data, never evaluate a command string.
        if ($env:DV_SIGN_ARGS -notmatch '^\s*(?:(?:"[^"]+"|[^\s"]+)(?:\s+|$))+$') {
            throw 'Quote complete DV_SIGN_ARGS values containing spaces.'
        }
        foreach ($item in [regex]::Matches($env:DV_SIGN_ARGS, '"[^"]+"|[^\s"]+')) {
            $params += $item.Value.Trim('"')
        }
    }
    $tool = Get-DvSignTool
    foreach ($file in $Files) {
        $path = (Get-Item -LiteralPath $file).FullName
        & $tool @params $path
        if ($LASTEXITCODE) { throw "Signing failed for $path" }
    }
    & "$PSScriptRoot\verify-signature.ps1" -Files $Files
}
