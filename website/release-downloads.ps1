#Requires -Version 7.0

# Only final, versioned packages may enter the public bucket. In particular,
# never discover packages by globbing release/ (it also contains test builds).
function Get-ReleasePackages([string]$Version) {
    if ($Version -cnotmatch '^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$') {
        throw "Expected a final release version, got '$Version'."
    }
    $formats = @(
        @{ Target = 'windows-x64'; Extension = 'msi'; Type = 'application/octet-stream' }
        @{ Target = 'windows-x64'; Extension = 'zip'; Type = 'application/zip' }
    )
    if ([version]$Version -ge [version]'0.18.0') {
        $formats += @{ Target = 'linux-x86_64'; Extension = 'tar.gz'; Type = 'application/gzip' }
    }
    foreach ($format in $formats) {
        $suffix = "$($format.Target).$($format.Extension)"
        [pscustomobject]@{
            Name = "monkey-commander-$suffix"
            SourceName = "monkey-commander-v$Version-$suffix"
            Extension = $format.Extension
            Type = $format.Type
        }
    }
}

function Get-VerifiedDigest([string]$Path) {
    $file = Get-Item -LiteralPath $Path -ErrorAction Stop
    $checksum = (Get-Content -LiteralPath "$Path.sha256" -Raw -ErrorAction Stop).TrimEnd()
    $digest = (Get-FileHash -Algorithm SHA256 -LiteralPath $Path).Hash.ToLowerInvariant()
    if (!$file.Length -or $checksum -ne "$digest  $($file.Name)") {
        throw "Missing data, incorrect filename or checksum mismatch for $Path."
    }
    $digest
}

function Get-PackageSize([string]$Path) {
    ((Get-Item -LiteralPath $Path).Length / 1MB).ToString('0.0', [cultureinfo]::InvariantCulture) + ' MiB'
}

function Publish-ReleaseDownloads($Files) {
    $temporary = [IO.Path]::GetTempFileName()
    try {
        # Inspect the origin, not the edge cache. Catch conflicts across the
        # whole release before uploading anything. A retry can reuse identical files.
        $missing = foreach ($file in $Files) {
            $result = & wrangler r2 object get $file.Object --remote --file $temporary 2>&1
            if ($LASTEXITCODE -ne 0) {
                if ("$result" -notmatch 'The specified key does not exist\.') {
                    throw "Could not check $($file.Object). $result"
                }
                $file
            } elseif ((Get-FileHash -LiteralPath $temporary).Hash -ne $file.Hash) {
                throw "Refusing to replace an existing release file at $($file.Url)."
            }
        }
        foreach ($file in $missing) {
            & wrangler r2 object put $file.Object --remote --file $file.Path --content-type $file.Type `
                --content-disposition "attachment; filename=$($file.Name)" `
                --cache-control 'public, max-age=31536000, immutable'
            if ($LASTEXITCODE -ne 0) { throw "R2 upload failed for $($file.Object)." }
        }
        foreach ($file in $Files) {
            $response = Invoke-WebRequest -Uri $file.Url -OutFile $temporary -PassThru -MaximumRedirection 0
            if ($response.StatusCode -ne 200 -or (Get-FileHash -LiteralPath $temporary).Hash -ne $file.Hash) {
                throw "Public download verification failed for $($file.Url)."
            }
            Write-Host "Verified $($file.Url)"
        }
    } finally {
        Remove-Item -LiteralPath $temporary
    }
}
