# Installs Vitals for the current user, or updates it. No administrator rights needed.
#   irm https://kumarroushan9234.github.io/Vitals/install.ps1 | iex
# To remove it: Windows Settings, Apps, Vitals HWBar.
function Install-Vitals {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue' # drawing the bar makes downloads many times slower in PowerShell 5
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    if (-not [Environment]::Is64BitOperatingSystem) { throw 'Vitals needs a 64-bit Windows.' }

    $release = 'https://github.com/KumarRoushan9234/Vitals/releases/latest/download'
    $name = 'VitalsRustSetup.exe'
    $folder = Join-Path ([IO.Path]::GetTempPath()) ('vitals-' + [Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory $folder | Out-Null
    try {
        Write-Host 'Downloading Vitals...'
        $setup = Join-Path $folder $name
        $sums = Join-Path $folder 'SHA256SUMS'
        Invoke-WebRequest "$release/$name" -OutFile $setup -UseBasicParsing
        Invoke-WebRequest "$release/SHA256SUMS" -OutFile $sums -UseBasicParsing

        $wanted = Get-Content $sums | Where-Object { $_ -match "^([0-9a-fA-F]{64})\s+\*?$([regex]::Escape($name))$" } |
            ForEach-Object { $Matches[1] } | Select-Object -First 1
        if (-not $wanted) { throw "The release does not list a fingerprint for $name." }
        if ((Get-FileHash $setup -Algorithm SHA256).Hash -ne $wanted) { throw 'The download does not match its fingerprint, so it was not run.' }

        $done = Start-Process $setup -ArgumentList '/silent' -Wait -PassThru
        if ($done.ExitCode -ne 0) { throw 'The installer could not write its files.' }
        Start-Process (Join-Path $env:LOCALAPPDATA 'Programs\Vitals\Vitals.exe')
        Write-Host 'Vitals is in the bottom right corner of your screen.'
    }
    finally { Remove-Item $folder -Recurse -Force -ErrorAction SilentlyContinue }
}
Install-Vitals
