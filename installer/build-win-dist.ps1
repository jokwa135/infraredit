param(
    [string]$Version
)

$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
if (-not $Version) {
    $Version = (Select-String -Path (Join-Path $Root 'src-tauri\Cargo.toml') -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
}

$Exe = Join-Path $Root 'src-tauri\target\release\infraredit.exe'
if (-not (Test-Path $Exe)) {
    throw "Release binary not found at $Exe. Run 'npm run build' and 'cargo build --release --features custom-protocol' first."
}

$Dist = Join-Path $Root 'dist'
New-Item -ItemType Directory -Force -Path $Dist | Out-Null

$StageBase = if (Test-Path 'D:\AI\Temp\tmp') { 'D:\AI\Temp\tmp' } else { $env:TEMP }
$Stage = Join-Path $StageBase ("infraredit-stage-" + [Guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory -Force -Path $Stage | Out-Null

Copy-Item -Force $Exe (Join-Path $Stage 'infraredit.exe')
Copy-Item -Force (Join-Path $Root 'README.md') (Join-Path $Stage 'README.md')
Copy-Item -Force (Join-Path $Root 'LICENSE') (Join-Path $Stage 'LICENSE')
Copy-Item -Force (Join-Path $Root 'THIRD_PARTY_NOTICES.md') (Join-Path $Stage 'THIRD_PARTY_NOTICES.md')

$ZipPath = Join-Path $Dist "infraredit-$Version-win-x64.zip"
Compress-Archive -Path "$Stage\*" -DestinationPath $ZipPath -CompressionLevel Optimal -Force

$ZipHash = (Get-FileHash -Algorithm SHA256 $ZipPath).Hash.ToLower()
$HashLines = @("$ZipHash  infraredit-$Version-win-x64.zip")

$IsccPath = $null
if (Test-Path 'D:\AI\Tools\InnoSetup6\ISCC.exe') {
    $IsccPath = 'D:\AI\Tools\InnoSetup6\ISCC.exe'
} else {
    $cmd = Get-Command iscc -ErrorAction SilentlyContinue
    if ($cmd) { $IsccPath = $cmd.Source }
}

if ($IsccPath) {
    & $IsccPath "-DMyAppVersion=$Version" (Join-Path $Root 'installer\windows\infraredit.iss')
    if ($LASTEXITCODE -ne 0) { throw "ISCC failed with exit code $LASTEXITCODE" }
    $SetupExe = Join-Path $Dist "INFRAREDit-Setup-$Version-x64.exe"
    if (Test-Path $SetupExe) {
        $ExeHash = (Get-FileHash -Algorithm SHA256 $SetupExe).Hash.ToLower()
        $HashLines += "$ExeHash  INFRAREDit-Setup-$Version-x64.exe"
    }
} else {
    Write-Warning "ISCC.exe not found; skipped Inno Setup installer."
}

$SumsPath = Join-Path $Dist 'SHA256SUMS.txt'
$HashLines | Set-Content -Encoding utf8 $SumsPath

Write-Output "VERSION=$Version"
Write-Output "ZIP=$ZipPath"
Write-Output "SUMS=$SumsPath"
Get-Content $SumsPath
