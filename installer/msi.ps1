param(
    [Parameter(Mandatory)][string]$Stage,
    [Parameter(Mandatory)][string]$Destination,
    [Parameter(Mandatory)][string]$Version,
    [string]$Tools = "$env:WIX\bin"
)
$ErrorActionPreference = 'Stop'
$Stage = (Resolve-Path -LiteralPath $Stage).Path
$Destination = (New-Item -ItemType Directory -Force -Path $Destination).FullName
if ($Version -notmatch '^\d+\.\d+\.\d+$' -or
    (Get-Item "$Stage\DICOMcraft-Ortho.exe").VersionInfo.FileVersion -ne $Version) {
    throw 'MSI and application versions must match'
}
$obj = Join-Path (Split-Path $Destination) 'Ortho.wixobj'
& "$Tools\candle.exe" -nologo -arch x64 "-dStage=$Stage" "-dVersion=$Version" "-dIcon=$PSScriptRoot\app.ico" -out $obj "$PSScriptRoot\Ortho.wxs"
if ($LASTEXITCODE) { throw 'WiX compilation failed' }
& "$Tools\light.exe" -nologo -spdb -out "$Destination\DICOMcraft-Ortho.msi" $obj
if ($LASTEXITCODE) { throw 'WiX link failed' }
