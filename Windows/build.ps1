param(
    [string]$Python = "python",
    [string]$DistPath = (Join-Path $PSScriptRoot "dist"),
    [string]$WorkPath = (Join-Path $PSScriptRoot "build"),
    [switch]$SelfTest
)

$ErrorActionPreference = "Stop"
$repository = Split-Path -Parent $PSScriptRoot
$resources = Join-Path $repository "Resources"
$specPath = Join-Path $WorkPath "spec"
New-Item -ItemType Directory -Force -Path $specPath, $DistPath | Out-Null

Push-Location $PSScriptRoot
try {
    $buildArguments = @(
        "-m", "PyInstaller", "--noconfirm", "--onefile", "--windowed",
        "--name", "Notype-Windows", "--exclude-module", "numpy",
        "--icon", (Join-Path $resources "AppIcon-Source.png"),
        "--add-data", "$(Join-Path $resources 'AppIcon-Source.png');Resources",
        "--add-data", "$(Join-Path $resources 'Fonts');Resources/Fonts",
        "--add-data", "$(Join-Path $repository 'Info.plist');Resources",
        "--add-data", "$(Join-Path $repository 'LICENSE');Resources",
        "--add-data", "$(Join-Path $repository 'ThirdPartyNotices.md');Resources",
        "--collect-data", "text_unidecode",
        "--collect-binaries", "uiautomation",
        "--distpath", $DistPath, "--workpath", $WorkPath, "--specpath", $specPath
    )
    foreach ($dependency in @("sounddevice", "cffi", "uiautomation", "comtypes", "pystray", "pillow", "keyring",
        "pycaw", "websocket-client", "text-unidecode", "pywin32", "pywin32-ctypes")) {
        $buildArguments += @("--copy-metadata", $dependency)
    }
    $buildArguments += (Join-Path $PSScriptRoot "app.py")
    & $Python @buildArguments
    if ($LASTEXITCODE -ne 0) { throw "Notype build failed ($LASTEXITCODE)." }

    if ($SelfTest) {
        $executable = Join-Path $DistPath "Notype-Windows.exe"
        $testLog = Join-Path $WorkPath "self-test.log"
        $env:NOTYPE_SELF_TEST_LOG = $testLog
        try {
            $test = Start-Process -FilePath $executable -ArgumentList "--self-test" -WindowStyle Hidden -PassThru -Wait
            if ($test.ExitCode -ne 0) {
                if (Test-Path -LiteralPath $testLog) { Get-Content -LiteralPath $testLog }
                throw "Frozen Notype smoke test failed ($($test.ExitCode))."
            }
        }
        finally {
            Remove-Item Env:NOTYPE_SELF_TEST_LOG -ErrorAction SilentlyContinue
        }
        Write-Host "Frozen Notype smoke test passed."
    }
}
finally {
    Pop-Location
}
