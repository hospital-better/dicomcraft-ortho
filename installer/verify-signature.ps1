param([Parameter(Mandatory)][string[]]$Files)
$ErrorActionPreference='Stop'
. "$PSScriptRoot\sign.ps1"
$tool = $null
$publisher = $null
foreach ($path in $Files) {
    $sig = Get-AuthenticodeSignature -LiteralPath $path
    if ($sig.Status -ne 'Valid' -or !$sig.SignerCertificate -or !$sig.TimeStamperCertificate) {
        throw "Invalid Authenticode signature or missing timestamp on $path ($($sig.Status))"
    }
    if ($publisher -and $publisher -ne $sig.SignerCertificate.Subject) { throw 'Publisher mismatch' }
    $publisher = $sig.SignerCertificate.Subject
    if (!$tool) { $tool = Get-DvSignTool }
    & $tool verify /pa /all /tw /v $path
    if ($LASTEXITCODE) { throw "Signature verification failed for $path" }
}
