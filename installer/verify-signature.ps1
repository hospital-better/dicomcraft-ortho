param([Parameter(Mandatory)][string[]]$Files)
$ErrorActionPreference='Stop'
$tool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" |
    Sort-Object FullName -Descending | Select-Object -First 1
if (!$tool) { throw 'Windows SDK SignTool is required' }
$publisher = $null
foreach ($path in $Files) {
    $sig = Get-AuthenticodeSignature -LiteralPath $path
    if ($sig.Status -ne 'Valid' -or !$sig.SignerCertificate -or !$sig.TimeStamperCertificate) {
        throw "Invalid Authenticode signature or missing timestamp on $path ($($sig.Status))"
    }
    if ($publisher -and $publisher -ne $sig.SignerCertificate.Subject) { throw 'Publisher mismatch' }
    $publisher = $sig.SignerCertificate.Subject
    & $tool.FullName verify /pa /all /tw /v $path
    if ($LASTEXITCODE) { throw "Signature verification failed for $path" }
}
