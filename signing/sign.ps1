param(
    [string]$Exe = (Join-Path $PSScriptRoot '..\PhoneProxySwitch.exe'),
    [string]$Thumbprint = 'A615B32C42D784EAE3CA636461E8625FA37B837C'
)

$ErrorActionPreference = 'Stop'

$exePath = (Resolve-Path -LiteralPath $Exe).Path
$signtool = Get-ChildItem 'C:\Program Files (x86)\Windows Kits\10\bin' -Directory -ErrorAction SilentlyContinue |
    Sort-Object Name -Descending |
    ForEach-Object { Join-Path $_.FullName 'x64\signtool.exe' } |
    Where-Object { Test-Path $_ } |
    Select-Object -First 1
if (-not $signtool) {
    $signtool = (Get-Command signtool.exe -ErrorAction SilentlyContinue).Source
}
if (-not $signtool) {
    throw '未找到 signtool.exe，请安装 Windows SDK。'
}

& $signtool sign /fd SHA256 /sha1 $Thumbprint /d 'PhoneProxySwitch' /du 'https://phoneproxyswitch.local' $exePath
if ($LASTEXITCODE -ne 0) {
    throw "signtool 签名失败，退出码 $LASTEXITCODE"
}

$sig = Get-AuthenticodeSignature -LiteralPath $exePath
$sig | Select-Object Status, StatusMessage, @{N='Signer';E={$_.SignerCertificate.Subject}}, @{N='Thumbprint';E={$_.SignerCertificate.Thumbprint}} | Format-List
if ($sig.Status -ne 'Valid') {
    throw "签名已写入，但本机验证状态为 $($sig.Status)：$($sig.StatusMessage)"
}