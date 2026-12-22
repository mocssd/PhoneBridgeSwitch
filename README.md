# PhoneBridgeSwitch

[中文](#中文) | [English](#english)

## 中文

PhoneBridgeSwitch（手机桥接转发开关）是一个 Windows 桌面小工具：通过 USB 数据线连接手机，使用 ADB 将手机上 Every Proxy 的 HTTP 代理端口转发到本机 `127.0.0.1:8080`，并一键切换或恢复 Windows 系统代理。

当前版本：**v1.5.0**

### 主要功能

- 使用内置 ADB，无需单独安装或配置平台工具。
- 开启前备份当前网络设置，关闭或异常退出后自动恢复原系统代理。
- 开启代理时做一次上游 TLS 握手校验；校验失败不会接管系统代理。
- 运行期间只检测 ADB、本地转发端口与系统代理状态，不周期性探测上游 TLS，也不会因网络抖动自动关闭代理。
- 支持中英文界面、浅色/深色主题、本地账户密码、日志轮转与备份数量限制。
- 后台托盘运行，单实例；关闭主窗口不退出代理。
- 手动检查更新，发现新版本时仅弹出提醒，不自动下载、替换或安装任何文件。

### 使用前准备

1. 在手机上打开 Every Proxy，进入 **HTTP Proxy**，确认监听地址为 `0.0.0.0`、端口为 `8080`。
2. 用 USB 数据线连接手机与电脑，在手机上开启 **USB 调试**，并允许本机调试授权。
3. 如需通过手机网络访问境外服务，请保持手机端 VPN 开启。Every Proxy 发起的出站连接会使用手机 VPN。
4. ADB 仅使用程序内置版本：首次运行会释放到 `%LOCALAPPDATA%\PhoneBridgeSwitch\adb\37.0.3\`，包含 `adb.exe`、`AdbWinApi.dll`、`AdbWinUsbApi.dll`。释放失败时程序不会调用系统 PATH 或其他目录中的 `adb.exe`，并会提示原因、禁用开启代理。

### 代理地址

- 本地转发地址：`http://127.0.0.1:8080`
- IP 地址：`127.0.0.1`
- 端口：`8080`
- 用户名/密码：留空
- 转发路径：本机 `127.0.0.1:8080` → USB/ADB → 手机 Every Proxy `8080`

### 使用方法

1. 运行 `PhoneBridgeSwitch.exe`。首次启动会显示《用户许可协议》《隐私政策》《免责声明》《第三方开源许可》。勾选确认并再次确认同意后才会保存同意状态并进入主界面；不同意或关闭窗口则退出程序。
2. 主界面会显示 ADB 连接、ADB 转发和 Windows 系统代理状态。未开启代理时每 3 秒刷新一次状态，不访问外网。
3. 点击 **「开启代理」**，程序依次执行：
   - 备份当前系统代理、hosts、DNS、路由与 WinHTTP 配置到 `%LOCALAPPDATA%\PhoneBridgeSwitch\backups\backup-YYYYMMDD-HHMMSS\`，并生成 `restore.cmd` / `restore.ps1`；
   - 检测 ADB 设备并创建 `adb forward tcp:8080 tcp:8080`；
   - 通过本地代理完成一次上游 TLS 握手校验。校验通过后才写入 Windows 系统代理；失败会清理 ADB 转发并提示错误，不修改系统代理。
4. 点击 **「关闭代理并恢复」** 会恢复开启前的系统代理设置、移除 `tcp:8080` 转发并清除接管标记。
5. 点击主窗口关闭按钮（×）默认隐藏到系统托盘，代理继续运行。双击托盘图标或再次运行程序可重新显示主窗口；右键托盘图标选择 **「退出并恢复代理」** 才会完全退出并恢复原系统代理。

### 其他应用设置代理

如果只需让某个应用走该代理，而不是修改系统全局代理，可在目标应用的网络设置中手动配置 HTTP 代理：

1. 打开目标应用的设置，找到网络、代理或连接相关选项。
2. 选择 **HTTP 代理** 或 **手动代理**。
3. 服务器/地址填写 `127.0.0.1`，端口填写 `8080`。
4. 用户名和密码留空，保存设置。
5. 完全退出并重新打开该应用，使代理设置生效。

该方式只影响对应应用，不会修改其他应用的网络设置。不同应用的代理设置位置和生效方式可能不同，请以应用自身的选项为准。

### 检测与恢复

- **开启前一次 TLS 校验**：建立 ADB 转发后发送 `CONNECT mail.google.com:443` 并完成 TLS 握手，成功才启用系统代理。
- **运行时只检查本地环境**：每 3 秒检查 ADB、`tcp:8080` 转发和本机 `8080` 端口，不周期性探测上游 TLS，也不会自动关闭系统代理。
- **自动重建转发**：运行时发现本地转发缺失或端口不可连接，会尝试重新建立 `adb forward tcp:8080 tcp:8080`。
- **尊重手动设置**：如果运行期间手动修改或关闭了 Windows 系统代理，程序会停止接管，并清理自己创建的 ADB 转发。
- **退出恢复**：通过托盘菜单退出时恢复原系统代理。
- **异常退出恢复**：若程序被强制结束或断电，下次启动时会读取 `%LOCALAPPDATA%\PhoneBridgeSwitch\state.cfg` 中的备份信息并尝试恢复原系统代理。
- **手动应急恢复**：每个备份目录均包含 `restore.cmd` 和 `restore.ps1`。双击 `restore.cmd` 即可运行；也可在备份目录执行：

  ```powershell
  powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\restore.ps1
  ```

  恢复脚本会先结束正在运行的 `PhoneBridgeSwitch` 进程，再恢复系统代理注册表、刷新 WinINET，并请求管理员权限恢复 `hosts`。如只需恢复系统代理，可加 `-SkipHosts -NoPause`。

### 设置

设置保存在 `%LOCALAPPDATA%\PhoneBridgeSwitch\settings.ini`，仅保存在本机，不会上传。

- **本地账户**：可设置登录用户名和密码。密码使用随机盐与 SHA-256 哈希保存，不保存明文；设置密码后下次启动会先显示登录窗口。
- **语言与主题**：支持中文/English 与浅色/深色主题，保存后立即生效。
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
- `cargo test` 当前包含 27 项单元测试，覆盖备份与恢复脚本、内置 ADB、设置与密码、TLS 握手校验、更新清单与链接校验等。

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
- 仓库公开可见，允许使用 Git 拉取或下载源码用于查看、审计和本地构建。仓库暂未附带开源许可证文件，默认保留所有权利。欢迎通过 Issue 反馈问题或提交 Pull Request，作者保留审查、拒绝或删除任何贡献的权利；提交贡献即表示同意作者按本项目条款使用、修改和分发该贡献。

---

## English

PhoneBridgeSwitch is a small Windows desktop utility. It forwards an HTTP proxy running on your phone (Every Proxy) to `127.0.0.1:8080` over USB/ADB, and switches the Windows system proxy on or off with one click.

Current version: **v1.5.0**

### Features

- Uses a bundled ADB binary. No separate platform-tools installation is required.
- Backs up network settings before enabling the proxy and restores the original system proxy on exit or abnormal termination.
- Performs a one-time upstream TLS handshake check when enabling the proxy. The system proxy is not changed if the check fails.
- While running, checks only ADB, the local forwarding port and system proxy state. It does not periodically probe upstream TLS and does not disable the proxy because of transient network errors.
- Chinese and English UI, light and dark themes, optional local account password, log rotation and backup count limits.
- Runs in the system tray as a single instance. Closing the main window does not stop the proxy.
- Update checks are manual. When a newer version exists, the app shows a built-in notice only; it never downloads, replaces or installs files automatically.

### Before You Start

1. On the phone, open Every Proxy and enable **HTTP Proxy** on `0.0.0.0:8080`.
2. Connect the phone over USB, enable **USB debugging**, and allow debugging authorization on the phone.
3. If you need access to services through the phone's VPN, keep the VPN enabled. Outbound connections from Every Proxy use the phone's VPN.
4. Only the bundled ADB is used. On first launch it is extracted to `%LOCALAPPDATA%\PhoneBridgeSwitch\adb\37.0.3\` and contains `adb.exe`, `AdbWinApi.dll` and `AdbWinUsbApi.dll`. If extraction fails, the app will not search PATH or other folders for `adb.exe`; it reports the error and disables enabling the proxy.

### Proxy Address

- Local proxy: `http://127.0.0.1:8080`
- Host: `127.0.0.1`
- Port: `8080`
- Username/password: leave empty
- Path: local `127.0.0.1:8080` -> USB/ADB -> phone Every Proxy `8080`

### Usage

1. Run `PhoneBridgeSwitch.exe`. On first launch, the app displays its EULA, Privacy Policy, Disclaimer and Third-Party Licenses. Confirm the checkbox and confirm again to save acceptance and enter the main window; declining or closing the window exits the app.
2. The main window shows ADB connection, ADB forwarding and Windows system proxy status. While the proxy is off, it refreshes local status every 3 seconds without accessing the internet.
3. Click **Enable Proxy** (开启代理). The app will:
   - back up the current system proxy, hosts file, DNS, routing and WinHTTP settings to `%LOCALAPPDATA%\PhoneBridgeSwitch\backups\backup-YYYYMMDD-HHMMSS\` and generate `restore.cmd` / `restore.ps1`;
   - detect the ADB device and create `adb forward tcp:8080 tcp:8080`;
   - perform one upstream TLS handshake through the local proxy. The Windows system proxy is changed only if it succeeds; on failure the ADB forward is removed, the system proxy is left unchanged, and an error is shown.
4. Click **Disable Proxy and Restore** (关闭代理并恢复) to restore the previous proxy settings, remove the `tcp:8080` forward and clear the takeover state.
5. Closing the main window hides it to the system tray and keeps the proxy running. Double-click the tray icon, or run the app again, to show the window. Use **Exit and Restore Proxy** (退出并恢复代理) in the tray menu to exit completely and restore the original system proxy.

### Configuring Other Applications

To route only a specific application through the proxy without changing the global proxy, configure an HTTP proxy manually in that application:

1. Open the application's settings and locate its network, proxy or connection options.
2. Select **HTTP proxy** or **manual proxy**.
3. Set host/address to `127.0.0.1` and port to `8080`.
4. Leave username and password empty and save.
5. Fully quit and reopen the application so the settings take effect.

This affects only the selected application. The exact location of proxy settings and whether a restart is required depend on the application.

### Detection and Recovery

- **One-time TLS check on enable**: after creating the ADB forward, the app sends `CONNECT mail.google.com:443` and completes a TLS handshake. The system proxy is applied only on success.
- **Local checks only while running**: every 3 seconds it checks ADB, the `tcp:8080` forward and local port `8080`. It does not periodically probe upstream TLS and does not disable the proxy automatically.
- **Automatic forward repair**: if the local port is unreachable or the forward is missing, it attempts to recreate `adb forward tcp:8080 tcp:8080`.
- **Respects manual changes**: if the Windows system proxy is changed or disabled manually while running, the app stops managing it and cleans up its own ADB forward.
- **Restore on exit**: exiting from the tray menu restores the original system proxy.
- **Recovery after abnormal exit**: if the process is terminated or the machine loses power, the next launch reads the backup information in `%LOCALAPPDATA%\PhoneBridgeSwitch\state.cfg` and attempts to restore the system proxy.
- **Manual recovery**: each backup folder contains `restore.cmd` and `restore.ps1`. Double-click `restore.cmd`, or run from the backup folder:

  ```powershell
  powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\restore.ps1
  ```

  The script stops any running `PhoneBridgeSwitch` process, restores the proxy registry values, refreshes WinINET and requests administrator rights to restore the hosts file. Add `-SkipHosts -NoPause` to restore only the proxy without touching hosts or waiting for a key press.

### Settings

Settings are stored locally in `%LOCALAPPDATA%\PhoneBridgeSwitch\settings.ini` and are never uploaded.

- **Local account**: set a local username and password. The password is stored as a salted SHA-256 hash, never in plain text. A login window is shown on the next launch after a password is set.
- **Language and theme**: Chinese/English and light/dark themes apply immediately after saving.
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
- `cargo test` currently contains 27 unit tests covering backups and restore scripts, bundled ADB, settings and passwords, TLS handshake verification, update manifest and link validation.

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
- The repository is public and source may be pulled with Git or downloaded for review, auditing and local builds. No open-source license file is currently included; all rights are reserved by default. Issues and pull requests are welcome. The author may review, reject or remove any contribution, and by submitting a contribution you agree that the author may use, modify and distribute it under this project's terms.