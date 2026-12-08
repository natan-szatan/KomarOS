param(
    [string]$BinDir = "E:\teps\target\release",
    [string]$Icon = "E:\teps\assets\branding\icons\app\komaros.ico",
    [string]$Rcedit = "E:\tools\rcedit.exe",
    [string]$Version = "0.1.0"
)

$ErrorActionPreference = "Stop"
if (-not (Test-Path $Icon)) { throw "icon not found: $Icon" }
if (-not (Test-Path $Rcedit)) { throw "rcedit not found: $Rcedit (download from electron/rcedit releases)" }

$targets = @("komarosd.exe", "komaros.exe", "komaros-installer.exe")
$applied = @()
foreach ($name in $targets) {
    $path = Join-Path $BinDir $name
    if (-not (Test-Path $path)) {
        Write-Warning "skip missing $path"
        continue
    }
    & $Rcedit $path `
        --set-icon $Icon `
        --set-file-version $Version `
        --set-product-version $Version `
        --set-version-string CompanyName "KomarOS" `
        --set-version-string ProductName "KomarOS" `
        --set-version-string FileDescription "KomarOS local AI system" `
        --set-version-string LegalCopyright "MIT"
    if ($LASTEXITCODE -ne 0) { throw "rcedit failed for $path (exit $LASTEXITCODE)" }
    $applied += $path
    Write-Output "icon applied: $path"
}

Add-Type -AssemblyName System.Drawing
foreach ($path in $applied) {
    $iconObj = [System.Drawing.Icon]::ExtractAssociatedIcon($path)
    if ($null -eq $iconObj) { throw "no icon resource in $path" }
    $version = (Get-Item $path).VersionInfo
    Write-Output ("verified {0}: icon {1}x{2}, product='{3}', version={4}" -f `
        (Split-Path $path -Leaf), $iconObj.Width, $iconObj.Height, $version.ProductName, $version.FileVersion)
}

Write-Output "Windows may keep an old icon in Explorer's cache; sign out, or run: ie4uinit.exe -show"

