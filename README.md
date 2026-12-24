# PhoneBridgeSwitch 手机网桥

[中文](#中文) | [English](#english)

## 中文

PhoneBridgeSwitch（手机网桥，也叫手机转发开关、手机桥接转发开关或手机网桥桥接工具）是一个 Windows 桌面小工具：通过 USB 数据线连接手机，使用 ADB 将手机上 Every Proxy 的 HTTP 代理端口转发到本机（默认 `127.0.0.1:8080`，本地/远端端口可在设置中修改），并一键切换或恢复 Windows 系统代理。

当前版本：**v1.5.1**

### 主要功能

- 使用内置 ADB，无需单独安装或配置平台工具。
- 支持多 ADB 设备选择并记住序列号；记住的设备离线时自动回退到首个在线设备并在状态/日志中提示。
- 本地与远端转发端口可配置（1024–65535，默认 8080）；开启前检测本地端口占用，冲突时给出明确提示；若该本地端口已被其他设备的 ADB 转发占用，不会删除对方的转发。
- 开启前备份当前网络设置，关闭或异常退出后自动恢复原系统代理。
- 开启代理时做一次上游 TLS 握手校验；校验失败不会接管系统代理。
- 运行期间只检测 ADB、本地转发端口与系统代理状态，不周期性探测上游 TLS，也不会因网络抖动自动关闭代理。
- 支持中英文界面、浅色/深色主题、本地账户密码、日志轮转与备份数量限制。
- 后台托盘运行，单实例；关闭主窗口不退出代理。
- 手动检查更新，发现新版本时仅弹出提醒，不自动下载、替换或安装任何文件。

### v1.5.1 新增与修复

**新增**

- 多 ADB 设备选择并记住序列号；记住的设备离线时自动回退到首个在线设备并提示。
- 本地/远端转发端口可配置（1024–65535，默认 8080）；开启前检测本地端口占用，不删除其他设备的同端口转发。
- 主窗口内嵌双栏设置页（非独立大弹窗），900×700 下无需滚动；全部可见控件与弹窗改为 Rust + GDI 自绘，支持浅色/深色主题与标题栏同色。
- 中文/English 点击即时切换并保存，无需保存并关闭；未保存草稿保留。
- 完善键盘与输入：Tab/Shift+Tab 焦点循环、Enter 激活按钮、Esc 关闭消息框、密码框禁止复制/剪切、单行粘贴清洗与 emoji 代理对输入。
- 添加根目录 `LICENSE`（PhoneBridgeSwitch 非商业源码可用许可 1.0）：允许非商业二次开发（须署名并保留原协议），禁止商用。

**修复**

- 修复关闭“检查更新 / 已是最新版本”消息框时主窗口残影、整窗瞬灭及偶发闪屏：移除主窗 `WS_EX_COMPOSITED` 与同步 `DwmFlush`/`RDW_UPDATENOW`，禁用弹窗 DWM 过渡，并在隐藏/销毁模态消息框前先启用并激活 owner。
- 修复关闭消息框或父窗口重绘后卡片面板消失、只剩标签/按钮底色块的问题（移除面板子窗口 `WS_EX_TRANSPARENT`）。
- 修复实时切换语言后自定义按钮文案不重绘的问题。
- 修复代理残留判定与恢复：新增 `applied_local_port` 身份标记，不误改同端口用户代理；同端口原代理原样恢复；异常退出按活动设备和端口精确清理；恢复失败时保留原始备份快照。
- 修复端口冲突处理：本地端口被其他设备 ADB 转发占用时报错且不删除对方转发；阻止保存与已启用系统代理冲突的新端口。
- 修复“发现新版本”更新提醒弹窗更新内容区过小的问题：扩大备注区并紧凑排布链接，中英文更新说明可完整显示，更长说明使用自绘滚动条。
- 修复旧版状态文件兼容、代理恢复写入顺序及多处英文/深色界面文字与布局问题。

### 使用前准备

1. 在手机上打开 Every Proxy，进入 **HTTP Proxy**，确认监听地址为 `0.0.0.0`、端口为 `8080`（如改用其他远端端口，请在程序设置中同步修改远端端口）。
2. 用 USB 数据线连接手机与电脑，在手机上开启 **USB 调试**，并允许本机调试授权。
3. 手机与电脑需网络互通：实测电脑与手机连接同一 Wi-Fi 即可正常联网，无需在手机上开启 USB 共享网络；ADB 仍通过 USB 数据线转发。若需要经过手机端 VPN 出站，请保持手机 VPN 开启。
4. ADB 仅使用程序内置版本：首次运行会释放到 `%LOCALAPPDATA%\PhoneBridgeSwitch\adb\37.0.3\`，包含 `adb.exe`、`AdbWinApi.dll`、`AdbWinUsbApi.dll`。释放失败时程序不会调用系统 PATH 或其他目录中的 `adb.exe`，并会提示原因、禁用开启代理。

### 代理地址

以下为默认值（可在 **设置 → 设备与转发** 中修改本地端口和远端端口）：

- 本地转发地址：`http://127.0.0.1:8080`
- IP 地址：`127.0.0.1`
- 端口：`8080`
- 用户名/密码：留空
- 转发路径：本机 `127.0.0.1:8080` → USB/ADB → 手机 Every Proxy `8080`

主界面显示的地址与路径会随当前端口设置动态更新。

### 使用方法

1. 运行 `PhoneBridgeSwitch.exe`。首次启动会显示《用户许可协议》《隐私政策》《免责声明》《第三方开源许可》。勾选确认并再次确认同意后才会保存同意状态并进入主界面；不同意或关闭窗口则退出程序。
2. 主界面会显示 ADB 连接、ADB 转发和 Windows 系统代理状态。未开启代理时每 3 秒刷新一次状态，不访问外网。
3. 点击 **「开启代理」**，程序依次执行：
   - 备份当前系统代理、hosts、DNS、路由与 WinHTTP 配置到 `%LOCALAPPDATA%\PhoneBridgeSwitch\backups\backup-YYYYMMDD-HHMMSS\`，并生成 `restore.cmd` / `restore.ps1`；
   - 按设置选择 ADB 设备（多设备时优先使用记住的序列号；记住的设备离线时回退首个在线设备并提示）并检测本地端口占用；若本地端口已被其他设备的 ADB 转发占用，会直接报错并保留对方转发。随后创建 `adb -s <序列号> forward tcp:<本地端口> tcp:<远端端口>`（默认 `tcp:8080 tcp:8080`）；
   - 通过本地代理完成一次上游 TLS 握手校验。校验通过后才写入 Windows 系统代理；失败会清理 ADB 转发并提示错误，不修改系统代理。
4. 点击 **「关闭代理并恢复」** 会原样恢复开启前保存的原系统代理设置（即使其地址/端口恰好与本程序相同）、移除本次创建的本地端口转发并清除接管标记。
5. 点击主窗口关闭按钮（×）默认隐藏到系统托盘，代理继续运行。双击托盘图标或再次运行程序可重新显示主窗口；右键托盘图标选择 **「退出并恢复代理」** 才会完全退出并恢复原系统代理。

### 其他应用设置代理

如果只需让某个应用走该代理，而不是修改系统全局代理，可在目标应用的网络设置中手动配置 HTTP 代理：

1. 打开目标应用的设置，找到网络、代理或连接相关选项。
2. 选择 **HTTP 代理** 或 **手动代理**。
3. 服务器/地址填写 `127.0.0.1`，端口填写当前设置的本地端口（默认 `8080`）。
4. 用户名和密码留空，保存设置。
5. 完全退出并重新打开该应用，使代理设置生效。

该方式只影响对应应用，不会修改其他应用的网络设置。不同应用的代理设置位置和生效方式可能不同，请以应用自身的选项为准。

### 检测与恢复

- **开启前一次 TLS 校验**：建立 ADB 转发后发送 `CONNECT mail.google.com:443` 并完成 TLS 握手，成功才启用系统代理。
- **端口占用检测**：开启前检测本地端口；如果被其他程序或**其他设备**的 ADB 转发占用（同一设备已有相同转发除外），会停止开启并提示在设置中更换本地端口，且不会删除占用方的转发。
- **系统代理身份标记**：只有在 `state.cfg` 中明确标记为本程序写入了某个本地端口、且当前系统代理正是该地址时，才会被判定为本程序残留；不会仅因端口相同就误判或改动用户自己的代理（如 Clash/v2rayN）。原代理与本程序使用相同端口时，关闭代理会原样还原其启用状态。
- **清理范围**：停止或恢复时只清理本次记录的活动设备与端口；未确认本程序残留时，不会清理任何 ADB 转发，也不会修改系统代理注册表。
- **运行时只检查本地环境**：每 3 秒检查 ADB、当前配置的本地/远端转发（`tcp:<本地端口>` → `tcp:<远端端口>`，默认 `8080`）和本机本地端口，不周期性探测上游 TLS，也不会自动关闭系统代理。
- **自动重建转发**：运行时发现转发缺失或本地端口不可连接，会按当前活动设备的序列号和已生效的端口配置自动重建转发。
- **多设备处理**：记住的 ADB 设备在线时优先使用；离线时自动回退到首个在线设备并提示。运行中更换设备或端口需先关闭代理。
- **尊重手动设置**：如果运行期间手动修改或关闭了 Windows 系统代理，程序会停止接管，并清理自己创建的 ADB 转发。
- **退出恢复**：通过托盘菜单退出时恢复原系统代理。
- **异常退出恢复**：若程序被强制结束或断电，下次启动时会读取 `%LOCALAPPDATA%\PhoneBridgeSwitch\state.cfg` 中的备份信息、活动转发记录与端口标记，恢复原系统代理，并只清理记录的活动设备与端口对应的 ADB 转发（不会触碰其他设备的同端口转发）；旧版状态文件没有活动转发记录时按默认端口 `8080` 恢复。
- **手动应急恢复**：每个备份目录均包含 `restore.cmd` 和 `restore.ps1`。双击 `restore.cmd` 即可运行；也可在备份目录执行：

  ```powershell
  powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\restore.ps1
  ```

  恢复脚本会先结束正在运行的 `PhoneBridgeSwitch` 进程，再恢复系统代理注册表、刷新 WinINET，并请求管理员权限恢复 `hosts`。如只需恢复系统代理，可加 `-SkipHosts -NoPause`。

### 设置

设置保存在 `%LOCALAPPDATA%\PhoneBridgeSwitch\settings.ini`，仅保存在本机，不会上传。

- **本地账户**：可设置登录用户名和密码。密码使用随机盐与 SHA-256 哈希保存，不保存明文；设置密码后下次启动会先显示登录窗口。
- **设备与转发**：可从下拉框选择 ADB 设备（默认“自动选择（首个在线设备）”，可点击刷新重新扫描）或记住指定设备序列号；设备列表在后台读取，读取期间窗口保持响应。可修改本地端口与远端端口（范围 1024–65535，默认均为 8080），新端口在下次开启代理时生效。代理开启或正在切换时不允许修改端口，需先关闭代理并等待操作完成；若新本地端口与当前已启用的系统代理地址相同（且不是本程序残留），保存会被阻止并提示更换端口或先关闭原代理。设置以主窗口内的双栏内置页面打开（不另开弹窗），在最小窗口 900×700 下无需滚动即可看到全部选项与底部保存/关闭按钮，并随窗口宽度自适应。
- **键盘与输入**：自绘控件支持 Tab/Shift+Tab 循环与焦点框，Enter 激活当前焦点按钮，消息框支持 Esc 关闭；密码框不允许复制或剪切内容；单行输入会过滤换行与控制字符，粘贴多行文本自动拼接为一行，并支持 emoji 等代理对字符输入。
- **语言与主题**：支持中文/English 与浅色/深色主题；语言点击后立即生效并保存，主题保存后生效。
- **日志与备份上限**：日志文件保留 1–50 个（默认 3）；备份目录保留 1–100 份（默认 5）。超出上限时自动删除最旧的归档或备份。
- **检查更新**：只在手动点击时联网，固定读取 `https://raw.githubusercontent.com/mocssd/PhoneBridgeSwitch/main/update.json`。发现新版本时弹出内置提醒窗口，展示当前版本、最新版本、更新说明、免责声明、GitHub 仓库链接、新版本链接与 SHA-256；不会自动下载或安装。链接只会通过默认浏览器打开 GitHub，且仅允许项目仓库命名空间内的 HTTPS 地址。
- **协议与声明**：程序内可查看中英文《用户许可协议》《隐私政策》《免责声明》《第三方组件与开源许可说明》，当前文本版本为 1.5。

### 日志与数据

- 日志：`%LOCALAPPDATA%\PhoneBridgeSwitch\logs\phone-bridge-switch.log`
- 备份：`%LOCALAPPDATA%\PhoneBridgeSwitch\backups\backup-YYYYMMDD-HHMMSS\`
- 状态与设置：`%LOCALAPPDATA%\PhoneBridgeSwitch\state.cfg`、`settings.ini`
- 内置 ADB 释放目录：`%LOCALAPPDATA%\PhoneBridgeSwitch\adb\37.0.3\`

日志包含启动信息、ADB 释放路径、备份路径、TLS 校验结果与错误信息；单个日志约 2 MB 自动轮转，并按设置的数量上限删除最旧归档。

### 风险提示与免责声明

- 本软件仅用于在您拥有或已获授权的设备上转发本地 HTTP 代理，不提供 VPN、代理服务器、网络节点、订阅或跨境联网通道。
- 使用前请自行判断并遵守您所在地的法律法规及网络运营者规则，不得用于未经授权访问、扫描、干扰他人网络或设备，不得绕过校园网、单位网络或运营商的身份认证、计费、审计与安全管理。
- 本软件按“现状”提供，不附带任何明示或默示担保。在适用法律允许的最大范围内，作者不对使用或无法使用本软件产生的直接、间接、附带、特殊或后果性损失承担责任；依法不得排除或限制的责任不受本条款影响。
- 完整条款以程序内展示的《用户许可协议》《隐私政策》《免责声明》为准；更新前请自行评估风险，必要时自行审计源码或构建。

### 构建与测试

环境要求：Windows x64、Rust 工具链、Windows SDK（`rc.exe`、`signtool.exe`）。

```powershell
cargo test
cargo build --release
Copy-Item .\target\release\PhoneBridgeSwitch.exe .\PhoneBridgeSwitch.exe -Force
pwsh -File .\signing\sign.ps1
```

- `build.rs` 会查找 Windows SDK 的 `rc.exe`，也可通过环境变量 `RC_EXE` 指定。
- `signing\sign.ps1` 使用当前用户证书存储中的自签名证书签名，可通过 `-SignTool`、`SIGNTOOL_EXE` 或 PATH 指定 `signtool.exe`。
- 自签名证书仅在本机受信任，其他电脑可能仍会提示未知发布者；正式分发建议改用可信的公共代码签名证书。
- `cargo test` 当前包含 48 项单元测试，覆盖备份与恢复脚本、内置 ADB 与设备选择、端口占用与冲突检测、代理身份标记与同端口还原、状态/设置解析与旧格式兼容、活动设备/端口恢复、粘贴清洗与代理对组合、消息框键盘导航、TLS 握手校验、更新清单与链接校验等。

### 自动构建与源码获取

每次推送 `main` 或手动触发 `Build` 工作流时，GitHub Actions 会在 Windows 环境自动执行 `cargo test --locked` 和 `cargo build --release --locked`，并上传未签名构建产物：

- 自动构建记录与下载：<https://github.com/mocssd/PhoneBridgeSwitch/actions/workflows/build.yml>
- 每次构建的 `PhoneBridgeSwitch-windows-x64-unsigned` 产物包含 `PhoneBridgeSwitch.exe`、`PhoneBridgeSwitch-source.zip`（当前提交的源码包）和 `SHA256SUMS.txt`。
- 自动构建产物不包含作者代码签名，也不替代 Release 页面中由作者签名的正式版本；下载后请先核对 `SHA256SUMS.txt`，并自行判断是否使用。
- 手动触发构建需要仓库写权限。外部贡献者可在自己的 fork 中运行该工作流，或通过 Issue / Pull Request 参与。
- 自动构建产物默认保留 14 天，过期后可从同一次工作流的源码重新构建。

使用 Git 拉取最新源码并自行构建：

```powershell
git clone https://github.com/mocssd/PhoneBridgeSwitch.git
cd PhoneBridgeSwitch
git pull
cargo test --locked
cargo build --release --locked
```

不安装 Git 时可直接下载最新源码 ZIP：<https://github.com/mocssd/PhoneBridgeSwitch/archive/refs/heads/main.zip>

### 仓库与版本

- 仓库：<https://github.com/mocssd/PhoneBridgeSwitch>
- 发布页：<https://github.com/mocssd/PhoneBridgeSwitch/releases>
- 更新清单：<https://raw.githubusercontent.com/mocssd/PhoneBridgeSwitch/main/update.json>
- 仓库公开可见，允许使用 Git 拉取或下载源码用于查看、审计和本地构建。仓库根目录附带 `LICENSE`（PhoneBridgeSwitch 非商业源码可用许可 1.0）：允许非商业二次开发，须署名并保留原协议，禁止商用，原作者不对二次开发及衍生版本负责。欢迎通过 Issue 反馈问题或提交 Pull Request，作者保留审查、拒绝或删除任何贡献的权利；提交贡献即表示同意作者按本项目条款使用、修改和分发该贡献。

---

## English

PhoneBridgeSwitch is a small Windows desktop utility. It forwards an HTTP proxy running on your phone (Every Proxy) to your PC (default `127.0.0.1:8080`; local and remote ports are configurable in Settings) over USB/ADB, and switches the Windows system proxy on or off with one click.

Current version: **v1.5.1**

### Features

- Uses a bundled ADB binary. No separate platform-tools installation is required.
- Supports multiple ADB devices and remembers the selected serial; if the remembered device is offline, it falls back to the first online device and reports this in the status/log.
- Configurable local and remote forward ports (1024–65535, default 8080), with a local port occupancy check and a clear error on conflict; an existing ADB forward for another device on that local port is never deleted.
- Backs up network settings before enabling the proxy and restores the original system proxy on exit or abnormal termination.
- Performs a one-time upstream TLS handshake check when enabling the proxy. The system proxy is not changed if the check fails.
- While running, checks only ADB, the local forwarding port and system proxy state. It does not periodically probe upstream TLS and does not disable the proxy because of transient network errors.
- Chinese and English UI, light and dark themes, optional local account password, log rotation and backup count limits.
- Runs in the system tray as a single instance. Closing the main window does not stop the proxy.
- Update checks are manual. When a newer version exists, the app shows a built-in notice only; it never downloads, replaces or installs files automatically.

### v1.5.1 What's New and Fixed

**Added**

- Multi-ADB device selection with remembered serial; automatic fallback to the first online device when the remembered device is offline, with a status/log notice.
- Configurable local and remote forwarding ports (1024–65535, default 8080), with local port occupancy checks on enable and without deleting another device's forward on the same port.
- Embedded two-column settings page inside the main window (no oversized standalone dialog), fully visible at 900×700 without scrolling; all visible controls and dialogs are drawn with Rust + GDI, with light/dark themes and matching title bars.
- Instant Chinese/English switching on click (saved immediately; no Save & Close required), preserving unsaved drafts.
- Improved keyboard and input handling: Tab/Shift+Tab focus cycling, Enter to activate buttons, Esc to close message boxes, copy/cut disabled in password fields, single-line paste sanitization and emoji surrogate-pair input.
- Added root `LICENSE` (PhoneBridgeSwitch Non-Commercial Source-Available License 1.0): non-commercial secondary development is permitted with attribution and retained notices; commercial use is prohibited.

**Fixed**

- Fixed residual ghosting, brief main-window disappearance and occasional flashing when closing the update-check message box: removed `WS_EX_COMPOSITED` from the main window and blocking `DwmFlush`/`RDW_UPDATENOW`, disabled per-dialog DWM transitions, and enabled/activated the owner before hiding/destroying a modal message box.
- Fixed disappearing card panels after closing a message box or parent repaint (removed `WS_EX_TRANSPARENT` from panel child windows).
- Fixed custom button captions not repainting after live language switching.
- Fixed proxy residual detection and recovery: added the `applied_local_port` identity marker so same-port user proxies are not misidentified or modified, restored same-port originals verbatim, scoped abnormal-exit cleanup to the active device and port, and preserved the original backup snapshot after a failed restore.
- Fixed port-conflict handling: report a conflict when another device's ADB forward occupies the local port without deleting that forward, and block saving a new local port that conflicts with an enabled system proxy.
- Fixed the overly small release-notes area in the "Update available" dialog: enlarged the notes viewport and compacted the link rows so bilingual release notes display in full, with a self-drawn scrollbar for longer notes.
- Fixed legacy state-file compatibility, proxy restore write ordering, and several English/dark-theme text and layout issues.

### Before You Start

1. On the phone, open Every Proxy and enable **HTTP Proxy** on `0.0.0.0:8080` (if you use another remote port, change the remote port in the app's Settings too).
2. Connect the phone over USB, enable **USB debugging**, and allow debugging authorization on the phone.
3. The phone and PC must be able to reach each other: manual testing confirmed that the PC and phone being on the same Wi-Fi is enough, with no USB tethering required on the phone; ADB forwarding still uses the USB cable. If outbound traffic should go through the phone's VPN, keep the phone VPN enabled.
4. Only the bundled ADB is used. On first launch it is extracted to `%LOCALAPPDATA%\PhoneBridgeSwitch\adb\37.0.3\` and contains `adb.exe`, `AdbWinApi.dll` and `AdbWinUsbApi.dll`. If extraction fails, the app will not search PATH or other folders for `adb.exe`; it reports the error and disables enabling the proxy.

### Proxy Address

The values below are defaults (change the local and remote ports in **Settings → Device & Forwarding**):

- Local proxy: `http://127.0.0.1:8080`
- Host: `127.0.0.1`
- Port: `8080`
- Username/password: leave empty
- Path: local `127.0.0.1:8080` -> USB/ADB -> phone Every Proxy `8080`

The address and path shown in the main window update dynamically with the current port settings.

### Usage

1. Run `PhoneBridgeSwitch.exe`. On first launch, the app displays its EULA, Privacy Policy, Disclaimer and Third-Party Licenses. Confirm the checkbox and confirm again to save acceptance and enter the main window; declining or closing the window exits the app.
2. The main window shows ADB connection, ADB forwarding and Windows system proxy status. While the proxy is off, it refreshes local status every 3 seconds without accessing the internet.
3. Click **Enable Proxy** (开启代理). The app will:
   - back up the current system proxy, hosts file, DNS, routing and WinHTTP settings to `%LOCALAPPDATA%\PhoneBridgeSwitch\backups\backup-YYYYMMDD-HHMMSS\` and generate `restore.cmd` / `restore.ps1`;
   - choose the ADB device from Settings (with multiple devices the remembered serial is preferred; if it is offline, the first online device is used with a notice), check local port occupancy, and create `adb -s <serial> forward tcp:<local_port> tcp:<remote_port>` (default `tcp:8080 tcp:8080`). If another device already forwards from the same local port, enabling fails with a clear error and that forward is left untouched;
   - perform one upstream TLS handshake through the local proxy. The Windows system proxy is changed only if it succeeds; on failure the ADB forward is removed, the system proxy is left unchanged, and an error is shown.
4. Click **Disable Proxy and Restore** (关闭代理并恢复) to restore the previous proxy settings verbatim (even if they happened to use the same address/port), remove the forward created for this session and clear the takeover marker.
5. Closing the main window hides it to the system tray and keeps the proxy running. Double-click the tray icon, or run the app again, to show the window. Use **Exit and Restore Proxy** (退出并恢复代理) in the tray menu to exit completely and restore the original system proxy.

### Configuring Other Applications

To route only a specific application through the proxy without changing the global proxy, configure an HTTP proxy manually in that application:

1. Open the application's settings and locate its network, proxy or connection options.
2. Select **HTTP proxy** or **manual proxy**.
3. Set host/address to `127.0.0.1` and port to the configured local port (default `8080`).
4. Leave username and password empty and save.
5. Fully quit and reopen the application so the settings take effect.

This affects only the selected application. The exact location of proxy settings and whether a restart is required depend on the application.

### Detection and Recovery

- **One-time TLS check on enable**: after creating the ADB forward, the app sends `CONNECT mail.google.com:443` and completes a TLS handshake. The system proxy is applied only on success.
- **Port occupancy check**: before enabling, the app checks the local port. If it is held by another program or by another device's ADB forward (except when the same device already has the identical forward), enabling stops with a message to choose another local port in Settings, and the other forward is never deleted.
- **System-proxy identity marker**: a system proxy is treated as an unrecovered residual only when `state.cfg` explicitly records that this app applied that local port and the current system proxy matches it. A user's own proxy on the same port (for example Clash/v2rayN) is not misidentified or modified. If the original proxy used the same port, disabling restores its original enabled state verbatim.
- **Scoped cleanup**: stopping or restoring only cleans the recorded active device and port. When no residual is confirmed, no ADB forward or system-proxy registry value is touched.
- **Local checks only while running**: every 3 seconds it checks ADB, the configured local/remote forward (`tcp:<local_port>` -> `tcp:<remote_port>`, default `8080`) and the local port. It does not periodically probe upstream TLS and does not disable the proxy automatically.
- **Automatic forward repair**: if the forward is missing or the local port is unreachable, it recreates the forward using the active device serial and the port settings that were applied when the proxy was enabled.
- **Multiple devices**: the remembered ADB device is preferred when online; otherwise the app falls back to the first online device and reports it. Changing device or ports while running requires disabling the proxy first.
- **Respects manual changes**: if the Windows system proxy is changed or disabled manually while running, the app stops managing it and cleans up its own ADB forward.
- **Restore on exit**: exiting from the tray menu restores the original system proxy.
- **Recovery after abnormal exit**: if the process is terminated or the machine loses power, the next launch reads the backup, active-forward data and port marker in `%LOCALAPPDATA%\PhoneBridgeSwitch\state.cfg`, restores the system proxy and removes only the ADB forward for the recorded active device and port (other devices' forwards on the same port are left untouched); legacy state files without active-forward data fall back to port `8080`.
- **Manual recovery**: each backup folder contains `restore.cmd` and `restore.ps1`. Double-click `restore.cmd`, or run from the backup folder:

  ```powershell
  powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\restore.ps1
  ```

  The script stops any running `PhoneBridgeSwitch` process, restores the proxy registry values, refreshes WinINET and requests administrator rights to restore the hosts file. Add `-SkipHosts -NoPause` to restore only the proxy without touching hosts or waiting for a key press.

### Settings

Settings are stored locally in `%LOCALAPPDATA%\PhoneBridgeSwitch\settings.ini` and are never uploaded.

- **Local account**: set a local username and password. The password is stored as a salted SHA-256 hash, never in plain text. A login window is shown on the next launch after a password is set.
- **Device & forwarding**: choose an ADB device from the dropdown (default "Auto (first online device)", with a Refresh button to rescan) or remember a specific serial; the device list loads in the background so the window stays responsive. Change the local and remote ports (1024–65535, both default to 8080); new ports apply the next time the proxy is enabled. Changing ports is blocked while the proxy is enabled or an operation is in progress; disable the proxy and wait first. If a new local port matches the address of an already-enabled system proxy (and that proxy is not this app's residual), saving is blocked with a message to choose another port or disable the original proxy first. Settings opens as an embedded two-column page inside the main window (not a separate dialog); at the minimum 900×700 window all options and the Save/Close buttons are visible without scrolling, and the layout adapts to the window width.
- **Keyboard and input**: custom controls support Tab/Shift+Tab cycling with a focus ring, Enter activates the focused button, and message boxes close with Esc. Password fields reject copy and cut. Single-line fields strip newlines and control characters (pasted multi-line text is joined into one line) and accept surrogate-pair characters such as emoji.
- **Language and theme**: Chinese/English and light/dark themes are supported; language applies and is saved immediately when clicked, while theme applies after saving.
- **Log and backup limits**: keep 1–50 log files (default 3) and 1–100 backup folders (default 5). The oldest archives or backups are removed when a limit is exceeded.
- **Check for updates**: only runs when clicked, reading `https://raw.githubusercontent.com/mocssd/PhoneBridgeSwitch/main/update.json`. When a newer version is found, a built-in notice shows the current and latest versions, release notes, disclaimer, GitHub repository link, new version link and SHA-256. Nothing is downloaded or installed automatically. Links open GitHub in the default browser and are restricted to HTTPS URLs under the project's GitHub namespace.
- **Legal documents**: the app includes Chinese and English versions of its EULA, Privacy Policy, Disclaimer and Third-Party Licenses (version 1.5).

### Logs and Data

- Logs: `%LOCALAPPDATA%\PhoneBridgeSwitch\logs\phone-bridge-switch.log`
- Backups: `%LOCALAPPDATA%\PhoneBridgeSwitch\backups\backup-YYYYMMDD-HHMMSS\`
- State and settings: `%LOCALAPPDATA%\PhoneBridgeSwitch\state.cfg`, `settings.ini`
- Bundled ADB: `%LOCALAPPDATA%\PhoneBridgeSwitch\adb\37.0.3\`

The log records startup details, ADB extraction path, backup path, TLS check results and errors. A log file rotates at about 2 MB, and the oldest archives are deleted according to the configured limit.

### Risk Notice and Disclaimer

- This software only forwards a local HTTP proxy on devices you own or are authorized to use. It does not provide a VPN, proxy server, network nodes, subscriptions or a cross-border network channel.
- You are responsible for determining and complying with the laws and network policies applicable in your location. Do not use the software to access, scan, disrupt or control networks or devices without authorization, or to bypass authentication, billing, auditing or security controls of campus, corporate or carrier networks.
- The software is provided "as is", without warranties of any kind, express or implied. To the maximum extent permitted by law, the author is not liable for direct, indirect, incidental, special or consequential losses arising from use of or inability to use the software. Liability that cannot be excluded or limited by law is not affected.
- The complete terms are the EULA, Privacy Policy and Disclaimer shown in the app. Assess the risks before updating and, if needed, review the source or build it yourself.

### Build and Test

Requirements: Windows x64, Rust toolchain and Windows SDK (`rc.exe`, `signtool.exe`).

```powershell
cargo test
cargo build --release
Copy-Item .\target\release\PhoneBridgeSwitch.exe .\PhoneBridgeSwitch.exe -Force
pwsh -File .\signing\sign.ps1
```

- `build.rs` locates `rc.exe` in the Windows SDK; you can also set `RC_EXE`.
- `signing\sign.ps1` signs with the self-signed certificate in the current user's certificate store. `signtool.exe` can be specified with `-SignTool`, `SIGNTOOL_EXE` or PATH.
- The self-signed certificate is trusted only on the local machine; other computers may still show an unknown publisher warning. Use a trusted public code-signing certificate for public distribution.
- `cargo test` currently contains 48 unit tests covering backups and restore scripts, bundled ADB and device selection, port occupancy and conflict detection, proxy identity markers and same-port restore, settings/device/port parsing and compatibility, active device/port recovery, paste sanitization and surrogate-pair combining, message-box keyboard navigation, TLS handshake verification, update manifest and link validation.

### Automated Builds and Source

On every push to `main` or manual dispatch of the `Build` workflow, GitHub Actions runs `cargo test --locked` and `cargo build --release --locked` on Windows and uploads unsigned artifacts:

- Workflow runs and downloads: <https://github.com/mocssd/PhoneBridgeSwitch/actions/workflows/build.yml>
- Each run's `PhoneBridgeSwitch-windows-x64-unsigned` artifact contains `PhoneBridgeSwitch.exe`, `PhoneBridgeSwitch-source.zip` (source for that commit) and `SHA256SUMS.txt`.
- Automated artifacts are not code-signed by the author and do not replace the signed release on the Releases page. Verify `SHA256SUMS.txt` before use and decide for yourself whether to run them.
- Manual dispatch requires write access to this repository. External contributors can run the workflow in their own fork or participate through Issues and pull requests.
- Artifacts are kept for 14 days by default; after that the same workflow can be re-run from source.

Pull the latest source with Git and build locally:

```powershell
git clone https://github.com/mocssd/PhoneBridgeSwitch.git
cd PhoneBridgeSwitch
git pull
cargo test --locked
cargo build --release --locked
```

Without Git, download the latest source ZIP: <https://github.com/mocssd/PhoneBridgeSwitch/archive/refs/heads/main.zip>

### Repository and Releases

- Repository: <https://github.com/mocssd/PhoneBridgeSwitch>
- Releases: <https://github.com/mocssd/PhoneBridgeSwitch/releases>
- Update manifest: <https://raw.githubusercontent.com/mocssd/PhoneBridgeSwitch/main/update.json>
- The repository is public and source may be pulled with Git or downloaded for review, auditing and local builds. The repository includes a root `LICENSE` file (PhoneBridgeSwitch Non-Commercial Source-Available License 1.0): non-commercial secondary development is permitted with attribution and retained notices; commercial use is prohibited; the original author is not responsible for modifications or derivative versions. Issues and pull requests are welcome. The author may review, reject or remove any contribution, and by submitting a contribution you agree that the author may use, modify and distribute it under this project's terms.