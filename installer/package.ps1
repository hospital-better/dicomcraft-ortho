param(
    [switch]$UseDvSigning,
    [Parameter(Mandatory)][string]$Version,
    [string]$Stage = 'target\setup',
    [string]$Destination = 'target\installers',
    [string]$Tools = "$env:WIX\bin",
    [string]$Nsis = "${env:ProgramFiles(x86)}\NSIS\makensis.exe"
)
$ErrorActionPreference = 'Stop'
$Stage = (Resolve-Path -LiteralPath $Stage).Path
$Destination = (New-Item -ItemType Directory -Force -Path $Destination).FullName
if ((Get-Item "$Stage\DICOMcraft-Ortho.exe").VersionInfo.FileVersion -ne $Version) {
    throw 'Unexpected application version'
}
if ($UseDvSigning) {
    . "$PSScriptRoot\sign.ps1"
    Invoke-DvSigning -Files "$Stage\DICOMcraft-Ortho.exe" -Required
}
& "$PSScriptRoot\msi.ps1" -Stage $Stage -Destination $Destination -Version $Version -Tools $Tools
$setup = "$Destination\DICOMcraft-Ortho-Setup.exe"
& $Nsis /V2 /INPUTCHARSET UTF8 "/DVERSION=$Version" "/DSTAGE=$Stage" "/DOUTPUT=$setup" "$PSScriptRoot\DicomOS.nsi"
if ($LASTEXITCODE -or (Get-Item $setup).VersionInfo.FileVersion -ne $Version) { throw 'NSIS packaging failed' }
# Check that both installers contain the exact binary supplied by the signing step.
$work = Join-Path $env:TEMP ("ortho-" + [guid]::NewGuid().ToString('N'))
$expected = (Get-FileHash "$Stage\DICOMcraft-Ortho.exe").Hash
foreach ($file in @($setup, "$Destination\DICOMcraft-Ortho.msi")) {
    $dest = Join-Path $work ([IO.Path]::GetExtension($file).Trim('.'))
    $format = if ($file.EndsWith('.msi')) { '-tCompound' } else { '-tNsis' }
    & "$env:ProgramFiles\7-Zip\7z.exe" x $format $file "-o$dest" -y | Out-Null
    if ($LASTEXITCODE) { throw "Cannot inspect $file" }
    if ($file.EndsWith('.msi')) {
        $cabs = @(Get-ChildItem $dest -Recurse -Filter *.cab)
        if (!$cabs) { throw 'Missing embedded cabinet' }
        foreach ($cab in $cabs) {
            & "$env:ProgramFiles\7-Zip\7z.exe" x $cab.FullName "-o$dest\payload" -y | Out-Null
            if ($LASTEXITCODE) { throw 'Cabinet extraction failed' }
        }
    }
    $hashes = Get-ChildItem $dest -File -Recurse | Get-FileHash | Select-Object -ExpandProperty Hash
    if ($expected -notin $hashes) { throw "Packaged EXE mismatch in $file" }
}
if ($UseDvSigning) {
    Invoke-DvSigning -Files @($setup, "$Destination\DICOMcraft-Ortho.msi") -Required
    & "$PSScriptRoot\verify-signature.ps1" -Files @("$Stage\DICOMcraft-Ortho.exe", $setup, "$Destination\DICOMcraft-Ortho.msi")
}
