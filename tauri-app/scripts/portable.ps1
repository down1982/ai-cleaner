# Windows signing and archive verification. No recursive packaging or extraction of user-supplied entries.
[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][ValidateSet('Check','Create','Verify')][string]$Action,
    [Parameter(Mandatory=$true)][string]$Folder,
    [Parameter(Mandatory=$true)][string]$Version,
    [string]$Zip,
    [switch]$RequireSigned
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$folderPath = [IO.Path]::GetFullPath($Folder)
$exe = Join-Path $folderPath 'AI-Cleaner.exe'
$dll = Join-Path $folderPath 'WebView2Loader.dll'
$guide = ([string][char]0x4f7f) + [char]0x7528 + [char]0x8bf4 + [char]0x660e + '.txt'
$files = @('AI-Cleaner.exe','WebView2Loader.dll',$guide,'ThirdPartyNotices.txt')

function Test-BinaryIdentity {
    $info = [Diagnostics.FileVersionInfo]::GetVersionInfo($exe)
    if ($info.ProductName -ne 'AI Cleaner' -or $info.ProductVersion -ne $Version) {throw 'Product name or Windows version does not match.'}
    $loader = Get-AuthenticodeSignature -LiteralPath $dll
    if ($loader.Status -ne 'Valid' -or $loader.SignerCertificate.Subject -notmatch 'O=Microsoft Corporation(,|$)') {
        throw 'Microsoft WebView2 loader Authenticode validation failed.'
    }
    $app = Get-AuthenticodeSignature -LiteralPath $exe
    $valid = $app.Status -eq 'Valid' -and $null -ne $app.TimeStamperCertificate
    if ($app.Status -notin @('Valid','NotSigned')) {throw 'The executable has an invalid or untrusted signature.'}
    if ($RequireSigned -and -not $valid) {throw 'Public release blocked: a trusted timestamped Windows signature is required.'}
    [PSCustomObject]@{
        status = [string]$app.Status
        timestamped = $valid
        loader = [string]$loader.Status
        loaderVersion = [Diagnostics.FileVersionInfo]::GetVersionInfo($dll).ProductVersion
        version = $info.ProductVersion
    } | ConvertTo-Json -Compress
}

if ($Action -eq 'Check') {
    Test-BinaryIdentity
    exit 0
}
Add-Type -AssemblyName System.IO.Compression.FileSystem
Add-Type -AssemblyName System.IO.Compression
if ($Action -eq 'Create') {
    $archive = [IO.Compression.ZipFile]::Open($Zip,[IO.Compression.ZipArchiveMode]::Create,[Text.Encoding]::UTF8)
    try {
        foreach ($file in $files) {
            $source = Join-Path $folderPath $file
            [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive,$source,$file,[IO.Compression.CompressionLevel]::Optimal)
        }
    }
    finally { $archive.Dispose() }
}
$archive = [IO.Compression.ZipFile]::OpenRead($Zip)
try {
    if ($archive.Entries.Count -ne $files.Count) {throw 'Unexpected ZIP entry count.'}
    foreach ($file in $files) {
        $entry = $archive.GetEntry($file)
        if ($null -eq $entry -or $entry.FullName -cne $file) {throw 'Missing or renamed ZIP entry.'}
        $source = Join-Path $folderPath $file
        if ($entry.Length -ne (Get-Item -LiteralPath $source).Length) {throw 'Unexpected ZIP entry length.'}
        $stream = $entry.Open()
        try { $actual = (Get-FileHash -InputStream $stream -Algorithm SHA256).Hash }
        finally { $stream.Dispose() }
        if ($actual -ne (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash) {
            throw 'ZIP entry digest does not match the verified portable folder.'
        }
    }
}
finally { $archive.Dispose() }
Test-BinaryIdentity
