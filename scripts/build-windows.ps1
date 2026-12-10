# Run on Windows x64 with Rust, MSVC Build Tools and Python 3.12 installed.
[CmdletBinding()]
param([switch]$Installer, [switch]$SecurityCheck)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$Root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Set-Location $Root
function Invoke-Checked([string]$Exe, [string[]]$Arguments) {
    & $Exe @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Exe failed ($LASTEXITCODE)" }
}
$Build = Join-Path $Root 'build'
$Venv = Join-Path $Build 'venv'
$Python = Join-Path $Venv 'Scripts\python.exe'
if (!(Test-Path $Python)) { Invoke-Checked 'py' @('-3.12','-m','venv',$Venv) }
Invoke-Checked $Python @('-m','pip','install','--upgrade','pip')
Invoke-Checked $Python @('-m','pip','install','-r','packaging/requirements.txt')
Invoke-Checked $Python @('-m','pip','check')
Invoke-Checked $Python @('tests/test_table_converter.py')
# Refresh known vulnerable/yanked entries in the legacy lockfile before auditing.
Invoke-Checked $Python @('scripts/resolve-rust-lock.py')
# Audit and compile precisely the resulting resolution.
Invoke-Checked 'cargo' @('fetch','--target','x86_64-pc-windows-msvc')
if ($SecurityCheck) {
    $SecurityVenv = Join-Path $Build 'security-venv'
    $AuditPython = Join-Path $SecurityVenv 'Scripts\python.exe'
    if (!(Test-Path $AuditPython)) { Invoke-Checked 'py' @('-3.12','-m','venv',$SecurityVenv) }
    Invoke-Checked $AuditPython @('-m','pip','install','-r','packaging/security-requirements.txt')
    $SitePackages = & $Python -c "import sysconfig; print(sysconfig.get_path('purelib'))"
    if ($LASTEXITCODE -ne 0) { throw 'Cannot locate bundled Python dependencies.' }
    Invoke-Checked $AuditPython @('-m','pip_audit','--strict','--path',$SitePackages)
    Invoke-Checked 'cargo' @('audit','--file','Cargo.lock')
}
$WorkerDist = Join-Path $Build 'worker-dist'
Invoke-Checked $Python @('-m','PyInstaller','--noconfirm','--clean','--onedir','--console','--name','markitdown-worker','--distpath',$WorkerDist,'--workpath',(Join-Path $Build 'worker-work'),'--specpath',$Build,'--collect-all','markitdown','--collect-all','pdfminer','--collect-all','mammoth','--collect-all','markdownify','--collect-all','magika','--collect-binaries','onnxruntime','--recursive-copy-metadata','markitdown','src/worker.py')
$Worker = Join-Path $WorkerDist 'markitdown-worker\markitdown-worker.exe'
Invoke-Checked $Python @('tests/smoke_worker.py',$Worker)
Invoke-Checked 'cargo' @('test','--release','--locked')
Invoke-Checked 'cargo' @('build','--release','--locked')
$Dist = Join-Path $Root 'dist'
$Stage = Join-Path $Dist 'MarkItDown'
if (Test-Path $Stage) { Remove-Item $Stage -Recurse -Force }
New-Item -ItemType Directory -Path (Join-Path $Stage 'runtime') -Force | Out-Null
Copy-Item 'target/release/markitdown-gpui.exe' (Join-Path $Stage 'MarkItDown.exe')
Copy-Item (Join-Path $WorkerDist 'markitdown-worker') (Join-Path $Stage 'runtime/converter') -Recurse
Copy-Item 'LICENSE' $Stage
Copy-Item 'packaging/PORTABLE.txt' $Stage
# Verify the staged sidecar, not just the build output.
Invoke-Checked $Python @('tests/smoke_worker.py',(Join-Path $Stage 'runtime/converter/markitdown-worker.exe'))
$Zip = Join-Path $Dist 'MarkItDown-Portable-x64.zip'
# Use Python ZIP (supports ZIP64 for a large bundled worker).
Invoke-Checked $Python @('-m','zipfile','-c',$Zip,$Stage)
if ($Installer) {
    $Iscc = Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'
    if (!(Test-Path $Iscc)) { throw 'Install Inno Setup 6 on the build machine.' }
    Invoke-Checked $Iscc @('packaging/installer.iss')
}
Write-Host "Release output: $Dist"
