# Interactive guest entry point. Launch the unmodified ZIP before introducing any samples.
. "$PSScriptRoot\guard.ps1"
$id = Assert-LabMachine
if ([IO.DriveInfo]::new([IO.Path]::GetPathRoot($PSScriptRoot)).DriveType -ne 'CDRom' -or
    [IO.File]::ReadAllText("$PSScriptRoot\identity.json") -cne [IO.File]::ReadAllText('C:\Windows\AIC-Lab\identity.json')) {
    throw 'Only the matching read-only test disc may be used.'
}
$job = [IO.File]::ReadAllText("$PSScriptRoot\job.json") | ConvertFrom-Json
if ($job.run -cne $id.run -or $job.mode -notin 'full','startup','msi','machine','portable','storage','extended','msix-lock','keyboard' -or $job.version -notmatch '^\d+\.\d+\.\d+$') {
    throw 'Unexpected media.'
}
$base = Join-Path $env:LOCALAPPDATA ('AIC-Lab-'+$id.run)
$null = Assert-LabFolder $base
Add-Type -Path "$PSScriptRoot\Display.cs" -ReferencedAssemblies System.Drawing,System
if ($job.width -lt 1024 -or $job.width -gt 3840 -or $job.height -lt 768 -or $job.height -gt 2160 -or $job.scale -notin 100,125,150,200) { throw 'Unknown display options.' }
$requested=[int](96*$job.scale/100)
$changed=[LabDisplay]::Change($job.width,$job.height)
Start-Sleep -Seconds 2
if ($job.scale -ne 100) {
    $desktop='HKCU:\Control Panel\Desktop'
    # Windows PowerShell 5.1 can throw on a missing value even with SilentlyContinue.
    # New profiles normally have no custom DPI value at all.
    $setting=(Get-Item -LiteralPath $desktop -ErrorAction Stop).GetValue('LogPixels',0)
    if ($setting -ne $requested) {
        $null=Assert-LabMachine
        New-ItemProperty -LiteralPath $desktop -Name Win8DpiScaling -PropertyType DWord -Value 1 -Force | Out-Null
        New-ItemProperty -LiteralPath $desktop -Name LogPixels -PropertyType DWord -Value $requested -Force | Out-Null
        Write-LabEvent 'guest-restart-needed' @{requested=$requested;display=$changed}
        Write-Host 'Guest scale prepared. Restart only the disposable VM.'
        exit 0
    }
}
if (Test-Path -LiteralPath $base) { throw 'This run requires a fresh snapshot.' }
function Read-Sha([string]$Path) { (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash }
function Report([string]$Event,$Details) {
    Write-Host ("{0:HH:mm:ss} {1}" -f (Get-Date),$Event)
    Write-LabEvent $Event $Details
}
function Fail-If([bool]$Check,[string]$Why) { if ($Check) { throw $Why } }

Add-Type -AssemblyName System.IO.Compression.FileSystem
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using System.Text;
using System.Collections.Generic;
public class GuestWindow {
    public delegate bool Walk(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr h, Walk cb, IntPtr param);
    [DllImport("user32.dll", CharSet=CharSet.Unicode,EntryPoint="SendMessageTimeoutW",ExactSpelling=true)]
    static extern IntPtr ReadControl(IntPtr h, uint msg, IntPtr count, StringBuilder output, uint flags, uint timeout, out IntPtr copied);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder str, int n);
    public static string Class(IntPtr h) {
        StringBuilder b = new StringBuilder(260); GetClassName(h, b, 260); return b.ToString();
    }
    public static string Dialog(IntPtr h) {
        List<string> lines = new List<string>();
        EnumChildWindows(h, delegate(IntPtr child,IntPtr l){
            StringBuilder b = new StringBuilder(2048);
            IntPtr copied;
            if(Class(child)=="Static") ReadControl(child, 0xD, new IntPtr(b.Capacity), b, 2, 400, out copied);
            if (b.Length>0) lines.Add(b.ToString());
            return true;
        },IntPtr.Zero);
        return string.Join(" ",lines.ToArray());
    }
}
"@

function Save-Evidence {
    $evidence=Join-Path $base 'evidence.zip'
    [IO.Compression.ZipFile]::CreateFromDirectory("$base\report",$evidence)
    $blob=[IO.File]::ReadAllBytes($evidence)
    Fail-If ($blob.Length -gt 16MB) 'Evidence exceeds size limit.'
    Report 'file-begin' @{size=$blob.Length;sha256=(Read-Sha $evidence)}
    $port=[IO.Ports.SerialPort]::new('COM1',115200,[IO.Ports.Parity]::None,8,[IO.Ports.StopBits]::One)
    try {
        $port.WriteTimeout=30000
        $port.Open()
        for($i=0;$i -lt $blob.Length;$i+=12288) {
            $n=[math]::Min(12288,$blob.Length-$i)
            $port.WriteLine("DATA|$i|"+[Convert]::ToBase64String($blob,$i,$n))
        }
        $port.BaseStream.Flush()
        while ($port.BytesToWrite -gt 0) {Start-Sleep -Milliseconds 20}
    } finally { $port.Dispose() }
    return $blob.Length
}

function Test-Launch([string]$Label,[switch]$Unavailable,[switch]$BetaOnly) {
    $settings = [Diagnostics.ProcessStartInfo]::new($exe)
    $settings.WorkingDirectory = $dest
    $settings.UseShellExecute = $false
    if ($BetaOnly) {
        # This clean image has no Edge Beta. Restrict this process's runtime
        # search without changing machine policy or the installed components.
        $settings.EnvironmentVariables['WEBVIEW2_RELEASE_CHANNELS'] = '1'
    } elseif ($Unavailable) {
        $empty = Join-Path $base 'empty-runtime'
        [IO.Directory]::CreateDirectory($empty) | Out-Null
        $settings.EnvironmentVariables['WEBVIEW2_BROWSER_EXECUTABLE_FOLDER'] = $empty
    }
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $p = [Diagnostics.Process]::Start($settings)
    $ok = $false
    try {
        $title = if (!$Unavailable -and [version]$job.version -ge [version]'0.5.0') { 'AI Cleaner · 卸载 AI 工具' } else { 'AI Cleaner' }
        $handle = [IntPtr]::Zero
        do {
            Start-Sleep -Milliseconds 100
            $p.Refresh()
            if ($p.HasExited) { throw "$Label exited $($p.ExitCode) before a window opened." }
            if ($p.MainWindowTitle -ceq $title) { $handle = $p.MainWindowHandle }
        } until ($handle -ne [IntPtr]::Zero -or $watch.Elapsed.TotalSeconds -ge 50)
        $ms = $watch.ElapsedMilliseconds
        if ($handle -eq [IntPtr]::Zero) { throw "$Label has no main window." }
        $class = [GuestWindow]::Class($handle)
        $dpi = [GuestWindow]::GetDpiForWindow($handle)
        $note = ''
        if ($class -eq '#32770') { $note = [GuestWindow]::Dialog($handle) }
        if ($Unavailable) { Start-Sleep -Seconds 1 } else { Start-Sleep -Seconds 7 }
        $p.Refresh()
        $web = @(Get-CimInstance Win32_Process -Filter ("ParentProcessId="+$p.Id+" AND Name='msedgewebview2.exe'")).Count
        $bounds=[LabDisplay]::Measure($handle)
        $ok = !$p.HasExited -and [GuestWindow]::IsWindowVisible($handle) -and $web -gt 0 -and $class -ne '#32770'
        Report $Label @{title=$p.MainWindowTitle;windowMs=$ms;visibleWithRuntime=$ok;class=$class;dpi=$dpi;runtimeChildren=$web;message=$note;frame=$bounds;requestedDpi=$requested;display=$changed;forcedEmptyRuntime=($Unavailable -and !$BetaOnly);betaOnly=[bool]$BetaOnly}
        # Capture only the client window in this disposable VM. Never copy a desktop to the host.
        if ($bounds.Fits -and ($ok -or $class -eq '#32770')) {
            $bounds.Capture((Join-Path "$base\report" ("window-"+$Label+".jpg")))
        }
        if (!$Unavailable -and !$ok) { throw 'First launch did not produce a browser-backed application window.' }
        if ($Unavailable -and ($class -ne '#32770' -or $web -ne 0 -or $note -notmatch 'WebView2' -or $note -notmatch '安装|运行时')) {
            throw 'No Chinese native message when WebView2 failed.'
        }
        if (!$p.CloseMainWindow() -or !$p.WaitForExit(20000)) { throw "Could not close $Label normally." }
        Report ($Label+'-closed') @{exit=$p.ExitCode}
    } finally {
        # Only the deliberately broken launch of this guest-only executable may be stuck.
        if ($Unavailable -and !$p.HasExited -and $p.MainModule.FileName -ieq $exe) {
            $p.Kill()
            $null = $p.WaitForExit(10000)
        }
        $p.Dispose()
    }
}

try {
    $os = Get-CimInstance Win32_OperatingSystem
    $reg = Get-ItemProperty -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
    $runtimes=@(Get-ItemProperty 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\*' -ErrorAction SilentlyContinue | Where-Object { $_.PSObject.Properties['name'] -and $_.name -match 'WebView2' } | ForEach-Object { $_.pv })
    if (!$runtimes.Count) {
        $runtimes=@(Get-ItemProperty -Path 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*','HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*' -ErrorAction SilentlyContinue |
            Where-Object { $_.PSObject.Properties['DisplayName'] -and $_.DisplayName -like '*WebView2*' } | ForEach-Object { $_.DisplayVersion })
    }
    $actual = Read-Sha "$PSScriptRoot\app.zip"
    Fail-If ($actual -ine $job.sha256) 'ZIP checksum does not match.'
    $provisioned = Test-Path -LiteralPath 'C:\Windows\AIC-Lab\sample.json'
    Report 'machine' @{edition=$os.Caption;build=($os.BuildNumber+'.'+$reg.UBR);version=$reg.DisplayVersion;arch=$os.OSArchitecture;
        name=$id.name;account=$id.account;admin=$false;ipAdapters=0;vm='VMware';systemCulture=(Get-Culture).Name;
        desktop=[Windows.Forms.Screen]::PrimaryScreen.Bounds.ToString();webview2=$runtimes;msixReady=$provisioned;
        width=$job.width;height=$job.height;scale=$job.scale;
        sha256=$actual;appVersion=$job.version;mode=$job.mode;run=$id.run}
    if (!$provisioned -and (Test-Path -LiteralPath 'C:\Windows\AIC-Lab\setup.txt')) {
        Report 'msix-stage-log' @(Get-Content -LiteralPath 'C:\Windows\AIC-Lab\setup.txt' -Tail 15)
    }
    Fail-If ([int]$os.BuildNumber -lt 22000 -or ![Environment]::Is64BitOperatingSystem) 'Expected Windows 11 x64.'
    Fail-If ((Test-Path -LiteralPath "$env:LOCALAPPDATA\AICleaner") -or (Test-Path -LiteralPath "$env:USERPROFILE\.codex")) 'Unexpected existing data.'
    $null=[IO.Directory]::CreateDirectory($base)
    $dest=Join-Path $base '中文 便携版'
    [IO.Compression.ZipFile]::ExtractToDirectory("$PSScriptRoot\app.zip",$dest)
    $exe=Join-Path $dest 'AI-Cleaner.exe'
    $names=@(Get-ChildItem -LiteralPath $dest | ForEach-Object Name)
    Fail-If (@(Compare-Object $names @('AI-Cleaner.exe','WebView2Loader.dll','使用说明.txt','ThirdPartyNotices.txt')).Count -gt 0) 'Unexpected ZIP content.'
    Fail-If ((Read-Sha $exe) -ine $job.exe) 'Executable changed.'
    Report 'extracted' @{files=$names;hash=(Read-Sha $exe);version=([Diagnostics.FileVersionInfo]::GetVersionInfo($exe).ProductVersion)}
    $null=[IO.Directory]::CreateDirectory("$base\report")
    Test-Launch 'first'
    Test-Launch 'second'
    try { Test-Launch 'unavailable' -Unavailable } catch { Report 'runtime-test-failed' $_.Exception.Message }
    try { Test-Launch 'missing-channel' -Unavailable -BetaOnly } catch { Report 'runtime-test-failed' $_.Exception.Message }
    if ($job.mode -eq 'startup') { $null=Save-Evidence; Report 'finished' 'startup'; exit 0 }
    $null=Assert-LabFolder $base
    Fail-If ((Read-Sha "$PSScriptRoot\node.zip") -ine '313fa40c0d7b18575821de8cb17483031fe07d95de5994f6f435f3b345f85c66') 'Unexpected Node.js.'
    [IO.Compression.ZipFile]::ExtractToDirectory("$PSScriptRoot\node.zip",$base)
    $node="$base\node-v24.14.0-win-x64\node.exe"
    $env:AICLEANER_QA_SCREENSHOTS='1'
    $env:NO_COLOR='1'
    $env:NPM_CONFIG_OFFLINE='true'
    $env:NPM_CONFIG_UPDATE_NOTIFIER='false'
    $env:NPM_CONFIG_CACHE=Join-Path $base 'npm-cache'
    Set-Location -LiteralPath $base
    if ($job.mode -eq 'portable') {
        $env:Path=[IO.Path]::GetDirectoryName($node)+';'+$env:Path
        [Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
        $log="$base\portable.log"
        $errors="$base\portable.errors"
        $script="$PSScriptRoot\scripts\qa\portable.mjs"
        $null=[IO.Directory]::CreateDirectory("$base\app")
        Copy-Item -LiteralPath "$PSScriptRoot\app.zip","$PSScriptRoot\app.zip.sha256" -Destination $base
        Fail-If ((Read-Sha "$base\app.zip") -ine $job.sha256) 'Portable smoke ZIP changed.'
        foreach($file in @('AI-Cleaner.exe','WebView2Loader.dll','guide.txt','ThirdPartyNotices.txt')) {
            $name=if($file -ceq 'guide.txt'){'使用说明.txt'}else{$file}
            Copy-Item -LiteralPath "$PSScriptRoot\app\$file" -Destination "$base\app\$name"
        }
        $env:TEMP=$env:TMP=([IO.Directory]::CreateDirectory("$base\temp")).FullName
        $p=Start-Process -FilePath $node -ArgumentList ('"'+$script+'" "'+$base+'\app.zip"') -WorkingDirectory $base -WindowStyle Hidden -PassThru -Wait -RedirectStandardOutput $log -RedirectStandardError $errors
        $result=[IO.File]::ReadAllText($log)
        $reason=[IO.File]::ReadAllText($errors)
        $ok=($p.ExitCode -eq 0 -and $result.Contains('PASS Windows portable smoke test'))
        Report 'portable-smoke' @{passed=$ok;code=$p.ExitCode;output=$result.Substring(0,[Math]::Min(1300,$result.Length));
            error=$reason.Substring(0,[Math]::Min(1200,$reason.Length));scriptSha256=Read-Sha $script}
        $roots=@(Get-ChildItem -LiteralPath "$base\temp" -Directory | Where-Object { $_.Name -cmatch '^aic-qa-[a-zA-Z0-9]{6}$' -and !($_.Attributes -band [IO.FileAttributes]::ReparsePoint) })
        if ($roots.Count -eq 1) {
            foreach ($name in 'about','client-offline','readonly','preview','done','history','restore-confirm','restored','claude-restored','failure','invalid','fail') {
                $source=Join-Path $roots[0].FullName ("fixture-"+$name+".png")
                if (Test-Path -LiteralPath $source -PathType Leaf) {
                    $pic=Get-Item -LiteralPath $source
                    Fail-If (($pic.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $pic.Length -gt 3MB) 'Unexpected screenshot.'
                    Copy-Item -LiteralPath $source -Destination "$base\report"
                }
            }
        }
        $exit=if($ok){0}else{1}
        $length=Save-Evidence
        Report 'finished' @{code=$exit;bytes=$length}
        exit $exit
    }
    if ($job.mode -notin 'storage','extended','msix-lock','keyboard') {
        Fail-If ((Read-Sha "$PSScriptRoot\wix.zip") -ine '15D50463C73DCE31FBEA5440AC33AF47E92D54D4188166D207E9E39577B8FE0F') 'Unexpected WiX.'
        [IO.Compression.ZipFile]::ExtractToDirectory("$PSScriptRoot\wix.zip","$base\wix")
    }
    & $node "$PSScriptRoot\verify.mjs" | ForEach-Object {
        $line=[string]$_
        if ($line.StartsWith('QA:')) {
            $row=[Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($line.Substring(3))) | ConvertFrom-Json
            Report $row.name $row.detail
        } else {Write-Host $line}
    }
    $exit=$LASTEXITCODE
    Report 'node-exited' $exit
    $length=Save-Evidence
    Report 'finished' @{code=$exit;bytes=$length}
    exit $exit
} catch {
    $message=$_.Exception.Message+"`n"+$_.ScriptStackTrace
    Write-Host $message
    Report 'failed' $message
    exit 1
}
