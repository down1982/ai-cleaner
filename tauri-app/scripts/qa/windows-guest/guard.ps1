# Guest-only deployment and uninstall tests. Never infer isolation from an env variable.
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
function Assert-LabMachine {
    param([switch]$Provision)
    if ([Environment]::MachineName -notmatch '^AIC-QA-[a-f0-9]{8}$' -or
        [Environment]::SystemDirectory -ine 'C:\Windows\System32') {
        throw 'Not the disposable Windows VM. No action taken.'
    }
    $marker = 'C:\Windows\AIC-Lab\identity.json'
    if (!(Test-Path -LiteralPath $marker -PathType Leaf)) { throw 'Missing installed VM identity.' }
    $id = [IO.File]::ReadAllText($marker) | ConvertFrom-Json
    if ($id.run -cnotmatch '^[a-f0-9]{12}$' -or $id.name -cne ('AIC-QA-'+$id.run.Substring(0,8)) -or
        $id.name -ine [Environment]::MachineName -or $id.account -cne '验收用户') {
        throw 'Mismatched lab identity.'
    }
    $computer = Get-CimInstance -ClassName Win32_ComputerSystem
    $product = Get-CimInstance -ClassName Win32_ComputerSystemProduct
    $disks = @(Get-CimInstance -ClassName Win32_DiskDrive)
    if ($computer.Manufacturer -ine 'VMware, Inc.' -or $computer.Model -notin 'VMware Virtual Platform','VMware20,1' -or
        $product.UUID -notin $id.uuids -or $disks.Count -ne 1 -or $disks[0].Model -notmatch 'VMware' -or
        $disks[0].Size -lt 79GB -or $disks[0].Size -gt 81GB -or
        @(Get-CimInstance -ClassName Win32_NetworkAdapterConfiguration -Filter 'IPEnabled=True').Count -or
        @(Get-CimInstance -ClassName Win32_LogicalDisk -Filter 'DriveType=4').Count -or
        @(Get-CimInstance -ClassName Win32_NetworkAdapter -Filter 'PhysicalAdapter=True').Count) {
        throw 'Expected the designated isolated VMware machine, one virtual disk and no NICs.'
    }
    $who = [Security.Principal.WindowsIdentity]::GetCurrent()
    if ($Provision) {
        if (!$who.IsSystem -and !([Security.Principal.WindowsPrincipal]::new($who)).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
            throw 'Provisioning is allowed only during guest setup.'
        }
    } elseif ($who.IsSystem -or $who.Name -ine ($id.name+'\'+$id.account) -or
        $who.Groups.Value -contains 'S-1-5-32-544' -or
        [Environment]::GetFolderPath('UserProfile') -ine ('C:\Users\'+$id.account) -or
        $env:USERPROFILE -ine ('C:\Users\'+$id.account) -or
        $env:LOCALAPPDATA -ine ($env:USERPROFILE+'\AppData\Local')) {
        throw 'Use only the isolated, non-administrator QA user.'
    }
    $id
}

function Assert-LabFolder([string]$Path) {
    $id = Assert-LabMachine
    $allowed = Join-Path $env:LOCALAPPDATA ('AIC-Lab-'+$id.run)
    if ($Path -ine $allowed -or [IO.Path]::GetFullPath($Path) -ine $allowed) { throw 'Unexpected lab folder.' }
    for ($dir = [IO.DirectoryInfo]::new($allowed); $null -ne $dir; $dir = $dir.Parent) {
        if ($dir.Exists -and ($dir.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Links are not allowed.' }
    }
    $id
}

# The host records this virtual serial port to a new file, with no shared filesystem.
function Write-LabEvent([string]$Name, $Detail) {
    $line = [ordered]@{utc=[DateTime]::UtcNow.ToString('o');event=$Name;detail=$Detail} | ConvertTo-Json -Compress -Depth 10
    $packet = [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($line))
    $port = [IO.Ports.SerialPort]::new('COM1',115200,[IO.Ports.Parity]::None,8,[IO.Ports.StopBits]::One)
    $port.WriteTimeout=20000
    try {
        $port.Open()
        $port.WriteLine('AIC|'+$packet)
        $port.BaseStream.Flush()
        while ($port.BytesToWrite -gt 0) {Start-Sleep -Milliseconds 15}
        Start-Sleep -Milliseconds 30
    } finally { $port.Dispose() }
}
