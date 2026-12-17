# This runs only as part of provisioning an isolated test guest.
. "$PSScriptRoot\guard.ps1"
$id = Assert-LabMachine -Provision
$dest = 'C:\Windows\AIC-Lab'
if ($PSScriptRoot -ine $dest) { throw 'Unexpected provision path.' }
Set-Location -LiteralPath $dest
$log = Join-Path $dest 'provision.log'
try {
    $run = $id.run
    Write-LabEvent 'provision' @{phase='begin';name=$id.name}
    if (Test-Path -LiteralPath "$dest\sample.msix") { throw 'Only fresh provisioning is supported.' }
    $sdk = Join-Path $dest 'sdk.zip'
    if ((Get-FileHash -LiteralPath $sdk -Algorithm SHA256).Hash -ne '4C2E0D85F3490E7F7C065C35B4C47FE913B1BC9627E9711AE349B2CDC7EDC791') { throw 'Microsoft SDK mismatch.' }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [IO.Compression.ZipFile]::ExtractToDirectory($sdk, "$dest\make")
    $tools = "$dest\make\bin\10.0.26100.0\x64"
    $src = "$dest\appx"
    [IO.Directory]::CreateDirectory($src) | Out-Null
    [IO.File]::WriteAllText("$src\AppxManifest.xml", [IO.File]::ReadAllText("$dest\Manifest.xml").Replace('@RUN@',$run))
    Add-Type -AssemblyName System.Drawing
    foreach ($n in 44,50,150) {
        $logo = New-Object System.Drawing.Bitmap($n,$n)
        $graphics=[Drawing.Graphics]::FromImage($logo)
        try {
            $graphics.Clear([Drawing.Color]::FromArgb(23,57,87))
            $graphics.FillRectangle([Drawing.Brushes]::White, [int]($n/4),[int]($n/4),[int]($n/2),[int]($n/2))
            $logo.Save("$src\Logo$n.png",[Drawing.Imaging.ImageFormat]::Png)
        } finally { $graphics.Dispose(); $logo.Dispose() }
    }
    [IO.File]::WriteAllText("$dest\Demo.cs",'static class Demo { public static int Main() { return 0; } }')
    & "$env:SystemRoot\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /target:winexe /platform:x64 "/out:$src\Sample.exe" "$dest\Demo.cs" >>$log 2>&1
    if ($LASTEXITCODE) { throw 'Building the inert test app failed.' }
    & "$tools\makeappx.exe" pack /d $src /p "$dest\sample.msix" /h SHA256 >>$log 2>&1
    if ($LASTEXITCODE) { throw 'Packing MSIX failed.' }
    [IO.File]::WriteAllText("$src\AppxManifest.xml", [IO.File]::ReadAllText("$src\AppxManifest.xml").Replace('Version="1.0.0.0"','Version="1.0.1.0"'))
    & "$tools\makeappx.exe" pack /d $src /p "$dest\upgrade.msix" /h SHA256 >>$log 2>&1
    if ($LASTEXITCODE) { throw 'Packing upgrade failed.' }
    $null = Assert-LabMachine -Provision
    $cert = New-SelfSignedCertificate -Type Custom -Subject "CN=AICLab-$run" -KeyUsage DigitalSignature -KeyExportPolicy NonExportable -KeyLength 2048 -HashAlgorithm SHA256 -CertStoreLocation 'Cert:\LocalMachine\My' -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3','2.5.29.19={text}') -NotAfter ([DateTime]::Now.AddDays(7))
    & "$tools\signtool.exe" sign /sm /s My /sha1 $cert.Thumbprint /fd SHA256 "$dest\sample.msix" >>$log 2>&1
    if ($LASTEXITCODE) { throw 'Signing guest sample failed.' }
    & "$tools\signtool.exe" sign /sm /s My /sha1 $cert.Thumbprint /fd SHA256 "$dest\upgrade.msix" >>$log 2>&1
    if ($LASTEXITCODE) { throw 'Signing guest upgrade failed.' }
    $null = Assert-LabMachine -Provision
    $public = Export-Certificate -Cert $cert -FilePath "$dest\sample.cer" -Type CERT
    Import-Certificate -FilePath $public.FullName -CertStoreLocation 'Cert:\LocalMachine\TrustedPeople' | Out-Null
    $record = [ordered]@{hash=(Get-FileHash -LiteralPath "$dest\sample.msix").Hash;upgrade=(Get-FileHash -LiteralPath "$dest\upgrade.msix").Hash;thumbprint=$cert.Thumbprint;subject=$cert.Subject;name="AICLab.Msix.$run"}
    [IO.File]::WriteAllText("$dest\sample.json", ($record|ConvertTo-Json -Compress))
    Write-LabEvent 'provision' @{phase='ready';hash=$record.hash;subject=$record.subject}
} catch {
    $message = $_.Exception.Message + ' ' + $_.ScriptStackTrace
    Add-Content -LiteralPath $log -Value $message -Encoding UTF8
    Write-LabEvent 'provision-failed' @{message=$message;log=@(Get-Content $log -Tail 12)}
    throw
}
