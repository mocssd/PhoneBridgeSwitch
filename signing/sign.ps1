param(
    [string]$Exe = (Join-Path $PSScriptRoot '..\PhoneBridgeSwitch.exe'),
    [string]$Thumbprint = 'E9B5DD77C946EB9BE16B88EA73C2A2475F112E4D',
    [string]$SignTool = ''
)

$ErrorActionPreference = 'Stop'

function Resolve-SignToolPath {
    param([string]$Explicit)

    foreach ($candidate in @($Explicit, $env:SIGNTOOL_EXE)) {
        if (-not [string]::IsNullOrWhiteSpace($candidate) -and (Test-Path -LiteralPath $candidate -PathType Leaf)) {
            return (Resolve-Path -LiteralPath $candidate).Path
        }
    }

    $cmd = Get-Command signtool.exe -ErrorAction SilentlyContinue
    if ($cmd) {
        return $cmd.Source
    }

    $roots = @()
    if (-not [string]::IsNullOrWhiteSpace($env:WindowsSdkDir)) {
        $sdkBin = Join-Path $env:WindowsSdkDir 'bin'
        if (Test-Path -LiteralPath $sdkBin -PathType Container) {
            $roots += $sdkBin
        } else {
            $roots += $env:WindowsSdkDir
        }
    }
    $pf86 = ${env:ProgramFiles(x86)}
    if (-not [string]::IsNullOrWhiteSpace($pf86)) {
        $roots += (Join-Path $pf86 'Windows Kits\10\bin')
    }
    if (-not [string]::IsNullOrWhiteSpace($env:ProgramFiles)) {
        $roots += (Join-Path $env:ProgramFiles 'Windows Kits\10\bin')
    }

    foreach ($root in $roots) {
        if ([string]::IsNullOrWhiteSpace($root) -or -not (Test-Path -LiteralPath $root -PathType Container)) {
            continue
        }
        $versions = Get-ChildItem -LiteralPath $root -Directory -ErrorAction SilentlyContinue |
            Sort-Object Name -Descending
        foreach ($version in $versions) {
            foreach ($arch in @('x64', 'x86')) {
                $candidate = Join-Path $version.FullName "$arch\signtool.exe"
                if (Test-Path -LiteralPath $candidate -PathType Leaf) {
                    return $candidate
                }
            }
        }
    }

    return $null
}

$exePath = (Resolve-Path -LiteralPath $Exe).Path
$resolvedSignTool = Resolve-SignToolPath -Explicit $SignTool
if (-not $resolvedSignTool) {
    throw '未找到 signtool.exe。请安装 Windows SDK、设置环境变量 SIGNTOOL_EXE，或通过 -SignTool 指定完整路径。'
}

& $resolvedSignTool sign /fd SHA256 /sha1 $Thumbprint /d 'PhoneBridgeSwitch' /du 'https://phonebridgeswitch.local' $exePath
if ($LASTEXITCODE -ne 0) {
    throw "signtool 签名失败，退出码 $LASTEXITCODE"
}

$sig = Get-AuthenticodeSignature -LiteralPath $exePath
$sig | Select-Object Status, StatusMessage, @{N='Signer';E={$_.SignerCertificate.Subject}}, @{N='Thumbprint';E={$_.SignerCertificate.Thumbprint}} | Format-List
if ($sig.Status -ne 'Valid') {
    throw "签名已写入，但本机验证状态为 $($sig.Status)：$($sig.StatusMessage)"
}