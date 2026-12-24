# Writes target\THIRD-PARTY-LICENSES.txt, which the installer puts next to the exe.
# cargo packager runs this, so the file always matches Cargo.lock.
$ErrorActionPreference = 'Stop'
Set-Location "$PSScriptRoot\.."

# Texts kept in assets\licenses: the fonts, Rust itself, and crates published without a license file.
$kept = [ordered]@{
    'inter'           = 'Inter font'
    'source-code-pro' = 'Source Code Pro font'
    'lucide'          = 'Lucide icon font and the lucide-icons crate'
    'rust'            = 'Rust standard library'
    'egui'            = 'egui, eframe and their crates'
    'accesskit'       = 'AccessKit'
    'profiling'       = 'profiling'
    'clipboard-win'   = 'clipboard-win'
}
$keptFor = '^(lucide-icons|e(gui|frame|color|math|paint).*|accesskit.*|profiling|clipboard-win)$'

$crates = cargo tree --locked -e normal --target x86_64-pc-windows-msvc --prefix none -f '{p}|{l}'
if ($LASTEXITCODE) { throw 'Could not list the crates' }
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$HOME\.cargo" }

$texts = [ordered]@{} # license text -> what it covers, so a shared text is written once
function Add-Text($path, $name) {
    $text = [IO.File]::ReadAllText($path).Replace("`r`n", "`n").Trim()
    if (-not $texts.Contains($text)) { $texts[$text] = @() }
    if ($texts[$text] -notcontains $name) { $texts[$text] += $name }
}

foreach ($file in $kept.Keys) { Add-Text "$PWD\assets\licenses\$file.txt" $kept[$file] }

$list = foreach ($crate in $crates -replace ' \(\*\)$' -replace ' \(proc-macro\)' | Sort-Object -Unique) {
    $package, $license = $crate -split '\|'
    $name, $version = $package -split ' v?'
    if ($name -eq 'bytelens') { continue }
    "$name $version ($license)"

    $folder = @(Get-Item "$cargoHome\registry\src\*\$name-$version")[0]
    if (-not $folder) { throw "No source found for $name $version" }
    $files = @(Get-ChildItem $folder -Recurse -File | Where-Object {
            $_.Name -match '^(un)?licen[sc]e|^(copying|copyright|notice)' -and $_.Extension -notin '.rs', '.spdx'
        })
    if ($name -eq 'epaint_default_fonts') { $files += Get-ChildItem "$folder\fonts\*.txt" }
    if (-not $files -and $name -notmatch $keptFor) {
        throw "$name $version has no license file. Add its text to assets\licenses and this script."
    }
    foreach ($file in $files) { Add-Text $file.FullName "$name $version" }
}

$line = '=' * 80
$output = @(
    'ByteLens includes the fonts and libraries below. Each one keeps its own license.'
    ''
    'Fonts'
    '  Inter: Copyright 2016 The Inter Project Authors (OFL-1.1)'
    '  Source Code Pro: Copyright 2023 Adobe, with Reserved Font Name "Source" (OFL-1.1)'
    '  Lucide: Copyright Lucide Contributors and Cole Bemis (ISC and MIT)'
    '  Ubuntu Light: Copyright 2011 Canonical Ltd. (Ubuntu Font Licence 1.0)'
    '  Hack: Copyright 2018 Source Foundry Authors (MIT and Bitstream Vera License)'
    '  Noto Emoji: Copyright 2013 Google Inc. (OFL-1.1)'
    '  emoji-icon-font: Copyright 2014 John Slegers (MIT)'
    ''
    'Libraries'
    '  Rust standard library (MIT OR Apache-2.0)'
    $list -replace '^', '  '
    foreach ($text in $texts.Keys) { ''; $line; "Applies to: $($texts[$text] -join ', ')"; $line; ''; $text }
)
New-Item -ItemType Directory -Force target | Out-Null
[IO.File]::WriteAllText("$PWD\target\THIRD-PARTY-LICENSES.txt", ($output -join "`n").Replace("`n", "`r`n") + "`r`n")
