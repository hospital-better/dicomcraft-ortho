param([switch]$RequireSigning,[switch]$UseBuiltExe,[string]$TestId,[switch]$StageOnly,[string]$Platform='x86_64-pc-windows-gnu')
$ErrorActionPreference='Stop'
if ($RequireSigning -and ($TestId -or $StageOnly)) { throw 'RequireSigning needs a production package.' }
Set-Location (Split-Path $PSScriptRoot)
$nsis=$env:NSIS_MAKENSIS
if (!$nsis) { $nsis="$HOME\devtools\nsis-3.10\makensis.exe" }
$stage=Join-Path $PWD 'target\setup'
New-Item -ItemType Directory -Force $stage | Out-Null
$cargo="$HOME\.cargo\bin\cargo.exe"
if (!$UseBuiltExe) {
  & $cargo build --release --offline --locked
  if ($LASTEXITCODE) { throw 'Build failed' }
}
Copy-Item target\release\DICOMcraft-Ortho.exe,HIP-FORMAT.md -Destination $stage -Force
$utf16=[Text.Encoding]::Unicode
[IO.File]::WriteAllText("$stage\LICENSE.txt",(Get-Content LICENSE -Encoding utf8 -Raw),$utf16)
$meta=& $cargo metadata --format-version 1 --locked --offline --filter-platform $Platform
if ($LASTEXITCODE) { throw 'Metadata failed' }
$packages=($meta | ConvertFrom-Json).packages
$out=[IO.StreamWriter]::new("$stage\THIRD-PARTY.txt",$false,[Text.Encoding]::UTF8)
try {
  if ($Platform -like '*-gnu') {
    $out.WriteLine((Get-Content installer\MinGW-w64-runtime.txt -Raw -Encoding utf8))
  }
  foreach ($p in $packages) {
    if ($p.name -eq 'dicom-os') { $version=$p.version; continue }
    $out.WriteLine("`r`n=== $($p.name) $($p.version)   $($p.license)   $($p.repository) ===")
    $dir=Split-Path $p.manifest_path
    $notices=Get-ChildItem -LiteralPath $dir -File | Where-Object Name -Match '^(LICENSE|LICENCE|COPYING|NOTICE|COPYRIGHT)'
    if ($p.name -eq 'epaint_default_fonts') {
      $notices=@($notices)+@(Get-ChildItem -LiteralPath $dir -Recurse -File -Filter '*.txt')
    }
    foreach ($notice in $notices) {
      $out.WriteLine([IO.File]::ReadAllText($notice.FullName))
    }
  }
} finally { $out.Dispose() }
if ($StageOnly) { return }
. "$PSScriptRoot\sign.ps1"
if (!$TestId) { Invoke-DvSigning -Files "$stage\DICOMcraft-Ortho.exe" -Required:$RequireSigning }
$setup=Join-Path $PWD 'DICOMcraft-Ortho-Setup.exe'
$options=@()
if ($TestId) {
  if ($TestId -notmatch '^check[a-f0-9]{8}$') {throw 'Invalid test ID'}
  $options+="/DTESTID=$TestId"
  $setup="$stage\$TestId.exe"
}
& $nsis /V2 /INPUTCHARSET UTF8 "/DVERSION=$version" "/DSTAGE=$stage" "/DOUTPUT=$setup" @options "$PSScriptRoot\DicomOS.nsi"
if ($LASTEXITCODE) {throw 'Installer compilation failed'}
if (!$TestId) { Invoke-DvSigning -Files $setup -Required:$RequireSigning }
Get-Item $setup | Select-Object FullName,Length
