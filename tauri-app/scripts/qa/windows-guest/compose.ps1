#requires -Version 7.2
# Read-only media builder. No test install/uninstall command is ever run by this script.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$VmConfig,
    [Parameter(Mandatory)][string]$Inputs,
    [Parameter(Mandatory)][string]$Iso,
    [Parameter(Mandatory)][ValidatePattern('^[a-f0-9]{12}$')][string]$RunId,
    [Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version,
    [ValidateSet('full','startup','provision','msi','machine','portable','storage','extended','msix-lock','keyboard')][string]$Mode = 'full',
    [switch]$ExclusiveManifest,
    [ValidateSet(100,125,150,200)][int]$Scale = 100,
    [ValidateRange(1024,3840)][int]$Width = 1280,
    [ValidateRange(768,2160)][int]$Height = 800,
    [string]$MkIso = 'C:\Program Files (x86)\VMware\VMware Workstation\mkisofs.exe'
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
if ($ExclusiveManifest -and $Mode -ne 'msix-lock') { throw 'ExclusiveManifest is only for a lab MSIX.' }
$project = (Resolve-Path -LiteralPath "$PSScriptRoot\..\..\..").Path
$display = 'AIC-QA-'+$RunId.Substring(0,8)
$vm = Get-Content -LiteralPath $VmConfig -Raw
if ($vm -notmatch ('(?m)^displayName = "'+[regex]::Escape($display)+'"\s*$') -or
    $vm -notmatch '(?im)^ethernet0.present = "FALSE"' -or
    $vm -match '(?im)^ethernet\d+\.present\s*=\s*"TRUE"|^sharedFolder\d+\.|^.*\.deviceType\s*=\s*"(?:rawDisk|auto detect|disk|hostDevice)"' -or
    $vm -notmatch '(?im)^isolation\.tools\.hgfs\.disable = "TRUE"' -or
    $vm -notmatch '(?im)^isolation\.tools\.paste\.disable = "TRUE"' -or
    $vm -notmatch '(?im)^isolation\.tools\.copy\.disable = "TRUE"' -or
    $vm -notmatch '(?im)^uuid\.bios\s*=\s*"([a-f0-9 -]+)"') { throw 'Use a dedicated, offline AI Cleaner VMware guest.' }
$raw=$Matches[1] -replace '[ -]', ''
if ($raw.Length -ne 32) { throw 'Unknown VM UUID.' }
$identity = [ordered]@{
    run=$RunId; name=$display; account='验收用户'
    uuids=@([guid]::new([Convert]::FromHexString($raw)).ToString(), [guid]::Parse($raw).ToString())
}
$target = [IO.Path]::GetFullPath($Iso)
if ([IO.Path]::GetExtension($target) -ine '.iso' -or (Test-Path -LiteralPath $target)) { throw 'Choose a fresh ISO output.' }
$stage = Join-Path ([IO.Path]::GetDirectoryName($target)) ('media-'+[guid]::NewGuid().ToString('N').Substring(0,12))
New-Item -ItemType Directory -Path $stage | Out-Null
function Copy-Checked([string]$File, [string]$Output, [string]$Hash) {
    if ($Hash -notmatch '^[0-9a-f]{64}$' -or (Get-FileHash -LiteralPath $File).Hash -ine $Hash) { throw "Digest mismatch for $Output" }
    Copy-Item -LiteralPath $File -Destination "$stage\$Output"
}
function Copy-Utf8([string]$Name) {
    $path=Join-Path $PSScriptRoot $Name
    [IO.File]::WriteAllText("$stage\$Name", [IO.File]::ReadAllText($path), [Text.UTF8Encoding]::new($true))
}
Copy-Utf8 'guard.ps1'
[IO.File]::WriteAllText("$stage\identity.json",($identity|ConvertTo-Json -Compress))
if ($Mode -eq 'provision') {
    Copy-Checked "$Inputs\sdk.nupkg" 'sdk.zip' '4C2E0D85F3490E7F7C065C35B4C47FE913B1BC9627E9711AE349B2CDC7EDC791'
    Copy-Utf8 'provision.ps1'
    Copy-Utf8 'Manifest.xml'
} else {
    $zip = "$project\dist\AI-Cleaner-tauri-$Version-windows-x64.zip"
    $digest = ([IO.File]::ReadAllText($zip+'.sha256')).Substring(0,64)
    if ($Version -eq '0.4.0' -and $digest -ine 'abe80f575de721ce2538d8d845ddf213c02ce2d0548acbf083a992b5aa6228f8') { throw 'Original 0.4.0 changed.' }
    Copy-Checked $zip 'app.zip' $digest
    $exeHash = (Get-FileHash -LiteralPath "$($zip.Substring(0,$zip.Length-4))\AI-Cleaner.exe").Hash
    if ($Version -eq '0.4.0' -and $exeHash -ine '9835b687eb7b8105e874888f1849952dd4b68e91b9d3c1b120be65e718d8cc31') { throw 'Original 0.4.0 EXE changed.' }
    $job = [ordered]@{
        mode=$Mode; run=$RunId; width=$Width; height=$Height; scale=$Scale; version=$Version; sha256=$digest; exe=$exeHash
        product=[guid]::NewGuid().ToString('B').ToUpperInvariant()
        upgrade=[guid]::NewGuid().ToString('B').ToUpperInvariant()
        component=[guid]::NewGuid().ToString('B').ToUpperInvariant()
    }
    if ($ExclusiveManifest) { $job['exclusiveManifest']=$true }
    [IO.File]::WriteAllText("$stage\job.json",($job|ConvertTo-Json -Compress))
    Copy-Utf8 'start.ps1'
    Copy-Utf8 'Display.cs'
    [IO.File]::WriteAllText("$stage\test.cmd",([IO.File]::ReadAllText("$PSScriptRoot\test.cmd") -replace '\r?\n', [Environment]::NewLine),[Text.Encoding]::ASCII)
    if ($Mode -in 'full','msi','machine','portable','storage','extended','msix-lock','keyboard') {
        Copy-Checked "$Inputs\node.zip" 'node.zip' '313fa40c0d7b18575821de8cb17483031fe07d95de5994f6f435f3b345f85c66'
    }
    if ($Mode -eq 'portable') {
        # Run the repository's original portable smoke script without patching it.
        $null=New-Item -ItemType Directory -Path "$stage\scripts\qa","$stage\app" -Force
        Copy-Item -LiteralPath "$project\scripts\qa\portable.mjs","$project\scripts\qa\harness.mjs" -Destination "$stage\scripts\qa"
        Copy-Item -LiteralPath "$project\package.json" -Destination $stage
        Copy-Item -LiteralPath ($zip+'.sha256') -Destination "$stage\app.zip.sha256"
        foreach($file in @('AI-Cleaner.exe','WebView2Loader.dll','使用说明.txt','ThirdPartyNotices.txt')) {
            # Some mkisofs builds on Windows mangle non-ASCII source file names.
            # Rename only the uncompressed reference, never modify the actual ZIP.
            $isoName=if($file -ceq '使用说明.txt'){'guide.txt'}else{$file}
            Copy-Item -LiteralPath (Join-Path ($zip.Substring(0,$zip.Length-4)) $file) -Destination "$stage\app\$isoName"
        }
    }
    if ($Mode -in 'full','msi','machine') {
        Copy-Checked "$Inputs\wix.nupkg" 'wix.zip' '15D50463C73DCE31FBEA5440AC33AF47E92D54D4188166D207E9E39577B8FE0F'
        foreach ($source in 'Sample.cs','Product.wxs','MsiPrompt.cs') { Copy-Utf8 $source }
    }
    if ($Mode -eq 'storage') {
        Copy-Item -LiteralPath "$PSScriptRoot\storage.mjs" -Destination $stage
    }
    if ($Mode -eq 'extended') {
        Copy-Item -LiteralPath "$PSScriptRoot\extended.mjs" -Destination $stage
        Copy-Utf8 'picker.ps1'
    }
    if ($Mode -in 'full','msi','machine','storage','extended','msix-lock','keyboard') {
        Copy-Utf8 'fixture.ps1'
        Copy-Item -LiteralPath "$PSScriptRoot\..\harness.mjs","$PSScriptRoot\verify.mjs" -Destination $stage
    }
}
if ((Get-AuthenticodeSignature -LiteralPath $MkIso).Status -ne 'Valid') { throw 'Untrusted ISO builder.' }
& $MkIso -quiet -J -joliet-long -R -V 'AIC_LAB' -o $target $stage
if ($LASTEXITCODE -or !(Test-Path -LiteralPath $target -PathType Leaf)) {throw 'Creating the read-only test disc failed.'}
[PSCustomObject]@{Iso=$target; Directory=$stage; Sha256=(Get-FileHash -LiteralPath $target).Hash; Machine=$display; Mode=$Mode}
