# Papercrab's bridge to Windows Image Acquisition (see wia.rs). Settings come in as
# environment variables, answers go out as lines: JSON, `PAGE <n>`, `ERROR <hresult> <message>`.
#   PAPERCRAB_WIA_MODE        list | options | scan
#   PAPERCRAB_WIA_DEVICE      device id (options, scan)
#   PAPERCRAB_WIA_SOURCE      document handling flags: 1 feeder, 2 flatbed, 5 feeder + duplex
#   PAPERCRAB_WIA_INTENT      1 color, 2 grayscale, 4 black & white
#   PAPERCRAB_WIA_RESOLUTION  dpi, or empty for the device's
#   PAPERCRAB_WIA_OUT         folder for page_<n>.<ext>
#   PAPERCRAB_WIA_ONE         1 = stop after one page
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8

function Prop($props, [int]$id) {
    foreach ($p in $props) { if ($p.PropertyID -eq $id) { return $p } }
    return $null
}

function Fail($err) {
    $code = '{0:X8}' -f ($err.Exception.HResult -band 0xFFFFFFFF)
    $message = $err.Exception.Message -replace '\s+', ' '
    Write-Output "ERROR $code $message"
    exit 2
}

try { $manager = New-Object -ComObject WIA.DeviceManager } catch { Fail $_ }
$mode = $env:PAPERCRAB_WIA_MODE

if ($mode -eq 'list') {
    $devices = @()
    foreach ($info in $manager.DeviceInfos) {
        # Type 1: scanner (2 is a camera, 3 a video device).
        if ($info.Type -ne 1) { continue }
        $devices += [pscustomobject]@{
            id     = $info.DeviceID
            name   = [string](Prop $info.Properties 7).Value   # WIA_DIP_DEV_NAME
            vendor = [string](Prop $info.Properties 3).Value   # WIA_DIP_VEND_DESC
        }
    }
    ConvertTo-Json -InputObject @($devices) -Compress
    exit 0
}

$info = $null
foreach ($candidate in $manager.DeviceInfos) {
    if ($candidate.DeviceID -eq $env:PAPERCRAB_WIA_DEVICE) { $info = $candidate }
}
if (-not $info) { Write-Output 'ERROR NODEVICE'; exit 2 }
try {
    $device = $info.Connect()
    $item = $device.Items.Item(1)
} catch { Fail $_ }

if ($mode -eq 'options') {
    $handling = Prop $device.Properties 3086   # WIA_DPS_DOCUMENT_HANDLING_CAPABILITIES
    $resolution = Prop $item.Properties 6147   # WIA_IPS_XRES
    $options = [ordered]@{
        handling    = if ($handling) { [int]$handling.Value } else { 0 }
        resolutions = @()
        res_current = if ($resolution) { [int]$resolution.Value } else { $null }
    }
    if ($resolution) {
        # SubType 1: range, 2: list of values.
        if ($resolution.SubType -eq 2) {
            $options.resolutions = @($resolution.SubTypeValues | ForEach-Object { [int]$_ })
        } elseif ($resolution.SubType -eq 1) {
            $options.res_min = [int]$resolution.SubTypeMin
            $options.res_max = [int]$resolution.SubTypeMax
            $options.res_step = [int]$resolution.SubTypeStep
        }
    }
    ConvertTo-Json -InputObject ([pscustomobject]$options) -Compress
    exit 0
}

if ($mode -ne 'scan') { Write-Output "ERROR MODE unknown mode $mode"; exit 2 }

$source = [int]$env:PAPERCRAB_WIA_SOURCE
try {
    $select = Prop $device.Properties 3088   # WIA_DPS_DOCUMENT_HANDLING_SELECT
    if ($select) { $select.Value = $source }
    if ($source -ne 2) {
        $pages = Prop $device.Properties 3096   # WIA_DPS_PAGES: 0 = all in the feeder
        if ($pages) { try { $pages.Value = 0 } catch { } }
    }
    # The intent first: setting it resets the resolution to the device's default.
    $intent = Prop $item.Properties 6146   # WIA_IPS_CUR_INTENT
    if ($intent) { $intent.Value = [int]$env:PAPERCRAB_WIA_INTENT }
    if ($env:PAPERCRAB_WIA_RESOLUTION) {
        $dpi = [int]$env:PAPERCRAB_WIA_RESOLUTION
        (Prop $item.Properties 6147).Value = $dpi
        (Prop $item.Properties 6148).Value = $dpi
    }
} catch { Fail $_ }

$png = '{B96B3CAB-0728-11D3-9D7B-0000F81EF32E}'
$n = 0
while ($true) {
    try {
        $image = $item.Transfer($png)
    } catch {
        # The feeder ran empty after at least one sheet: the stack is done.
        $code = '{0:X8}' -f ($_.Exception.HResult -band 0xFFFFFFFF)
        if ($n -gt 0 -and $code -eq '80210003') { break }
        Fail $_
    }
    $n++
    $path = Join-Path $env:PAPERCRAB_WIA_OUT ('page_{0}.{1}' -f $n, $image.FileExtension)
    try { $image.SaveFile($path) } catch { Fail $_ }
    Write-Output "PAGE $n"
    if ($env:PAPERCRAB_WIA_ONE -eq '1') { break }
}
exit 0
