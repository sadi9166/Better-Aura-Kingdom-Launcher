param(
    [switch]$Online
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    $tracked = git ls-files
    $forbidden = $tracked | Where-Object {
        $_ -match '(^|/)Account.*\.ini$' -or
        $_ -match '(^|/)accounts/' -or
        $_ -match '^samples/' -or
        $_ -match '^Assets/' -or
        $_ -match '\.csv$' -or
        $_ -match '(^|/)(config-dump\.txt|UpgradeErrorReport\.txt)$'
    }
    if ($forbidden) {
        Write-Error ("Forbidden/sensitive files are tracked in git:`n" + ($forbidden -join "`n"))
        exit 1
    }

    $cargoArgs = @("build", "--release")
    if (-not $Online) { $cargoArgs += "--offline" }
    & cargo @cargoArgs
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    $dist = Join-Path $root "dist"
    New-Item -ItemType Directory -Force $dist | Out-Null
    $sums = @(
        "# gui=akos-launcher.exe"
        "# cli=akos.exe"
    )
    foreach ($name in @("akos-launcher.exe", "akos.exe")) {
        $src = Join-Path $root "target\release\$name"
        $dst = Join-Path $dist $name
        Copy-Item $src $dst -Force
        $sizeMb = [Math]::Round((Get-Item $dst).Length / 1MB, 2)
        $hash = (Get-FileHash $dst -Algorithm SHA256).Hash
        $sums += "$hash  $name"
        Write-Host "$name  ${sizeMb} MB  SHA256=$hash"
    }
    $sumsPath = Join-Path $dist "SHA256SUMS.txt"
    [System.IO.File]::WriteAllLines($sumsPath, $sums, [System.Text.Encoding]::ASCII)
    $stray = Get-ChildItem $dist -Recurse -Force -ErrorAction SilentlyContinue | Where-Object {
        $_.Name -match '^Account.*\.ini$' -or $_.Name -eq 'accounts'
    }
    if ($stray) {
        Write-Error ("Forbidden account data found in dist/:`n" + ($stray.FullName -join "`n"))
        exit 1
    }
    Write-Host "Packaged cleanly into $dist"
} finally {
    Pop-Location
}
