param(
    [string]$Message = "",
    [ValidateSet("patch", "minor", "major", "none")]
    [string]$Bump = "patch"
)

$ErrorActionPreference = "Stop"
$ProjectRoot = Split-Path -Parent $PSScriptRoot
Set-Location $ProjectRoot

if (-not (Get-Command git -ErrorAction SilentlyContinue)) {
    throw "git is not installed or not in PATH."
}

# 1. Read current version from package.json
$pkgPath = Join-Path $ProjectRoot "package.json"
$pkgRaw = Get-Content $pkgPath -Raw
$pkgObj = $pkgRaw | ConvertFrom-Json
$oldVersion = [string]$pkgObj.version

if ($Bump -ne "none") {
    $parts = $oldVersion.Split('.') | ForEach-Object { [int]$_ }
    while ($parts.Count -lt 3) { $parts += 0 }
    switch ($Bump) {
        "major" { $parts[0]++; $parts[1] = 0; $parts[2] = 0 }
        "minor" { $parts[1]++; $parts[2] = 0 }
        "patch" { $parts[2]++ }
    }
    $newVersion = "$($parts[0]).$($parts[1]).$($parts[2])"
} else {
    $newVersion = $oldVersion
}

Write-Host "Version: $oldVersion -> $newVersion" -ForegroundColor Cyan

# 2. Sync version across package.json, Cargo.toml, tauri.conf.json, installer.iss
if ($newVersion -ne $oldVersion) {
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)

    $pkgUpdated = [regex]::Replace($pkgRaw, '("version"\s*:\s*")[^"]+(")', "`${1}$newVersion`${2}", 1)
    [System.IO.File]::WriteAllText($pkgPath, $pkgUpdated, $utf8NoBom)

    $cargoPath = Join-Path $ProjectRoot "src-tauri\Cargo.toml"
    $cargoRaw = Get-Content $cargoPath -Raw
    $cargoUpdated = [regex]::Replace($cargoRaw, '(?m)^version\s*=\s*"[^"]+"', "version = `"$newVersion`"", 1)
    [System.IO.File]::WriteAllText($cargoPath, $cargoUpdated, $utf8NoBom)

    $tauriConfPath = Join-Path $ProjectRoot "src-tauri\tauri.conf.json"
    $tauriRaw = Get-Content $tauriConfPath -Raw
    $tauriUpdated = [regex]::Replace($tauriRaw, '("version"\s*:\s*")[^"]+(")', "`${1}$newVersion`${2}", 1)
    [System.IO.File]::WriteAllText($tauriConfPath, $tauriUpdated, $utf8NoBom)

    $issPath = Join-Path $ProjectRoot "installer\clipboard-for-windows.iss"
    if (Test-Path $issPath) {
        $issRaw = Get-Content $issPath -Raw
        $issUpdated = [regex]::Replace($issRaw, '(#define\s+MyAppVersion\s+")[^"]+(")', "`${1}$newVersion`${2}", 1)
        [System.IO.File]::WriteAllText($issPath, $issUpdated, $utf8NoBom)
    }
}

# 3. Regenerate CODE.TXT
$exportScript = Join-Path $ProjectRoot "scripts\export_code_txt.ps1"
if (Test-Path $exportScript) {
    & $exportScript
}

# 4. Commit everything cleanly
$commitMsg = if ([string]::IsNullOrWhiteSpace($Message)) {
    "Release v$newVersion"
} else {
    "v${newVersion}: $Message"
}

git add -A
$status = git status --porcelain
if ($status) {
    git commit -m $commitMsg
} else {
    Write-Host "No file changes to commit." -ForegroundColor Yellow
}

# 5. Push code + tag to GitHub (triggers .github/workflows/release.yml to build & publish release!)
$tag = "v$newVersion"
$existingTag = git tag -l $tag
if (-not $existingTag) {
    git tag -a $tag -m $commitMsg
}

$branch = (git rev-parse --abbrev-ref HEAD).Trim()
Write-Host "Pushing branch '$branch' and tag '$tag' to origin..." -ForegroundColor Green
git push origin $branch
git push origin $tag

Write-Host ""
Write-Host "Done! Code pushed to GitHub and release '$tag' is being built & published automatically by GitHub Actions." -ForegroundColor Green
Write-Host "Check progress: https://github.com/IamSRC12/clipboard-for-windows/actions" -ForegroundColor Cyan
