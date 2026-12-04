# Downloads the five bundled books (decision D14) into tools/gutenberg-cache.
# The cache is git-ignored: the raw files contain the Project Gutenberg license
# and are never committed. Run from the repository root:
#   powershell -ExecutionPolicy Bypass -File tools\fetch-gutenberg.ps1

$ErrorActionPreference = 'Stop'

# Gutenberg ebook number -> short name. Authors died before 1955, no translations.
$books = [ordered]@{
    1661 = 'adventures-of-sherlock-holmes'
    1342 = 'pride-and-prejudice'
    345  = 'dracula'
    36   = 'war-of-the-worlds'
    120  = 'treasure-island'
}

$cache = Join-Path $PSScriptRoot 'gutenberg-cache'
New-Item -ItemType Directory -Force $cache | Out-Null

foreach ($id in $books.Keys) {
    $file = Join-Path $cache ("pg{0}-{1}.epub" -f $id, $books[$id])
    if (Test-Path $file) {
        Write-Host "skip  $file (already downloaded)"
        continue
    }
    $url = "https://www.gutenberg.org/cache/epub/$id/pg$id.epub"
    Write-Host "get   $url"
    Invoke-WebRequest -Uri $url -OutFile $file -UseBasicParsing
    # Be polite to the server: one request at a time, with a pause.
    Start-Sleep -Seconds 2
}

Get-ChildItem $cache -Filter *.epub | Select-Object Name, Length
