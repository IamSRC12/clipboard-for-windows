$ErrorActionPreference = "Stop"

$ProjectRoot = Split-Path -Parent $PSScriptRoot
$OutputPath = Join-Path $ProjectRoot "CODE.TXT"

$ExcludedDirs = @(
    "node_modules",
    "target",
    "dist",
    "data",
    ".git",
    "gen",
    "icons"
)

$BinaryExtensions = @(
    ".png", ".jpg", ".jpeg", ".gif", ".ico", ".bmp", ".webp",
    ".svgz", ".exe", ".dll", ".lib", ".pdb", ".rlib", ".so",
    ".dylib", ".db", ".db-wal", ".db-shm", ".sqlite", ".woff",
    ".woff2", ".ttf", ".otf", ".zip", ".7z", ".lock"
)

function Test-ExcludedPath([string]$FullPath) {
    $Rel = $FullPath.Substring($ProjectRoot.Length).TrimStart('\', '/')
    $Segments = $Rel -split '[\\/]'
    foreach ($Seg in $Segments) {
        if ($ExcludedDirs -contains $Seg) {
            return $true
        }
    }
    $FileName = [System.IO.Path]::GetFileName($FullPath)
    if ($FileName -ieq "CODE.TXT" -or $FileName -ieq "package-lock.json" -or $FileName -ieq "Cargo.lock") {
        return $true
    }
    $Ext = [System.IO.Path]::GetExtension($FullPath).ToLowerInvariant()
    if ($BinaryExtensions -contains $Ext) {
        return $true
    }
    return $false
}

$Collected = New-Object System.Collections.Generic.List[System.IO.FileInfo]

$RootPatterns = @(
    "package.json",
    "index.html",
    "vite.config.ts",
    "tsconfig*.json",
    "tailwind.config.js",
    "postcss.config.js",
    "*.BAT",
    "*.bat"
)

foreach ($Pattern in $RootPatterns) {
    Get-ChildItem -Path $ProjectRoot -Filter $Pattern -File -ErrorAction SilentlyContinue | ForEach-Object {
        if (-not (Test-ExcludedPath $_.FullName)) {
            $Collected.Add($_)
        }
    }
}

$ExplicitFiles = @(
    (Join-Path $ProjectRoot "src-tauri\Cargo.toml"),
    (Join-Path $ProjectRoot "src-tauri\build.rs"),
    (Join-Path $ProjectRoot "src-tauri\tauri.conf.json"),
    (Join-Path $ProjectRoot "src-tauri\capabilities\default.json")
)

foreach ($Path in $ExplicitFiles) {
    if (Test-Path -LiteralPath $Path -PathType Leaf) {
        $Info = Get-Item -LiteralPath $Path
        if (-not (Test-ExcludedPath $Info.FullName)) {
            $Collected.Add($Info)
        }
    }
}

$RecursiveDirs = @(
    (Join-Path $ProjectRoot "src"),
    (Join-Path $ProjectRoot "src-tauri\src"),
    (Join-Path $ProjectRoot "scripts")
)

foreach ($Dir in $RecursiveDirs) {
    if (Test-Path -LiteralPath $Dir -PathType Container) {
        Get-ChildItem -Path $Dir -File -Recurse -ErrorAction SilentlyContinue | ForEach-Object {
            if (-not (Test-ExcludedPath $_.FullName)) {
                $Collected.Add($_)
            }
        }
    }
}

$UniqueFiles = $Collected |
    Sort-Object { $_.FullName.ToLowerInvariant() } -Unique

$Sb = New-Object System.Text.StringBuilder
$TotalLines = 0
$GeneratedAt = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")

[void]$Sb.AppendLine("================================================================================")
[void]$Sb.AppendLine("CLIPBOARD FOR WINDOWS - COMPLETE SOURCE EXPORT (CODE.TXT)")
[void]$Sb.AppendLine("Generated (UTC): $GeneratedAt")
[void]$Sb.AppendLine("Files Exported:  $($UniqueFiles.Count)")
[void]$Sb.AppendLine("================================================================================")
[void]$Sb.AppendLine("")

foreach ($File in $UniqueFiles) {
    $RelPath = $File.FullName.Substring($ProjectRoot.Length).TrimStart('\', '/') -replace '\\', '/'
    $Content = [System.IO.File]::ReadAllText($File.FullName, [System.Text.Encoding]::UTF8)
    $LineCount = if ($Content.Length -eq 0) { 0 } else { ($Content -split "`r?`n").Count }
    $TotalLines += $LineCount

    [void]$Sb.AppendLine("--------------------------------------------------------------------------------")
    [void]$Sb.AppendLine("FILE: $RelPath ($LineCount lines)")
    [void]$Sb.AppendLine("--------------------------------------------------------------------------------")
    [void]$Sb.Append($Content)
    if (-not $Content.EndsWith("`n")) {
        [void]$Sb.AppendLine("")
    }
    [void]$Sb.AppendLine("")
}

[void]$Sb.AppendLine("================================================================================")
[void]$Sb.AppendLine("TOTAL FILES: $($UniqueFiles.Count) | TOTAL LINES: $TotalLines")
[void]$Sb.AppendLine("================================================================================")

$Utf8NoBom = New-Object System.Text.UTF8Encoding($false)
[System.IO.File]::WriteAllText($OutputPath, $Sb.ToString(), $Utf8NoBom)

Write-Host "Exported $($UniqueFiles.Count) files ($TotalLines lines) to $OutputPath"
