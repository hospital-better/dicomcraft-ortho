$ErrorActionPreference='Stop'
$id='check'+[guid]::NewGuid().ToString('N').Substring(0,8)
& "$PSScriptRoot\build.ps1" -UseBuiltExe -TestId $id
$stage=Join-Path (Split-Path $PSScriptRoot) 'target\setup'
$root="HKCU:\Software\DicomOSSetupTest\$id"
$dest="$stage\$id"
if ((Test-Path $root) -or (Test-Path $dest)) { throw 'Test path occupied' }
function Invoke-SetupCheck([string]$exe,[string]$options) {
  $p=Start-Process -FilePath $exe -ArgumentList $options -PassThru -Wait -WindowStyle Hidden
  if ($p.ExitCode -ne 0) {throw "Exit code $($p.ExitCode)"}
}
try {
  New-Item -ItemType Directory -Path $dest | Out-Null
  Copy-Item -LiteralPath "$stage\DICOMcraft-Ortho.exe" -Destination "$dest\dicom-os.exe"
  foreach ($pass in 1,2) {
    Invoke-SetupCheck "$dest.exe" '/S'
    if (Test-Path "$dest\dicom-os.exe") {throw 'Old executable remained'}
    if ((Get-Item "$dest\DICOMcraft-Ortho.exe").VersionInfo.ProductName -ne 'DICOMcraft Ortho') {throw 'Incorrect product metadata'}
    if ((Get-ItemProperty "$root\Microsoft\Windows\CurrentVersion\Uninstall\SeonJinYoon.DicomOS").DisplayName -ne 'DICOMcraft Ortho') {throw 'Incorrect display name'}
    if ((Get-FileHash "$dest\DICOMcraft-Ortho.exe").Hash -ne (Get-FileHash "$stage\DICOMcraft-Ortho.exe").Hash) {throw 'Hash mismatch'}
    foreach ($entry in @('Directory','Directory\Background','SystemFileAssociations\.dcm')) {
      $key="$root\Classes\$entry\shell\SeonJinYoon.DicomOS.Analyze"
      if ((Get-Item -LiteralPath $key).GetValue('') -ne '정형외과 DICOM분석') {throw 'Label mismatch'}
      $command=(Get-Item -LiteralPath "$key\command").GetValue('')
      $params=switch ($entry) {'Directory' {'"%1"'} 'Directory\Background' {'"%V"'} default {'--folder-of "%1"'}}
      if ($command -ne ('"'+$dest+'\DICOMcraft-Ortho.exe" '+$params)) {throw "Wrong command $command"}
      Write-Output "$pass $command"
    }
  }
} finally {
  if (Test-Path "$dest\Uninstall.exe") {Invoke-SetupCheck "$dest\Uninstall.exe" "/S _?=$dest"}
}
if ((Test-Path "$dest\DICOMcraft-Ortho.exe") -or (Test-Path "$root\Microsoft\Windows\CurrentVersion\Uninstall\SeonJinYoon.DicomOS") -or
 (Get-ChildItem -LiteralPath $root -Recurse | Where-Object PSChildName -eq 'SeonJinYoon.DicomOS.Analyze')) {throw 'Incomplete uninstall'}
if ($id -match '^check[a-f0-9]{8}$' -and $root -eq "HKCU:\Software\DicomOSSetupTest\$id") {Remove-Item -LiteralPath $root -Recurse}
Write-Output 'Test install, upgrade and uninstall passed.'
