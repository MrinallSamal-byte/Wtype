"""Official GitHub release metadata and verified Windows update downloads."""

from dataclasses import dataclass
import base64
import hashlib
import json
import os
from pathlib import Path
import plistlib
import re
import subprocess
import sys
import tempfile
import urllib.request
from urllib.parse import quote, urlsplit

from letters import resource_path
from settings import DIRECTORY

RELEASE_API = "https://api.github.com/repos/nishant-Tiwari24/notype/releases/latest"
RELEASES = "https://github.com/nishant-Tiwari24/notype/releases"


def current_version():
    candidates = (resource_path("Info.plist"), Path(__file__).resolve().parent.parent / "Info.plist")
    for path in candidates:
        try:
            with path.open("rb") as file:
                info = plistlib.load(file)
                return str(info.get("CFBundleShortVersionString", "0.0.0"))
        except (OSError, ValueError, plistlib.InvalidFileException):
            continue
    return "0.0.0"


def semantic_version(value):
    if not isinstance(value, str):
        return None
    match = re.fullmatch(r"v?(\d+)\.(\d+)\.(\d+)(?:[-+][0-9A-Za-z.+-]+)?", value.strip())
    if not match:
        return None
    return tuple(map(int, match.groups()))


@dataclass(frozen=True)
class Release:
    tag: str
    page: str
    available: bool
    download: str = ""
    digest: str = ""
    size: int = 0


def parse_release(payload, installed):
    tag = payload.get("tag_name", "")
    latest = semantic_version(tag)
    current = semantic_version(installed)
    if not latest or not current:
        raise ValueError("Could not interpret the release version.")
    release = Release(tag, RELEASES + "/tag/" + quote(tag, safe=""), latest > current)
    for asset in payload.get("assets", []):
        if not isinstance(asset, dict):
            continue
        name = asset.get("name", "")
        digest = asset.get("digest", "") or ""
        url = asset.get("browser_download_url", "")
        size = asset.get("size", 0)
        if (isinstance(name, str) and re.fullmatch(r"Notype[-_ ]Windows(?:[-_ ][\w.-]+)?\.exe", name, re.I)
                and isinstance(digest, str) and re.fullmatch(r"sha256:[0-9a-fA-F]{64}", digest)
                and isinstance(url, str) and url.startswith("https://github.com/nishant-Tiwari24/notype/releases/download/")
                and isinstance(size, int) and 0 < size <= 350 * 1024 * 1024):
            return Release(tag, release.page, release.available, url, digest[7:].lower(), size)
    return release


def check_release():
    request = urllib.request.Request(RELEASE_API, headers={"User-Agent": "Notype-Windows", "Accept": "application/vnd.github+json"})
    with urllib.request.urlopen(request, timeout=15) as response:
        payload = json.load(response)
    return parse_release(payload, current_version())


def authenticode(path):
    environment = os.environ.copy()
    environment["NOTYPE_SIGNATURE_FILE"] = str(path)
    command = ("$s = Get-AuthenticodeSignature -LiteralPath $env:NOTYPE_SIGNATURE_FILE; "
               "@{status=[string]$s.Status; thumbprint=$s.SignerCertificate.Thumbprint} | ConvertTo-Json -Compress")
    try:
        result = subprocess.run(["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", command],
                                env=environment, capture_output=True, text=True, timeout=20,
                                creationflags=subprocess.CREATE_NO_WINDOW, check=True)
        signature = json.loads(result.stdout)
        return signature.get("thumbprint") if signature.get("status") == "Valid" else None
    except (OSError, subprocess.SubprocessError, ValueError):
        return None


def trusted_download(release):
    if not getattr(sys, "frozen", False):
        raise ValueError("Updates are available only for signed packaged builds.")
    publisher = authenticode(sys.executable)
    if not publisher or not release.download or not release.digest:
        raise ValueError("A verified Windows update is not available for this build.")
    directory = DIRECTORY / "Updates"
    directory.mkdir(parents=True, exist_ok=True)
    temporary = None
    try:
        with tempfile.NamedTemporaryFile(dir=directory, suffix=".exe", delete=False) as file:
            temporary = Path(file.name)
            request = urllib.request.Request(release.download, headers={"User-Agent": "Notype-Windows"})
            digest = hashlib.sha256()
            size = 0
            with urllib.request.urlopen(request, timeout=30) as response:
                host = urlsplit(response.geturl())
                if host.scheme != "https" or not (host.hostname == "github.com" or host.hostname.endswith(".githubusercontent.com")):
                    raise ValueError("The update redirected outside GitHub's expected download hosts.")
                while True:
                    chunk = response.read(1024 * 1024)
                    if not chunk:
                        break
                    size += len(chunk)
                    if size > release.size:
                        raise ValueError("Update size did not match official release metadata.")
                    digest.update(chunk)
                    file.write(chunk)
        if size != release.size or digest.hexdigest() != release.digest or authenticode(temporary) != publisher:
            raise ValueError("Update checksum or publisher signature could not be verified.")
        target = directory / f"Notype-Windows-{release.tag}.exe"
        temporary.replace(target)
        temporary = None
        return target
    finally:
        if temporary is not None:
            temporary.unlink(missing_ok=True)


def install_download(path, release):
    """Replace the existing signed portable executable only after it exits."""
    if not getattr(sys, "frozen", False):
        raise ValueError("This development source run cannot install updates.")
    target = Path(sys.executable).resolve()
    source = Path(path).resolve()
    expected_directory = (DIRECTORY / "Updates").resolve()
    publisher = authenticode(target)
    if (source.parent != expected_directory or not publisher or authenticode(source) != publisher
            or not source.is_file() or not target.is_file() or target.suffix.lower() != ".exe"):
        raise ValueError("The update no longer matches the installed Windows publisher.")
    with source.open("rb") as file:
        if hashlib.file_digest(file, "sha256").hexdigest() != release.digest:
            raise ValueError("The saved update checksum changed.")
    environment = os.environ.copy()
    environment.update(NOTYPE_UPDATE_SOURCE=str(source), NOTYPE_UPDATE_TARGET=str(target),
                       NOTYPE_UPDATE_HASH=release.digest, NOTYPE_UPDATE_SIGNER=publisher,
                       NOTYPE_UPDATE_PID=str(os.getpid()))
    script = r'''
$ErrorActionPreference = 'Stop'
$source = $env:NOTYPE_UPDATE_SOURCE
$target = $env:NOTYPE_UPDATE_TARGET
$staging = $target + '.new'
$backup = $target + '.previous'
try {
    Wait-Process -Id ([int]$env:NOTYPE_UPDATE_PID) -Timeout 45 -ErrorAction SilentlyContinue
    if (Get-Process -Id ([int]$env:NOTYPE_UPDATE_PID) -ErrorAction SilentlyContinue) { throw 'Notype is still running' }
    $signature = Get-AuthenticodeSignature -LiteralPath $source
    if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Thumbprint -ne $env:NOTYPE_UPDATE_SIGNER) { throw 'Publisher changed' }
    if ((Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash -ne $env:NOTYPE_UPDATE_HASH) { throw 'Checksum changed' }
    Copy-Item -LiteralPath $source -Destination $staging -Force
    if ((Get-FileHash -LiteralPath $staging -Algorithm SHA256).Hash -ne $env:NOTYPE_UPDATE_HASH) { throw 'Staging verification failed' }
    [System.IO.File]::Replace($staging, $target, $backup)
    Start-Process -FilePath $target
} catch {
    $env:NOTYPE_UPDATE_FAILED = '1'
    if (Test-Path -LiteralPath $target) { Start-Process -FilePath $target }
}
'''
    encoded = base64.b64encode(script.encode("utf-16-le")).decode("ascii")
    subprocess.Popen(["powershell.exe", "-NoProfile", "-NonInteractive", "-EncodedCommand", encoded],
                     env=environment, creationflags=subprocess.CREATE_NO_WINDOW)
