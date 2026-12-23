# Prints release notes from the feat: and fix: commits since the previous v* tag.
# Preview before tagging: .\scripts\generate-release-notes.ps1
param([string]$Tag = 'HEAD')

$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8 # git writes UTF-8

$previous = @(git tag --merged "$Tag^" --list 'v*' --sort=-v:refname)[0]
if ($LASTEXITCODE) { throw "Could not list the tags before $Tag" }
$range = if ($previous) { "$previous..$Tag" } else { $Tag }
$subjects = @(git log --no-merges --format=%s $range)
if ($LASTEXITCODE) { throw "Could not read the commits in $range" }

$changes = foreach ($section in @(
        @{ Title = "🚀 What's New"; Type = 'feat' }
        @{ Title = '🐛 Bug Fixes'; Type = 'fix' }
    )) {
    $lines = @($subjects -match "^$($section.Type)(\(.+?\))?!?: " -replace '^.+?: ', '- ')
    if ($lines) { "## $($section.Title)"; ''; $lines; '' }
}
if ($changes) { $changes } else { 'Internal changes only.'; '' }

@'
## Install

Download the `-setup.exe` file below and run it. The installer is not signed, so Windows may show a SmartScreen warning.

ByteLens asks for administrator rights when it starts. It still runs if you decline, but cannot show the data each app is using right now or scan protected folders.
'@
