[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidateSet('assert','catalog','build-exe','install-exe','mutate-exe','query-exe','protect-exe','unprotect-exe','install-msi','query-msi','arm-msi','disarm-msi','msi-dialog','install-msix','upgrade-msix','query-msix','hold-msix','free-msix','frame','inspect-zip','check-folder','lock','unblock','storage-sparse','storage-deny','storage-map','storage-unmap','pick-history','pick-restore','pick-cancel','scratch-disk')]
    [string]$Action,
    [ValidateSet('primary','delayed','old')][string]$Tag='primary',
    [ValidateSet('yes','no','fail')][string]$Answer='yes',
    [int]$AppProcess=0,
    [string]$Target=''
)
. "$PSScriptRoot\guard.ps1"
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$ProgressPreference='SilentlyContinue'
$id=Assert-LabMachine
$run=$id.run
$base=Join-Path $env:LOCALAPPDATA ('AIC-Lab-'+$run)
if (!(Test-Path -LiteralPath $base -PathType Container)) { throw 'No guest run.' }
$null=Assert-LabFolder $base
if ([IO.DriveInfo]::new([IO.Path]::GetPathRoot($PSScriptRoot)).DriveType -ne 'CDRom' -or
    [IO.File]::ReadAllText("$PSScriptRoot\identity.json") -cne [IO.File]::ReadAllText('C:\Windows\AIC-Lab\identity.json')) {throw 'Wrong media.'}
$job=[IO.File]::ReadAllText("$PSScriptRoot\job.json") | ConvertFrom-Json
$guid=$job.product
if ($guid -notmatch '^\{[0-9A-F]{8}-(?:[0-9A-F]{4}-){3}[0-9A-F]{12}\}$' -or $job.run -cne $run -or $job.mode -notin 'full','msi','machine','storage','extended','msix-lock','keyboard') {throw 'Invalid guest job.'}
if ($job.mode -eq 'keyboard' -and $Action -notin 'assert','catalog','frame') {throw 'This disc only checks keyboard input.'}
if ($job.mode -eq 'msix-lock' -and $Action -notin 'assert','catalog','install-msix','query-msix','hold-msix','free-msix') {throw 'Only the lab MSIX can be tested here.'}
if ($job.mode -eq 'extended' -and $Action -notin 'assert','catalog','pick-history','pick-restore','pick-cancel','scratch-disk','frame') {throw 'This disc only tests backup UX and storage.'}
if ($job.mode -eq 'storage' -and $Action -notin 'assert','catalog','inspect-zip' -and $Action -notlike 'storage-*') {throw 'This disc is only for storage tests.'}
$arp='HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall'
$entry="$arp\AICLab-$run-$Tag"
$folder=Join-Path $base ("测试 程序 " + $Tag)
$setup=Join-Path $base 'Sample Setup.exe'
$msiKey="HKCU:\Software\AICLab\$run"
$msiDir=Join-Path $env:LOCALAPPDATA ("AIC-MSI-"+$run)
$pkg="AICLab.Msix.$run"
$scopeExpected='0'
if ($job.mode -eq 'machine') {
    if ($Action -notin 'assert','catalog','install-msi','query-msi','msi-dialog') {throw 'Wrong machine MSI test action.'}
    $msiDir=Join-Path $env:ProgramFiles ("AIC-MSI-"+$run)
    $msiKey="HKLM:\Software\AICLab\$run"
    $scopeExpected='1'
}
$msiLog=Join-Path $base 'install-msi.log'
$stage='C:\Windows\AIC-Lab'
$app=Join-Path $base '中文 便携版\AI-Cleaner.exe'
$utf8=[Text.UTF8Encoding]::new($true)
Set-Location -LiteralPath $base
function Result($Object) {
    [Console]::WriteLine((ConvertTo-Json -InputObject $Object -Compress -Depth 8))
}
function Require([bool]$Ok,[string]$Why){if (!$Ok){throw $Why}}
function Add-OrdinaryResidual([string]$Display) {
    $dir=Join-Path $env:APPDATA $Display
    Require (!(Test-Path -LiteralPath $dir)) 'Residual marker exists.'
    $null=[IO.Directory]::CreateDirectory($dir)
    [IO.File]::WriteAllText("$dir\retain.txt",$run)
}
function Get-ExeRecord {
    $exists = Test-Path -LiteralPath $entry
    $data = if ($exists) {Get-ItemProperty -LiteralPath $entry} else {$null}
    $receipt=Join-Path $base ($Tag+'.receipt')
    $identity=$false
    if ($exists) {
        $identity=($data.DisplayName -ceq "AIC QA EXE $run $Tag" -and $data.InstallLocation -ieq $folder -and
            $data.UninstallString -ceq ('"'+$setup+'" /remove '+$Tag+' '+$run))
    }
    [ordered]@{registered=$exists;matches=$identity;file=(Test-Path -LiteralPath "$folder\Sample.exe");
        marker=((Test-Path -LiteralPath "$folder\sample.txt") -and [IO.File]::ReadAllText("$folder\sample.txt") -ceq $run);
        receipt=if (Test-Path -LiteralPath $receipt) {[IO.File]::ReadAllText($receipt)} else {''}}
}
function Get-MsiRecord {
    $keys=@(foreach ($root in @($arp,'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall','HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall')) {
        foreach ($entryKey in Get-ItemProperty -Path "$root\*" -ErrorAction SilentlyContinue) {
            if ($entryKey.PSChildName -eq $guid -or ($entryKey.PSObject.Properties['DisplayName'] -and $entryKey.DisplayName -ceq "AIC QA MSI $run")) {
                $entryKey | Select-Object PSChildName,DisplayName,UninstallString,Publisher,DisplayVersion,WindowsInstaller,@{n='root';e={$root}}
            }
        }
    })
    $exists=($keys.Count -gt 0)
    $arpMatch=($keys.Count -eq 1 -and $keys[0].DisplayName -ceq "AIC QA MSI $run" -and $keys[0].Publisher -ceq 'AI Cleaner QA' -and
        $keys[0].WindowsInstaller -eq 1 -and $keys[0].UninstallString -match [regex]::Escape($guid))
    $installer = New-Object -ComObject WindowsInstaller.Installer
    $state = $installer.GetType().InvokeMember('ProductState',[Reflection.BindingFlags]::GetProperty,$null,$installer,@($guid))
    $matched=$false
    $details=@{}
    if ($state -eq 5) {
        foreach ($field in @('InstalledProductName','Publisher','VersionString','InstallLocation','AssignmentType')) {
            try { $details[$field]=$installer.GetType().InvokeMember('ProductInfo',[Reflection.BindingFlags]::GetProperty,$null,$installer,@($guid,$field)) }
            catch { $details[$field]='' }
        }
        $matched=($details.InstalledProductName -ceq "AIC QA MSI $run" -and $details.Publisher -ceq 'AI Cleaner QA' -and
            $details.VersionString -ceq '1.0.0' -and $details.AssignmentType -eq $scopeExpected -and
            $details.InstallLocation.TrimEnd('\') -ieq $msiDir -and (!$exists -or $arpMatch))
    }
    $sid=[Security.Principal.WindowsIdentity]::GetCurrent().User.Value
    $products="HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Installer\UserData\$sid\Products"
    $properties=@(Get-ItemProperty -Path "$products\*\InstallProperties" -ErrorAction SilentlyContinue |
        Where-Object { $_.PSObject.Properties['DisplayName'] -and $_.DisplayName -ceq "AIC QA MSI $run" } |
        Select-Object DisplayName,WindowsInstaller,UninstallString,SystemComponent,NoRemove,DisplayVersion,InstallLocation)
    $value=Get-ItemPropertyValue -LiteralPath $msiKey -Name MSI -ErrorAction SilentlyContinue
    [ordered]@{registered=($state -eq 5);arp=$exists;keys=$keys;matches=$matched;productState=$state;details=$details;properties=$properties;
        file=Test-Path -LiteralPath "$msiDir\marker.txt";marker=($value -ceq $run);guid=$guid}
}
function Get-MsixRecord {
    $records=@(Get-AppxPackage -Name $pkg -PackageTypeFilter Main -ErrorAction Stop | Where-Object Name -eq $pkg)
    Require ($records.Count -le 1) 'Ambiguous MSIX identity.'
    if (!$records.Count) {return [ordered]@{registered=$false;matches=$false;family='';fullName='';version='';launcher=$false}}
    $p=$records[0]
    $matches=($p.Publisher -ceq "CN=AICLab-$run" -and !$p.NonRemovable -and !$p.IsFramework -and $p.Name -ceq $pkg)
    $launch=@(Get-StartApps | Where-Object AppID -eq ($p.PackageFamilyName+'!Lab'))
    [ordered]@{registered=$true;matches=$matches;family=$p.PackageFamilyName;fullName=$p.PackageFullName;
        version=$p.Version.ToString();launcher=($launch.Count -gt 0);publisher=$p.Publisher;signature=$p.SignatureKind.ToString()}
}
switch ($Action) {
    'frame' {
        Require ($job.mode -in 'full','extended','keyboard' -and $job.scale -eq 100 -and $Target -cin @(
            'keyboard-found','software','about','backup-preview','backup-verified','invalid-zip','locked-file','cleanup-confirm',
            'cleanup-done','cleanup-restored','external-backups','restore-elsewhere','restore-elsewhere-done','full-during-backup'
        )) 'Unexpected evidence frame.'
        $process=Get-Process -Id $AppProcess -ErrorAction Stop
        Require ($process.Path -ieq $app -and $process.MainWindowTitle -ceq 'AI Cleaner · 卸载 AI 工具' -and
            (Get-FileHash -LiteralPath $app).Hash -ieq $job.exe) 'Only the tested build can supply a frame.'
        $dir=Get-Item -LiteralPath "$base\report" -Force
        $file=Join-Path $dir.FullName ("native-"+$Target+".png")
        Require ($dir.PSIsContainer -and !($dir.Attributes -band [IO.FileAttributes]::ReparsePoint) -and
            !(Test-Path -LiteralPath $file)) 'Expected an unused report name.'
        Add-Type -Path "$PSScriptRoot\Display.cs" -ReferencedAssemblies System.Drawing,System
        $handle=$process.MainWindowHandle
        $bounds=[LabDisplay]::Measure($handle)
        # Never copy the desktop. Capture just the tested window, and only
        # while it is the foreground window in this isolated VM.
        $foreground=($bounds.Fits -and $handle -ne [IntPtr]::Zero -and $handle -eq [LabDisplay]::GetForegroundWindow())
        if ($foreground) { $bounds.Capture($file) }
        Result @{name=$Target;captured=$foreground;width=$bounds.Right-$bounds.Left;height=$bounds.Bottom-$bounds.Top}
    }
    'scratch-disk' {
        Require ($job.mode -ceq 'extended') 'Wrong test media.'
        $volumes=@([IO.DriveInfo]::GetDrives()|Where-Object {
            $_.IsReady -and $_.DriveType -eq 'Fixed' -and $_.Name -ine 'C:\' -and $_.DriveFormat -eq 'NTFS' -and
            $_.VolumeLabel -ieq ('AICQA'+$run.Substring(0,8)) -and $_.TotalSize -gt 220MB -and $_.TotalSize -lt 257MB
        })
        Require ($volumes.Count -eq 1) 'Expected the small dedicated test partition.'
        $disk=$volumes[0]
        $mark=Join-Path $disk.Name 'fixture-id.txt'
        Require ([IO.File]::ReadAllText($mark).Trim() -ceq $run) 'Wrong test volume.'
        $scratch=Join-Path $disk.Name ('AIC-'+$run)
        Require (!(Test-Path -LiteralPath $scratch)) 'The scratch volume must be fresh.'
        $null=[IO.Directory]::CreateDirectory($scratch)
        Require (!((Get-Item -LiteralPath $scratch).Attributes -band [IO.FileAttributes]::ReparsePoint)) 'Unexpected link.'
        Result @{path=$scratch;size=$disk.TotalSize;free=$disk.AvailableFreeSpace;run=$run}
    }
    {$_ -like 'pick-*'} {
        $tmp = [IO.Path]::GetFullPath($env:TEMP)
        Require ($job.mode -ceq 'extended' -and $tmp -ieq "$env:LOCALAPPDATA\Temp" -and
            $Target -ceq [IO.Path]::GetFullPath($Target) -and
            $Target -cmatch ('^'+[regex]::Escape($tmp)+'\\aic-qa-[A-Za-z0-9]{6}\\ui-[A-Za-z0-9]{6}\\测试用户$')) 'Invalid test profile.'
        $proc=Get-Process -Id $AppProcess -ErrorAction Stop
        Require ($proc.Path -ieq $app -and (Get-FileHash $app).Hash -ieq $job.exe) 'Unexpected initiating app.'
        $name=if($Action -eq 'pick-history'){'旧的备份'}else{'新的副本'}
        $choice=Join-Path $Target $name
        for($cur=[IO.DirectoryInfo]::new($choice);$null -ne $cur;$cur=$cur.Parent){
            Require ($cur.Exists -and !($cur.Attributes -band [IO.FileAttributes]::ReparsePoint)) 'Unexpected picker location.'
        }
        $null=Assert-LabFolder $base
        . "$PSScriptRoot\picker.ps1"
        $out=Submit-LabFolder $AppProcess $Action $choice
        Result $out
    }
    'assert' {
        Require ((Get-FileHash -LiteralPath $app).Hash -ieq $job.exe) 'Unexpected production executable.'
        Result @{run=$run;account=$id.account;machine=$id.name;version=$job.version;administrator=$false;offline=$true}
    }
    'catalog' {
        $others=New-Object 'System.Collections.Generic.List[string]'
        foreach ($root in @($arp,'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall','HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall')) {
            if (!(Test-Path -LiteralPath $root)) {continue}
            foreach ($item in Get-ChildItem -LiteralPath $root) {
                if ($item.PSChildName -in @($guid,"AICLab-$run-primary","AICLab-$run-delayed","AICLab-$run-old")) {continue}
                $others.Add('win32|'+$root+'|'+$item.PSChildName)
            }
        }
        foreach ($p in Get-AppxPackage -PackageTypeFilter Main) {
            if ($p.Name -ne $pkg) { $others.Add('appx|'+$p.PackageFullName) }
        }
        $algorithm=[Security.Cryptography.SHA256]::Create()
        # Compare full identities without exporting the installed-software inventory.
        # Pass only a short key name to the guest driver for any newly observed entries.
        try {
            $catalog=@(foreach($line in $others) {
                $parts = $line.Split('|')
                $short = if ($parts[-1] -cmatch '^[a-zA-Z0-9._{} -]{1,160}$') { $parts[-1] } else { 'other' }
                [ordered]@{digest=[Convert]::ToBase64String($algorithm.ComputeHash([Text.Encoding]::UTF8.GetBytes($line)));
                    label=$parts[0]+'|'+$short}
            })
            Result $catalog
        } finally { $algorithm.Dispose() }
    }
    'build-exe' {
        Require (!(Test-Path -LiteralPath $setup)) 'Test installer already exists.'
        [IO.File]::WriteAllText("$base\setup.cs", [IO.File]::ReadAllText("$PSScriptRoot\Sample.cs").Replace('@RUN@',$run).Replace('@MACHINE@',$id.name),$utf8)
        $messages=& "$env:SystemRoot\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /target:winexe /platform:x64 "/out:$setup" "$base\setup.cs" 2>&1
        Require ($LASTEXITCODE -eq 0) "Guest sample build failed: $messages"
        Result @{sha256=(Get-FileHash -LiteralPath $setup).Hash}
    }
    'install-exe' {
        Require (!(Test-Path $entry) -and !(Test-Path -LiteralPath $folder)) 'EXE sample already exists.'
        $null=Assert-LabFolder $base
        $p=Start-Process -FilePath $setup -ArgumentList '/install',$Tag,$run -WindowStyle Hidden -PassThru -Wait
        Require ($p.ExitCode -eq 0) "Guest sample installation failed $($p.ExitCode)"
        Add-OrdinaryResidual "AIC QA EXE $run $Tag"
        Result (Get-ExeRecord)
    }
    'mutate-exe' {
        Require ((Get-ExeRecord).matches -and $Tag -eq 'old') 'Version-change test needs its own sample.'
        Set-ItemProperty -LiteralPath $entry -Name DisplayVersion -Value '2.0.0'
        Result (Get-ExeRecord)
    }
    'query-exe' {Result (Get-ExeRecord)}
    {$_ -in 'protect-exe','unprotect-exe'} {
        $proof=Get-ExeRecord
        Require ($Tag -eq 'primary' -and $proof.matches -and $proof.marker -and $proof.file -and !$proof.receipt) 'Wrong EXE sample.'
        if ($Action -eq 'protect-exe') {
            $null=New-ItemProperty -LiteralPath $entry -Name NoRemove -PropertyType DWord -Value 1
        } else {
            Require ((Get-ItemPropertyValue -LiteralPath $entry -Name NoRemove) -eq 1) 'Unexpected protection marker.'
            Remove-ItemProperty -LiteralPath $entry -Name NoRemove
        }
        Result (Get-ExeRecord)
    }
    'install-msi' {
        Require (!(Test-Path -LiteralPath "$arp\$guid") -and !(Test-Path -LiteralPath $msiDir) -and !(Test-Path -LiteralPath $msiKey)) 'MSI sample already exists.'
        $wix=[IO.File]::ReadAllText("$PSScriptRoot\Product.wxs").Replace('@RUN@',$run).Replace('@GUID@',$guid).Replace('@UPGRADE@',$job.upgrade).Replace('@COMPONENT@',$job.component)
        if ($job.mode -eq 'machine') {
            Require ($wix.Contains('InstallScope="perUser" InstallPrivileges="limited"') -and $wix.Contains('LocalAppDataFolder')) 'Unexpected WiX template.'
            $wix=$wix.Replace('InstallScope="perUser" InstallPrivileges="limited"','InstallScope="perMachine" InstallPrivileges="elevated"')
            $wix=$wix.Replace('LocalAppDataFolder','ProgramFiles64Folder').Replace('Root="HKCU"','Root="HKLM"')
        }
        [IO.File]::WriteAllText("$base\product.wxs",$wix,$utf8)
        [IO.File]::WriteAllText("$base\marker.txt",$run)
        $messages=& "$base\wix\tools\candle.exe" -nologo -arch x64 -out product.wixobj product.wxs 2>&1
        Require ($LASTEXITCODE -eq 0) "WiX compile failed: $messages"
        $messages=& "$base\wix\tools\light.exe" -nologo -sval -out sample.msi product.wixobj 2>&1
        Require ($LASTEXITCODE -eq 0) "WiX link failed: $messages"
        $null=Assert-LabFolder $base
        if ($job.mode -eq 'machine') {
            Require ($Action -ceq 'install-msi' -and $guid -ceq $job.product -and $id.run -ceq $run) 'Not the machine MSI scenario.'
            $sample=Join-Path $base 'sample.msi'
            Require (((Get-Item -LiteralPath $sample).Attributes -band [IO.FileAttributes]::ReparsePoint) -eq 0) 'Unexpected MSI link.'
            $proof=Get-MsiRecord
            Require (!$proof.arp -and !$proof.registered -and !$proof.file -and !$proof.marker -and $proof.productState -eq -1) 'Existing machine install.'
            $null=Assert-LabFolder $base
            Write-LabEvent 'machine-msi-install' @{run=$id.run;product=$guid;sha256=(Get-FileHash -LiteralPath $sample).Hash}
            $argsForMsi='/i "'+$sample+'" /qn /norestart /L*v "'+$msiLog+'"'
            $p=Start-Process -FilePath 'C:\Windows\System32\msiexec.exe' -Verb RunAs -ArgumentList $argsForMsi -WorkingDirectory $base -WindowStyle Hidden -PassThru -Wait
        } else {
            $p=Start-Process -FilePath 'C:\Windows\System32\msiexec.exe' -ArgumentList '/i sample.msi /qn /norestart /L*v install-msi.log' -WorkingDirectory $base -WindowStyle Hidden -PassThru -Wait
        }
        if ($p.ExitCode -ne 0) {
            $snippet=Get-Content -LiteralPath $msiLog -Tail 8
            throw "MSI sample installation failed $($p.ExitCode) $snippet"
        }
        Add-OrdinaryResidual "AIC QA MSI $run"
        Result (Get-MsiRecord)
    }
    'query-msi' {Result (Get-MsiRecord)}
    'arm-msi' {
        Require ((Get-MsiRecord).matches) 'Not the test package.'
        $null=New-ItemProperty -LiteralPath $msiKey -Name Fail -PropertyType String -Value $run
        Result @{armed=$true}
    }
    'disarm-msi' {
        Require ((Get-MsiRecord).matches -and (Get-ItemPropertyValue $msiKey -Name Fail) -ceq $run) 'Unexpected marker.'
        Remove-ItemProperty -LiteralPath $msiKey -Name Fail
        Result @{armed=$false}
    }
    'msi-dialog' {
        $proc=Get-Process -Id $AppProcess -ErrorAction Stop
        Require ($proc.Path -ieq $app -and (Get-FileHash $app).Hash -ieq $job.exe) 'Unexpected initiating app.'
        Add-Type -Path "$PSScriptRoot\MsiPrompt.cs"
        $end=[DateTime]::UtcNow.AddSeconds(55)
        $proof = @()
        $seen = @{}
        $observed = 0
        $eligible = 0
        $button=if ($Answer -eq 'no') {7} else {6}
        while ([DateTime]::UtcNow -lt $end) {
            $children=@(Get-CimInstance Win32_Process -Filter "Name='msiexec.exe' AND ParentProcessId=$AppProcess")
            foreach ($child in $children) {
                $observed++
                if ($child.ExecutablePath -ine 'C:\Windows\System32\msiexec.exe' -or
                    $child.CommandLine -notmatch ('(?i)^"?C:\\Windows\\System32\\msiexec\.exe"?\s+/x\s+'+[regex]::Escape($guid)+'\s*$')) { continue }
                $eligible++
                if($eligible -eq 1) {
                    Write-LabEvent 'msi-process' @{sample=$guid;parent=$AppProcess;child=$child.ProcessId;answer=$Answer;path=$child.ExecutablePath}
                }
                $info=[GuestPrompt]::Inspect($child.ProcessId)
                if ($info -and $seen.Count -lt 6 -and !$seen.ContainsKey($info)) {
                    Write-LabEvent 'msi-os-window' @{info=$info.Substring(0,[Math]::Min(760,$info.Length));child=$child.ProcessId}
                    $seen[$info]=$true
                }
                $label=[GuestPrompt]::Respond($child.ProcessId,$button,"AICLab-$run")
                if (!$label) { continue }
                $proof += @{button=$button;prompt=$label;product=$guid}
                if ($Answer -ne 'fail' -or $button -eq 1) { Result $proof;exit 0 }
                $button=1
            }
            Start-Sleep -Milliseconds 180
        }
        throw "Could not verify the exact MSI prompt. Observations: $observed, matched: $eligible, confirmed: $($proof.Count). No other window can be clicked."
    }
    {$_ -in 'install-msix','upgrade-msix'} {
        $old = Get-MsixRecord
        $source=[IO.File]::ReadAllText("$stage\sample.json")|ConvertFrom-Json
        Require ($source.name -ceq $pkg -and $source.subject -ceq "CN=AICLab-$run") 'MSIX publisher mismatch.'
        if ($Action -eq 'install-msix') {
            Require (!$old.registered) 'MSIX exists.'
            $package="$stage\sample.msix";$digest=$source.hash
        } else {
            Require ($old.matches -and $old.version -eq '1.0.0.0') 'Wrong MSIX to upgrade.'
            $package="$stage\upgrade.msix";$digest=$source.upgrade
        }
        Require ((Get-FileHash -LiteralPath $package).Hash -ceq $digest) 'Guest MSIX changed.'
        $null=Assert-LabFolder $base
        Add-AppxPackage -Path $package -ErrorAction Stop
        if (!$old.registered) { Add-OrdinaryResidual "AIC QA MSIX $run" }
        $state=Get-MsixRecord
        Result $state
    }
    'hold-msix' {
        Require ($job.mode -eq 'msix-lock') 'Dedicated package-in-use test only.'
        $s = Get-MsixRecord
        Require ($s.matches -and $s.registered -and $s.version -ceq '1.0.0.0') 'Wrong package for lock test.'
        $owner = @(Get-AppxPackage -Name $pkg -PackageTypeFilter Main -ErrorAction Stop)
        Require ($owner.Count -eq 1 -and $owner[0].PackageFullName -ceq $s.fullName -and
            $owner[0].Publisher -ceq "CN=AICLab-$run" -and $s.fullName -cmatch ('^AICLab\.Msix\.'+$run+'_1\.0\.0\.0_x64__[a-z0-9]+$')) 'Unexpected MSIX identity.'
        $expected = Join-Path ($env:ProgramFiles+'\WindowsApps') $s.fullName
        Require ($owner[0].InstallLocation -ieq $expected) 'Unexpected package directory.'
        $packageDir=Join-Path ($env:LOCALAPPDATA+'\Packages') $s.family
        $data = Join-Path $packageDir 'LocalState'
        foreach ($d in $packageDir,$data) {
            if (Test-Path -LiteralPath $d) {
                Require (!((Get-Item -LiteralPath $d -Force).Attributes -band [IO.FileAttributes]::ReparsePoint)) 'Unexpected link.'
            }
        }
        $null=[IO.Directory]::CreateDirectory($data)
        $path = Join-Path $data ('fixture-'+$run+'.txt')
        $sample = [IO.File]::Open($path,'CreateNew','ReadWrite','None')
        $manifest = $null
        $exclusive = $job.PSObject.Properties.Name -contains 'exclusiveManifest' -and $job.exclusiveManifest -eq $true
        $share = if($exclusive) { [IO.FileShare]::None } else { [IO.FileShare]::Read }
        $since=[datetime]::Now
        try {
            $sample.Write([Text.Encoding]::ASCII.GetBytes($run),0,$run.Length)
            $sample.Flush()
            # No writes to WindowsApps. A read handle on this fixture alone
            # allows discovery but can prevent synchronous file removal.
            $manifest = [IO.File]::Open((Join-Path $expected 'AppxManifest.xml'),'Open','Read',$share)
            [IO.File]::WriteAllText("$base\msix-held",$s.fullName)
            $end=[DateTime]::UtcNow.AddSeconds(100)
            while (!(Test-Path -LiteralPath "$base\msix-free") -and [DateTime]::UtcNow -lt $end) {
                Start-Sleep -Milliseconds 100
            }
            $released = Test-Path -LiteralPath "$base\msix-free"
        } finally {
            if ($manifest) { $manifest.Dispose() }
            $sample.Dispose()
        }
        # Include only event IDs and status codes associated with this lab package.
        $events=@()
        try {
            $filter=@{LogName='Microsoft-Windows-AppXDeploymentServer/Operational';StartTime=$since;Level=1,2,3}
            foreach($event in Get-WinEvent -FilterHashtable $filter -MaxEvents 80 -ErrorAction Stop) {
                $message=$event.Message
                if ($message -notlike ('*'+$s.fullName+'*')) {continue}
                $codes=@([regex]::Matches($message,'(?i)\b0x[0-9a-f]{8}\b') | ForEach-Object Value | Select-Object -Unique)
                $events+=@{id=$event.Id;codes=$codes}
            }
        } catch { $events=@() }
        Result @{held=$true;released=$released;package=$s.fullName;exclusive=$exclusive;events=$events}
    }
    'free-msix' {
        Require ($job.mode -eq 'msix-lock' -and (Test-Path -LiteralPath "$base\msix-held")) 'Not in lock test.'
        [IO.File]::WriteAllText("$base\msix-free",$run)
        Result @{released=$true}
    }
    'query-msix' {Result (Get-MsixRecord)}
    {$_ -like 'storage-*'} {
        $tmp = [IO.Path]::GetFullPath($env:TEMP)
        Require ($job.mode -eq 'storage' -and $tmp -ieq "$env:LOCALAPPDATA\Temp" -and
            $Target -ceq [IO.Path]::GetFullPath($Target) -and
            $Target -cmatch ('^'+[regex]::Escape($tmp)+'\\aic-qa-[A-Za-z0-9]{6}\\ui-[A-Za-z0-9]{6}\\测试用户$')) 'Invalid test profile.'
        foreach($folderPath in @($Target,"$Target\Documents","$Target\.codex","$Target\.codex\sessions")){
            for($cur=[IO.DirectoryInfo]::new($folderPath);$null -ne $cur;$cur=$cur.Parent){
                Require ($cur.Exists -and !($cur.Attributes -band [IO.FileAttributes]::ReparsePoint)) 'Unexpected folder or link.'
            }
        }
        if ($Action -eq 'storage-sparse') {
            $file="$Target\.codex\sessions\insufficient.jsonl"
            $disk=[IO.DriveInfo]::new('C')
            Require ($disk.DriveFormat -eq 'NTFS' -and $disk.TotalSize -lt 81GB -and $disk.AvailableFreeSpace -gt 2GB) 'Unexpected test disk.'
            $stream=[IO.File]::Open($file,'CreateNew','Write','None')
            $stream.Dispose()
            $null=& "$env:WINDIR\System32\fsutil.exe" sparse setflag $file
            Require ($LASTEXITCODE -eq 0 -and ([IO.File]::GetAttributes($file) -band [IO.FileAttributes]::SparseFile)) 'Sparse flag was not set. Refusing to extend file.'
            $stream=[IO.File]::Open($file,'Open','Write','None')
            try { $stream.SetLength($disk.TotalSize + 65536) } finally { $stream.Dispose() }
            $sample=[IO.FileInfo]::new($file)
            Require (($sample.Attributes -band [IO.FileAttributes]::SparseFile) -and $sample.Length -gt $disk.AvailableFreeSpace) 'Not a sparse capacity test.'
            Result @{logical=$sample.Length;available=$disk.AvailableFreeSpace;sparse=$true}
        } elseif ($Action -eq 'storage-deny') {
            $dir="$Target\Documents\AI Cleaner Backups"
            Require (!(Test-Path -LiteralPath $dir)) 'Only a new backup directory is allowed.'
            $created=New-Item -ItemType Directory -Path $dir -ErrorAction Stop
            $acl=Get-Acl -LiteralPath $created.FullName
            $acl.AddAccessRule([Security.AccessControl.FileSystemAccessRule]::new([Security.Principal.WindowsIdentity]::GetCurrent().User,'CreateFiles,CreateDirectories','Deny'))
            Set-Acl -LiteralPath $created.FullName -AclObject $acl
            Result @{guestOnly=$true}
        } else {
            $targetPath="$Target\Documents\external"
            # Avoid parsing localized subst.exe output. On removal Windows itself
            # must match the complete test path, including the Chinese profile.
            Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class TestVolume {
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    private static extern bool DefineDosDevice(uint flags,string name,string path);
    public static bool Connect(string path) { return DefineDosDevice(0, "Q:", path); }
    public static bool Release(string path) {
        const uint RemoveDefinition=2, ExactMatchOnRemove=4;
        return DefineDosDevice(RemoveDefinition | ExactMatchOnRemove, "Q:", path);
    }
}
"@
            $marker=Join-Path $targetPath 'aic-test-id.txt'
            if ($Action -eq 'storage-map') {
                Require (!([IO.Directory]::GetLogicalDrives() -contains 'Q:\') -and !(Test-Path -LiteralPath $targetPath)) 'Test letter is not available.'
                $null=New-Item -ItemType Directory -Path $targetPath
                [IO.File]::WriteAllText($marker,$run)
                Require ([TestVolume]::Connect($targetPath) -and [IO.File]::ReadAllText('Q:\aic-test-id.txt') -ceq $run) 'Test alias failed.'
                Result @{connected=$true}
            } else {
                Require ([IO.File]::ReadAllText($marker) -ceq $run -and [IO.File]::ReadAllText('Q:\aic-test-id.txt') -ceq $run) 'Test alias changed.'
                Require ([TestVolume]::Release($targetPath) -and ![IO.Directory]::Exists('Q:\')) 'Only the exact test alias can be released.'
                Result @{connected=$false}
            }
        }
    }
    'check-folder' {
        $real=[IO.Path]::GetFullPath($Target)
        Require ($real -ieq $Target -and $real.StartsWith(($env:TEMP+'\aic-qa-'),[StringComparison]::OrdinalIgnoreCase) -and
            $real.EndsWith('\测试用户\Documents\AI Cleaner Backups')) 'Only the synthetic backup folder can be checked.'
        $shell=New-Object -ComObject Shell.Application
        $limit=[DateTime]::UtcNow.AddSeconds(20)
        do {
            foreach ($window in $shell.Windows()) {
                try {
                    if ($window.FullName -ieq 'C:\Windows\explorer.exe' -and $window.Document.Folder.Self.Path -ieq $real) {
                        Result @{opened=$true;folder=[IO.Path]::GetFileName($real)}
                        exit 0
                    }
                } catch { continue }
            }
            Start-Sleep -Milliseconds 250
        } while ([DateTime]::UtcNow -lt $limit)
        throw 'Explorer did not show the expected backup folder.'
    }
    'inspect-zip' {
        $real=[IO.Path]::GetFullPath($Target)
        Require ($real -ieq $Target -and $real.StartsWith(($env:TEMP+'\aic-qa-'),[StringComparison]::OrdinalIgnoreCase) -and $real.EndsWith('.zip')) 'Only generated archives are eligible.'
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $zip = [IO.Compression.ZipFile]::OpenRead($real)
        $hash=[Security.Cryptography.SHA256]::Create()
        try {
            $items=@(foreach ($obj in $zip.Entries) {
                $stream=$obj.Open()
                try {
                    [ordered]@{entry=$obj.FullName;bytes=$obj.Length;hash=[BitConverter]::ToString($hash.ComputeHash($stream)).Replace('-','').ToLowerInvariant()}
                } finally { $stream.Dispose() }
            })
            Result $items
        } finally { $zip.Dispose();$hash.Dispose() }
    }
    'lock' {
        $real=[IO.Path]::GetFullPath($Target)
        Require ($real -ieq $Target -and $real.StartsWith(($env:TEMP+'\aic-qa-'),[StringComparison]::OrdinalIgnoreCase) -and $real.EndsWith('\.codex\config.toml')) 'Only the synthetic configuration can be locked.'
        $handle = [IO.File]::Open($real,'Open','Read','None')
        try {
            [IO.File]::WriteAllText("$base\locked",$run)
            $end=[DateTime]::UtcNow.AddSeconds(50)
            while (!(Test-Path -LiteralPath "$base\release") -and [DateTime]::UtcNow -lt $end) { Start-Sleep -Milliseconds 80 }
        } finally {$handle.Dispose()}
        Result @{released=$true}
    }
    'unblock' { [IO.File]::WriteAllText("$base\release",$run); Result @{released=$true} }
}
