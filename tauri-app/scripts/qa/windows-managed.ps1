# Run in a fresh PowerShell process. The selected manager is installed already.
# Use only a disposable local fixture, an isolated profile and offline mode.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Cli,
    [Parameter(Mandatory)][ValidateSet('npm','pnpm','yarn','bun')][string]$Manager,
    [Parameter(Mandatory)][string]$ToolRoot,
    [Parameter(Mandatory)][string]$Scratch,
    [string]$Node = (Join-Path $env:ProgramFiles 'nodejs/node.exe')
)
$ErrorActionPreference='Stop'
if ($MyInvocation.InvocationName -eq '.') { throw 'Do not dot-source this fixture' }
$exe=(Get-Item -LiteralPath $Cli).FullName
$bin=(Get-Item -LiteralPath $ToolRoot).FullName
$parent=(Get-Item -LiteralPath $Scratch).FullName
$work=(New-Item -ItemType Directory -Path (Join-Path $parent ('qa-'+[guid]::NewGuid().ToString('N').Substring(0,10)))).FullName
if (-not $work.StartsWith($parent+'\',[StringComparison]::OrdinalIgnoreCase)) { throw 'Outside scratch folder' }
$env:HOME=$work
$env:USERPROFILE=$work
$env:LOCALAPPDATA=Join-Path $work 'AppData\Local'
$env:APPDATA=Join-Path $work 'AppData\Roaming'
$env:NPM_CONFIG_USERCONFIG=Join-Path $work 'test.npmrc'
$env:NPM_CONFIG_GLOBALCONFIG=Join-Path $work 'test-global.npmrc'
$env:NPM_CONFIG_PREFIX=Join-Path $work 'prefix'
$env:NPM_CONFIG_CACHE=Join-Path $work 'npm-cache'
$env:NVM_SYMLINK=Join-Path $work 'node'
$env:PNPM_HOME=Join-Path $work 'pnpm'
$env:PNPM_CONFIG_GLOBAL_DIR=Join-Path $env:PNPM_HOME 'global'
$env:PNPM_CONFIG_STORE_DIR=Join-Path $work 'pnpm-store'
$env:PNPM_CONFIG_OFFLINE='true'
$env:PNPM_CONFIG_IGNORE_SCRIPTS='true'
$env:PNPM_CONFIG_MANAGE_PACKAGE_MANAGER_VERSIONS='false'
$env:BUN_INSTALL=Join-Path $work 'bun'
$env:BUN_INSTALL_GLOBAL_DIR=Join-Path $work 'bun\global'
$env:BUN_INSTALL_GLOBAL_BIN_DIR=Join-Path $work 'bun\bin'
$env:BUN_DISABLE_TELEMETRY='1'
$env:YARN_GLOBAL_FOLDER=Join-Path $work 'yarn\global'
$env:YARN_PREFIX=Join-Path $work 'yarn'
$env:YARN_CACHE_FOLDER=Join-Path $work 'yarn\cache'
$env:YARN_OFFLINE='true'
$env:YARN_IGNORE_SCRIPTS='true'
$env:NPM_CONFIG_OFFLINE='true'
$env:NPM_CONFIG_REGISTRY='http://127.0.0.1:1'
$env:HTTPS_PROXY=$env:NPM_CONFIG_REGISTRY
$env:HTTP_PROXY=$env:HTTPS_PROXY
$env:CI='true'
$env:NO_UPDATE_NOTIFIER='1'
$env:NODE_OPTIONS=$null
$env:NODE_PATH=$null
$env:TEMP=$work
$env:TMP=$work
$env:PATH="$env:NVM_SYMLINK;$env:BUN_INSTALL_GLOBAL_BIN_DIR;$env:PNPM_HOME\bin;$env:PNPM_HOME;$env:YARN_PREFIX\bin;$env:NPM_CONFIG_PREFIX;$env:SystemRoot\System32;$env:SystemRoot"
Set-Location -LiteralPath $work
$source=Join-Path $work 'source'
$marker=Join-Path $work '.claude\projects\sample\keep.jsonl'
$profile=Join-Path $work '.claude.json'
foreach ($dir in @($source,(Split-Path $marker -Parent),"$env:PNPM_HOME\bin","$env:NVM_SYMLINK\node_modules",$env:BUN_INSTALL_GLOBAL_BIN_DIR)) {
    [void](New-Item -ItemType Directory -Force -Path $dir)
}
[IO.File]::WriteAllText($marker,'preserve this conversation')
[IO.File]::WriteAllText($profile,'shared data')
[IO.File]::WriteAllText("$source\package.json",'{"name":"@anthropic-ai/claude-code","version":"0.0.0-local-test","bin":{"claude":"placeholder.js"}}')
[IO.File]::WriteAllText("$source\placeholder.js",'// inert fixture, never launched')
$dep="file:"+$source.Replace('\','/')
if ($Manager -ne 'bun') {
    $managerPackage=Get-Content -Raw -Encoding UTF8 -LiteralPath "$bin\package.json" | ConvertFrom-Json
    if ($managerPackage.name -ne $Manager) { throw "Unexpected tool root for $Manager" }
    $root=Join-Path $env:NVM_SYMLINK "node_modules\$Manager"
    Copy-Item -LiteralPath $bin -Destination $root -Recurse
    $nodeExe=Join-Path $env:NVM_SYMLINK 'node.exe'
    Copy-Item -LiteralPath $Node -Destination $nodeExe
    $provider=Join-Path $root $managerPackage.bin.$Manager
}
switch ($Manager) {
    'npm' {
        $store=Join-Path $env:NPM_CONFIG_PREFIX 'node_modules'
        $shim=Join-Path $env:NPM_CONFIG_PREFIX 'claude.cmd'
        & $nodeExe $provider install --global --prefix $env:NPM_CONFIG_PREFIX --offline --ignore-scripts --no-audit --no-fund --install-links $dep
    }
    'pnpm' {
        $store=& $nodeExe $provider root -g
        $shim=Join-Path (& $nodeExe $provider bin -g) 'claude.cmd'
        if (-not $store.StartsWith($env:PNPM_HOME+'\') -or -not $shim.StartsWith($work+'\')) {throw 'Unverified pnpm root'}
        & $nodeExe $provider add --global --offline --ignore-scripts $dep
    }
    'yarn' {
        $dir=& $nodeExe $provider global dir --offline
        if ($dir -ne $env:YARN_GLOBAL_FOLDER) { throw 'Unverified Yarn directory' }
        $store=Join-Path $dir 'node_modules'
        $shim=Join-Path $env:YARN_PREFIX 'bin\claude.cmd'
        & $nodeExe $provider global add --offline --non-interactive --ignore-scripts $dep
    }
    'bun' {
        $provider=Join-Path $env:BUN_INSTALL_GLOBAL_BIN_DIR 'bun.exe'
        Copy-Item -LiteralPath (Join-Path $bin 'bin\bun.exe') -Destination $provider
        $store=Join-Path $env:BUN_INSTALL_GLOBAL_DIR 'node_modules'
        $shim=Join-Path $env:BUN_INSTALL_GLOBAL_BIN_DIR 'claude.exe'
        if ((& $provider pm -g bin) -ne $env:BUN_INSTALL_GLOBAL_BIN_DIR) { throw 'Unverified Bun bin' }
        & $provider add -g --offline --ignore-scripts $dep
    }
}
if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath $shim)) { throw "Missing $Manager fixture shim" }
$rows=(& $exe list-apps --json | Out-String | ConvertFrom-Json).apps
$matchesInTest=@($rows | Where-Object {
    $_.id.StartsWith("$Manager|") -and $_.name -eq '@anthropic-ai/claude-code' -and $_.version -eq '0.0.0-local-test' -and
    $_.location.StartsWith($store+'\',[StringComparison]::OrdinalIgnoreCase)
})
if ($matchesInTest.Count -ne 1) {throw "Expected one isolated $Manager row, got $($matchesInTest.Count)"}
$app=$matchesInTest[0]
if (!$app.canUninstall -or ![IO.Path]::GetFullPath($app.location).StartsWith($work+'\')){throw 'Out of scope or read-only'}
$plan=(& $exe uninstall-and-clean $app.id --dry-run --json | Out-String | ConvertFrom-Json).reports[0]
if (!$plan.canUninstall -or !$plan.dryRun -or !$plan.planToken -or $plan.appId -ne $app.id) {throw 'Preview mismatch'}
$removed=(& $exe uninstall-and-clean $app.id --confirm --plan-token $plan.planToken --json | Out-String | ConvertFrom-Json)
if ($LASTEXITCODE -ne 0 -or !$removed.ok -or (Test-Path -LiteralPath $shim) -or (Test-Path -LiteralPath "$($app.location)\package.json")){throw "Incomplete $Manager removal"}
if ([IO.File]::ReadAllText($marker) -ne 'preserve this conversation' -or [IO.File]::ReadAllText($profile) -ne 'shared data' -or !(Test-Path -LiteralPath "$source\package.json")){throw 'User or source files were not preserved'}
Write-Output "PASS $Manager offline fixture, one verified installation, scoped removal, original project and profile intact"
