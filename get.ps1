# Install or update Wtype on Windows 10 or 11 with one command, in PowerShell:
#
#   irm https://raw.githubusercontent.com/MrinallSamal-byte/Wtype/main/get.ps1 | iex
#
# For testing: WTYPE_SOURCE builds an existing checkout, and WTYPE_SKIP_MODEL=1
# leaves the speech model out.

function Install-Wtype {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'

    $repo = 'https://github.com/MrinallSamal-byte/Wtype.git'
    # A fixed revision, the one Wtype is tested with.
    $modelUrl = 'https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve/58ad42ca7cd6be27495249391ac7ad53db30d16e'
    $modelFiles = [ordered]@{
        'encoder-model.int8.onnx'       = '6139d2fa7e1b086097b277c7149725edbab89cc7c7ae64b23c741be4055aff09'
        'decoder_joint-model.int8.onnx' = 'eea7483ee3d1a30375daedc8ed83e3960c91b098812127a0d99d1c8977667a70'
        'vocab.txt'                     = 'd58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d'
    }
    $runtime = 'onnxruntime-win-x64-1.23.2'
    $runtimeSha = '0b38df9af21834e41e73d602d90db5cb06dbd1ca618948b8f1d66d607ac9f3cd'

    function Say($text) { Write-Host "`n==> $text" }
    function Get-Checked($url, $path, $sha) {
        if ((Test-Path $path) -and (Get-FileHash $path -Algorithm SHA256).Hash -eq $sha) { return }
        curl.exe -fL --progress-bar -o "$path.part" $url
        if ($LASTEXITCODE -or (Get-FileHash "$path.part" -Algorithm SHA256).Hash -ne $sha) {
            Remove-Item -Force -ErrorAction SilentlyContinue "$path.part"
            throw "Wtype: download or checksum failed for $url. Try again."
        }
        Move-Item -Force "$path.part" $path
    }

    if (-not [Environment]::Is64BitOperatingSystem) { throw 'Wtype needs 64-bit Windows.' }

    # MSYS2 provides GTK and the compiler.
    $msys = 'C:\msys64'
    if (-not (Test-Path "$msys\usr\bin\bash.exe")) {
        Say 'Installing MSYS2'
        winget install --id MSYS2.MSYS2 -e --accept-package-agreements --accept-source-agreements
        if (-not (Test-Path "$msys\usr\bin\bash.exe")) { throw 'MSYS2 did not install to C:\msys64. See https://www.msys2.org' }
    }
    function Invoke-Msys($command) {
        $env:MSYSTEM = 'UCRT64'
        $env:CHERE_INVOKING = '1'
        & "$msys\usr\bin\bash.exe" -lc $command
        if ($LASTEXITCODE) { throw "Wtype: this step failed: $command" }
    }
    if (-not (Test-Path "$env:SystemRoot\System32\msvcp140.dll")) {
        winget install --id Microsoft.VCRedist.2015+.x64 -e --accept-package-agreements --accept-source-agreements
    }

    Say 'Installing build tools and GTK (this takes a while the first time)'
    Invoke-Msys 'pacman -Syu --noconfirm'
    Invoke-Msys 'pacman -Syu --noconfirm'
    Invoke-Msys 'pacman -S --needed --noconfirm git mingw-w64-ucrt-x86_64-gcc mingw-w64-ucrt-x86_64-rust mingw-w64-ucrt-x86_64-pkgconf mingw-w64-ucrt-x86_64-gtk4'

    Say 'Getting the code'
    $source = if ($env:WTYPE_SOURCE) { $env:WTYPE_SOURCE } else { "$env:LOCALAPPDATA\Wtype\source" }
    $unix = $source -replace '\\', '/'
    if ($env:WTYPE_SOURCE) {
        Write-Host "Using $source"
    } elseif (Test-Path "$source\.git") {
        Invoke-Msys "git -C '$unix' pull --ff-only"
    } else {
        Invoke-Msys "git clone --depth 1 $repo '$unix'"
    }

    Say 'Building (several minutes the first time)'
    Invoke-Msys "cd '$unix/linux' && cargo build --release --locked"

    # Beside GTK's own libraries, so Windows finds all of them.
    $exe = "$msys\ucrt64\bin\wtype-voice.exe"
    if (Get-Process wtype-voice -ErrorAction SilentlyContinue) { throw 'Quit Wtype, then run this again.' }
    Copy-Item -Force "$source\linux\target\release\wtype-voice.exe" $exe

    Say 'Installing ONNX Runtime'
    $data = "$env:LOCALAPPDATA\wtype-voice"
    New-Item -ItemType Directory -Force "$data\runtime", "$data\models" | Out-Null
    if (-not (Test-Path "$data\runtime\onnxruntime.dll")) {
        $zip = Join-Path ([IO.Path]::GetTempPath()) "$runtime.zip"
        Get-Checked "https://github.com/microsoft/onnxruntime/releases/download/v1.23.2/$runtime.zip" $zip $runtimeSha
        $unpacked = Join-Path ([IO.Path]::GetTempPath()) "wtype-$runtime"
        Expand-Archive -Force $zip $unpacked
        Copy-Item -Force "$unpacked\$runtime\lib\*.dll" "$data\runtime\"
        Remove-Item -Recurse -Force $zip, $unpacked
    }

    # The typefaces of the window, for this user.
    $fonts = "$env:LOCALAPPDATA\Microsoft\Windows\Fonts"
    $key = 'HKCU:\Software\Microsoft\Windows NT\CurrentVersion\Fonts'
    New-Item -ItemType Directory -Force $fonts | Out-Null
    if (-not (Test-Path $key)) { New-Item -Force $key | Out-Null }
    foreach ($font in Get-ChildItem "$source\Resources\Fonts\*.ttf") {
        $target = Join-Path $fonts $font.Name
        if (-not (Test-Path $target)) { Copy-Item $font.FullName $target }
        New-ItemProperty -Path $key -Name "$($font.BaseName) (TrueType)" -Value $target -PropertyType String -Force | Out-Null
    }

    if (-not $env:WTYPE_SKIP_MODEL) {
        Say 'Checking the speech model (about 670 MB, downloaded once)'
        $model = "$data\models\parakeet-tdt-0.6b-v3-int8"
        New-Item -ItemType Directory -Force $model | Out-Null
        foreach ($file in $modelFiles.Keys) {
            Get-Checked "$modelUrl/$file" "$model\$file" $modelFiles[$file]
        }
    }

    $menu = [Environment]::GetFolderPath('Programs')
    $link = (New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path $menu 'Wtype.lnk'))
    $link.TargetPath = $exe
    $link.Description = 'Offline voice typing'
    $link.Save()

    Say 'Done. Open Wtype from the Start menu.'
}

Install-Wtype
