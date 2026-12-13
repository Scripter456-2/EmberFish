$ErrorActionPreference = 'Stop'
$ProjectRoot = Split-Path -Parent $PSScriptRoot
$AssetDir = Join-Path $ProjectRoot 'assets\pieces'
New-Item -ItemType Directory -Force -Path $AssetDir | Out-Null

# Chess.com Neo set: public image CDN, 150px PNGs.
$BaseUrl = 'https://assets-themes.chess.com/image/ejgfv/150'
$Names = @('wk','wq','wr','wb','wn','wp','bk','bq','br','bb','bn','bp')
$Failures = @()
foreach ($Name in $Names) {
    $Target = Join-Path $AssetDir ($Name + '.png')
    $Url = "$BaseUrl/$Name.png"
    if (Test-Path $Target -PathType Leaf) {
        $Existing = Get-Item $Target
        if ($Existing.Length -gt 100) {
            Write-Host "Already have $Name.png"
            continue
        }
    }
    try {
        Invoke-WebRequest -Uri $Url -OutFile $Target -UseBasicParsing -TimeoutSec 20
        if ((Get-Item $Target).Length -lt 100) { throw 'Downloaded file was unexpectedly small.' }
        Write-Host "Downloaded $Name.png"
    }
    catch {
        $Failures += $Name
        Write-Warning "Could not download $Name.png ($($_.Exception.Message))"
    }
}

if ($Failures.Count -gt 0) {
    Write-Warning "Missing Chess.com files: $($Failures -join ', '). The app will use fallback glyphs for missing pieces."
    exit 0
}
Write-Host 'All 12 Chess.com Neo PNGs are ready.' -ForegroundColor Green
