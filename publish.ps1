# Publishes the built shelly.exe as a release on GitHub, from where the other computers update themselves.
#   .\publish.ps1 -Notes "- What is new"
# They only take a version higher than their own, so raise it in Cargo.toml first and build again.
param([string]$Notes = '')
$ErrorActionPreference = 'Stop'
$repo = 'arizonaultra/shelly'
$exe = Join-Path $PSScriptRoot 'target\release\shelly.exe'
$version = ((& $exe --version | Out-String).Trim() -split ' ')[-1]
$sum = (Get-FileHash $exe -Algorithm SHA256).Hash.ToLower()
if ((gh release list --repo $repo --json tagName --jq '.[].tagName') -contains "v$version") { throw "v$version is there already: raise the version in Cargo.toml and build again" }
if ($LASTEXITCODE) { throw 'GitHub cannot be reached, or the repository is not there' }
# The same program under this name is its installer, for a computer that has none yet.
$setup = Join-Path $PSScriptRoot 'target\release\Shelly-Setup.exe'
Copy-Item $exe $setup -Force
$file = New-TemporaryFile
try {
    [IO.File]::WriteAllText($file, $Notes)
    gh release create "v$version" $exe $setup --repo $repo --title "Shelly $version" --notes-file $file
    if ($LASTEXITCODE) { throw 'not published' }
} finally { Remove-Item $file }
# GitHub counts the sum itself, and that is what the program checks against.
# It takes a moment.
for ($i = 0; $i -lt 10; $i++) {
    $there = ((gh api "repos/$repo/releases/tags/v$version" | Out-String | ConvertFrom-Json).assets | Where-Object name -eq 'shelly.exe').digest
    if ($there) { break }
    Start-Sleep 2
}
if ($there -ne "sha256:$sum") { throw "the file on GitHub differs: $there" }
"published: $version $sum"
