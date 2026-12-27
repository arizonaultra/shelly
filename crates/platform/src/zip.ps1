$ErrorActionPreference = 'Stop'
try {
    Add-Type -AssemblyName System.IO.Compression
    $in = New-Object IO.StreamReader([Console]::OpenStandardInput(), (New-Object Text.UTF8Encoding($false)))
    $all = @($in.ReadToEnd().Split([char]0) | Where-Object { $_ })
    $packed = '.mp4', '.mov', '.mkv', '.avi', '.webm', '.m4v', '.mxf', '.mts', '.mp3', '.m4a', '.aac', '.jpg', '.jpeg', '.png', '.webp', '.heic', '.zip', '.7z', '.rar', '.gz'
    $out = [IO.File]::Open($all[0], 'CreateNew')
    $zip = New-Object IO.Compression.ZipArchive($out, 'Create')
    function Add-Thing([string]$path, [string]$name) {
        $i = if ([IO.Directory]::Exists($path)) { New-Object IO.DirectoryInfo($path) } else { New-Object IO.FileInfo($path) }
        $folder = $i -is [IO.DirectoryInfo]
        $level = if ($packed -contains $i.Extension.ToLower()) { 'NoCompression' } else { 'Optimal' }
        $e = $zip.CreateEntry($(if ($folder) { "$name/" } else { $name }), [IO.Compression.CompressionLevel]$level)
        if ($i.LastWriteTime.Year -ge 1980 -and $i.LastWriteTime.Year -lt 2108) { $e.LastWriteTime = $i.LastWriteTime }
        if ($folder) {
            # Not into links: they may lead back up.
            if ($i.Attributes -band [IO.FileAttributes]::ReparsePoint) { return }
            foreach ($c in $i.GetFileSystemInfos()) { Add-Thing $c.FullName "$name/$($c.Name)" }
        } else {
            $from = New-Object IO.FileStream($path, 'Open', 'Read', 'ReadWrite, Delete', 1048576)
            $to = $e.Open()
            try { $from.CopyTo($to, 1048576) } finally { $to.Dispose(); $from.Dispose() }
        }
    }
    foreach ($p in $all[1..($all.Count - 1)]) { Add-Thing $p ([IO.Path]::GetFileName($p)) }
    $zip.Dispose()
    exit 0
} catch {
    $e = $_.Exception
    while ($e.InnerException) { $e = $e.InnerException }
    $b = (New-Object Text.UTF8Encoding($false)).GetBytes($e.Message)
    $s = [Console]::OpenStandardOutput(); $s.Write($b, 0, $b.Length); $s.Flush()
    exit 1
}
