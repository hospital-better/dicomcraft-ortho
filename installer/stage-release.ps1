param(
    [Parameter(Mandatory)][string]$Stage,
    [Parameter(Mandatory)][string]$Installers,
    [Parameter(Mandatory)][string]$Destination,
    [switch]$UnsignedDraft
)
$ErrorActionPreference = 'Stop'
$files = @("$Stage\DICOMcraft-Ortho.exe", "$Installers\DICOMcraft-Ortho.msi", "$Installers\DICOMcraft-Ortho-Setup.exe")
if ($UnsignedDraft) {
    foreach ($file in $files) {
        if ((Get-AuthenticodeSignature -LiteralPath $file).Status -ne 'NotSigned') {
            throw "Unexpected signature in unsigned review build $file"
        }
    }
} else {
    & "$PSScriptRoot\verify-signature.ps1" -Files $files
}
$version = (Get-Item -LiteralPath $files[0]).VersionInfo.FileVersion
if ($version -notmatch '^\d+\.\d+\.\d+$' -or (Get-Item -LiteralPath $files[2]).VersionInfo.FileVersion -ne $version) {
    throw 'Inconsistent package versions'
}
if (Test-Path -LiteralPath $Destination) { throw 'Choose an unused output directory.' }
$dest = (New-Item -ItemType Directory -Path $Destination).FullName
Copy-Item -LiteralPath ($files + @("$Stage\LICENSE.txt","$Stage\THIRD-PARTY.txt")) -Destination $dest
$sums = Get-ChildItem -LiteralPath $dest -File | Sort-Object Name | ForEach-Object {
    (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower() + '  ' + $_.Name
}
$sums | Set-Content "$dest\SHA256SUMS.txt" -Encoding ascii
