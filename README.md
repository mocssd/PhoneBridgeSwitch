# PhoneBridgeSwitch（手机桥接转发开关）

一个 Windows 单文件小工具：通过 USB / ADB 把手机 Every Proxy 的 HTTP 代理映射到本机，一键开启或关闭 Windows 系统代理，并在退出时恢复原系统代理。开启前会做一次 TLS 握手校验；开启后只检测 ADB 与本地转发环境，不做周期性 TLS 检测，也不会因临时网络抖动自动关闭代理。

当前版本 v1.5.0 内置 `adb.exe` 与配套 DLL，运行时自动释放，无需在目标电脑上单独配置 ADB 环境；带自签名代码签名和嵌入式应用图标。

## 界面显示的代理地址

- 本地转发地址：`http://127.0.0.1:8080`
- IP 地址：`127.0.0.1`
- 端口：`8080`
- 用户名 / 密码：留空
- 转发路径：`本机 127.0.0.1:8080 → ADB/USB → 手机 Every Proxy 8080`

其他软件（例如网易邮箱大师）需要手动走代理时，直接填写以上地址即可。

## 使用前准备

1. 手机打开 **Every Proxy → HTTP Proxy**，确认监听地址为 `0.0.0.0`、端口为 `8080`。
2. 手机用 USB 线连接电脑，开启 **USB 调试**，并在手机上允许本机调试授权。
3. 需要访问 Gmail / Google 时，手机上的 VPN 必须处于开启状态；Every Proxy 自己发起的出站连接会走手机 VPN。
4. ADB 来源：
   - **仅使用程序内置的 ADB**：首次运行自动解压到 `%LOCALAPPDATA%\PhoneBridgeSwitch\adb\37.0.3\`，包含 `adb.exe`、`AdbWinApi.dll`、`AdbWinUsbApi.dll`；
   - 内置 ADB 解压失败时不会查找或运行程序目录、`platform-tools\`、PATH 中的 `adb.exe`；界面和日志会提示错误原因，并禁用开启代理。

## 操作说明

1. 双击 `PhoneBridgeSwitch.exe`。
2. **首次使用**会弹出《用户许可协议》《隐私政策》《免责声明》《第三方开源许可》阅读窗口：必须勾选“请确认你已阅读并同意以上全部协议”，点击“同意并继续”后在二次确认弹窗中选择“是”，同意状态才会保存；点击“不同意并退出”或关闭窗口则程序退出。
3. 同意后程序启动并刷新状态：
   - ADB 设备是否连接；
   - 是否已有 `tcp:8080 → tcp:8080` 转发；
   - 当前 Windows 系统代理状态。
   未开启时每 3 秒只检查一次本地 ADB 设备、ADB 转发与系统代理状态，不探测代理端口或上游 TLS。
4. 点击 **「开启代理」** 后会弹出进度窗口，依次显示：
   - **正在备份当前网络设置…**：把当前系统代理注册表值、`hosts` 文件、DNS/路由/WinHTTP 等网络配置快照备份到  
     `%LOCALAPPDATA%\PhoneBridgeSwitch\backups\backup-YYYYMMDD-HHMMSS\`，同时生成可一键恢复的 `restore.cmd` / `restore.ps1`；
   - **正在检测 ADB 并建立转发…**：检测 ADB 设备 → 建立 `adb forward tcp:8080 tcp:8080`；
   - **正在验证上游 TLS 链路…**：通过本机代理发送 `CONNECT mail.google.com:443` 并完成 TLS 握手；握手成功才写入 Windows 系统代理；握手失败则移除 ADB 转发、不修改系统代理，并弹出失败提示；
   - 进度窗口会显示备份位置；备份成功后主界面“最近备份”也会显示该路径，并可点击 **「打开备份」**。
5. 开启后每 3 秒只检查 ADB、ADB 转发和本机 `127.0.0.1:8080` 端口等本地环境，不做 TLS 检测，也不会自动关闭代理；本地转发异常时会尝试自动重建 ADB 转发。若手机 Every Proxy 或手机 VPN 不可用，请检查手机端，必要时手动点击 **「关闭代理并恢复」**。
6. 点击 **「关闭代理并恢复」**：
   - 恢复开启前的原始 Windows 系统代理设置（含原 ProxyServer / ProxyOverride / PAC）；
   - 移除 `tcp:8080` 的 ADB 转发；
   - 清除 `state.cfg` 的接管标记。
7. **后台托盘运行**：
   - 点击窗口关闭按钮（X）默认只隐藏到系统托盘，代理保持运行，不会退出程序；
   - 双击托盘图标或再次运行 `PhoneBridgeSwitch.exe` 可重新显示主窗口（单实例）；
   - 必须右键托盘图标选择 **「退出并恢复代理」** 才会真正退出，并在退出前恢复原系统代理。

## 设置窗口（v1.1 新增，v1.2–v1.4 持续扩展）

主界面点击 **「设置」** 打开设置窗口（打开期间主界面暂不可操作，关闭或保存后恢复）。设置保存在 `%LOCALAPPDATA%\PhoneBridgeSwitch\settings.ini`，只保存在本机、不会上传。

- **本地账户**：设置本机登录用户名（默认 `admin`）和密码。密码使用随机 16 字节盐 + SHA-256 哈希保存，不保存明文；留空保存表示保持原密码不变；可点击“清除密码”（保存后生效）。**设置密码后，下次启动程序会先显示登录窗口，验证通过才进入主界面；当前已打开的程序不会立刻锁定。** 忘记密码时删除 `settings.ini` 即可恢复默认（用户名 `admin`、无密码）。
- **语言与外观**：中文 / English、浅色 / 深色主题，点击 **「保存并应用」** 后立即生效（主界面、按钮、状态、日志文案、托盘提示随之切换；历史日志保留原文）。
- **存储、日志与更新**（v1.2 新增，v1.3 固定更新源，v1.4 更名为 PhoneBridgeSwitch 并切换仓库地址）：
  - **日志文件上限（含当前日志）**：1–50，默认 3。单个日志达到约 2 MB 时轮转；轮转后若日志文件总数超过上限，自动删除最旧的归档日志。保存设置时如果现有归档数量已超上限，会立即删除多余的最旧归档。
  - **备份保留上限**：1–100，默认 5。每次创建新备份后按目录名中的时间戳保留最新 N 份 `backup-*` 目录，超过上限时从最旧的一份开始删除；保存设置时若现有备份已超上限也会立即清理。不会动 `backups` 目录下非 `backup-*` 的文件/文件夹。
  - 两个上限都会校验为正整数；输入 0、负数、非数字或越界值时会阻止保存、聚焦对应输入框并在底部红字提示。
- **检查更新**（v1.2 新增，v1.3 固定更新源，v1.4 更名并更新固定仓库地址，手动触发）：
  - 主界面运行状态卡片和设置窗口均有 **「检查更新」** 按钮；仅在点击时后台线程联网，不启动自动检查、不后台轮询。检查期间按钮禁用，界面不卡顿。
  - 更新源固定为项目 GitHub 仓库根目录的 `update.json`：`https://raw.githubusercontent.com/mocssd/PhoneBridgeSwitch/main/update.json`。应用内不提供可编辑的更新地址，设置里只显示固定来源说明；旧版 `settings.ini` 中的自定义地址会被忽略，并在下次保存时移除。
  - 固定清单为 JSON，由维护者在发布新版本时同步更新：
    ```json
    {"version":"1.5.0","url":"https://github.com/mocssd/PhoneBridgeSwitch/releases/download/V1.5.0/PhoneBridgeSwitch.exe","notes":"更新说明","sha256":"签名后 exe 的 SHA-256"}
    ```
    版本号按数字段比较（如 `1.10.0` > `1.9.9`，允许 `v` 前缀）；清单中的下载地址只允许指向 `https://github.com/mocssd/PhoneBridgeSwitch/` 下的 HTTPS 地址，防止跳转到站外。
  - 检查到新版本时弹出**内置更新提醒窗口**，显示当前版本、最新版本、更新内容、SHA-256、风险免责声明、GitHub 仓库链接与已构建版本链接；**只提醒、不自动更新**，不会自动下载、替换或安装任何文件。两个 GitHub 链接可直接点击，也可点击“确认并前往 GitHub”后由默认浏览器打开；点击“暂不更新”、关闭按钮或窗口只关闭提醒。弹窗文案中英双语，随当前语言显示，并建议更新前自行拉取源码审计后自行构建，也可选择直接下载作者已构建并签名的版本。已是最新版本或失败时给出提示并写入运行日志。HTTP(S) 请求优先走当前系统代理，失败时自动回退直连；清单大小限制 512 KB。
- **协议与法律声明**：可查看《用户许可协议》《隐私政策》《免责声明》《第三方开源许可》；均为中英双语，随当前语言显示；v1.4 起同步软件名称、GitHub 仓库地址、签名证书与固定更新源说明；法律文本 v1.5（2026-12-21）进一步细化国际适用范围：EULA 适用法保留中国大陆法律为主，同时明确境外用户所在地消费者保护、数据保护、隐私、劳动等强制性规定优先适用，并改为向依法有管辖权的法院起诉；免责声明按中国大陆境内/境外分别列明合规义务，并保留所有法域共同禁止的行为清单。首次使用时会强制弹出完整协议窗口，必须勾选确认并完成二次确认后才能进入主界面。
- 设置窗口为居中弹出的临时对话框（760×870，固定尺寸），关闭 × 或 **「关闭」** 返回主界面；未保存的修改不会生效。

## 窗口与界面说明

- 主窗口可自由调整大小、最大化和最小化，最小内容区域为 900×700（不会缩到挤坏布局；拖拽、双击标题栏、最大化按钮均可用）。
- 主窗口启用了 `WS_CLIPCHILDREN` 和自绘背景重绘，窗口被其他程序遮挡、最小化恢复、从托盘重新唤起或“打开日志/打开备份”切回后，标题、地址、卡片标题等静态文字不会消失。
- **「打开日志」**打开 `%LOCALAPPDATA%\PhoneBridgeSwitch\logs` 文件夹；**「打开备份」**打开最近一次备份文件夹。均通过 `explorer.exe /n,"<目录>"` 启动独立的新资源管理器窗口，不会复用已隐藏的“此电脑”窗口。
- **「复制地址」**把 `http://127.0.0.1:8080` 写入剪贴板并写入运行日志。
- 所有主要按钮（开启、关闭并恢复、重新检测、设置、复制地址、检查更新、打开日志、打开备份）均有悬停、按下视觉反馈。

## 应急恢复脚本

每次开启代理前的备份目录包含：

- `internet-settings.reg`：`HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings` 注册表导出；
- `internet-settings-values.txt`：原始代理字段的可读记录；
- `hosts.backup`：原系统 `hosts` 文件副本；
- `network-config.txt`：`ipconfig /all`、`route print -4`、`netsh winhttp show proxy`、DNS 配置等快照；
- `restore.ps1` / `restore.cmd`：应急恢复脚本及双击入口；
- `README.txt`：备份说明；
- `restore-log.txt`（运行恢复后生成）：恢复过程日志。

恢复方法：双击 `restore.cmd`，或在备份目录运行：

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\restore.ps1
```

脚本会先结束正在运行的 `PhoneBridgeSwitch` 进程，再恢复代理注册表、刷新 WinINET，并请求管理员权限恢复 `hosts`。如只需恢复系统代理，可加 `-SkipHosts -NoPause` 跳过 `hosts` 且不等待按键。

## 检测与恢复逻辑

- **开启前校验一次 TLS**：点击开启代理时，在备份与 ADB 转发完成后发送一次 `CONNECT mail.google.com:443` / TLS ClientHello；握手成功才写入 Windows 系统代理，失败则清理 ADB 转发并提示，不接管系统代理。
- **开启后不检测 TLS、不自动关闭**：运行时每 3 秒只检查 ADB、ADB 转发与本机 127.0.0.1:8080 端口等本地环境；不再周期性探测上游 TLS，也不会因为 TLS 健康检查失败自动关闭代理。
- **开启前 3 秒 ADB 检测**：未开启时每 3 秒只查询 ADB 设备、ADB 转发与 Windows 系统代理状态，不访问外网。
- **本地环境异常自动重建**：开启后若本机转发端口不可连接或转发不存在，会尝试重建 `adb forward tcp:8080 tcp:8080`，但不会自动关闭系统代理。
- **退出自动恢复**：从托盘菜单“退出并恢复代理”退出时恢复原系统代理。
- **异常退出恢复**：若程序被强制结束、断电或崩溃，下次打开时会读取 `%LOCALAPPDATA%\PhoneBridgeSwitch\state.cfg` 中的备份并自动恢复原系统代理。
- **尊重手动修改**：运行中如果你手动关闭或修改了 Windows 系统代理，程序会停止接管、清理自己创建的 ADB 转发，不会覆盖你的手动设置。

## 日志记录

- 运行日志自动写入：`%LOCALAPPDATA%\PhoneBridgeSwitch\logs\phone-bridge-switch.log`
- 日志包含启动信息、ADB 内置释放路径、备份路径、代理验证结果、错误信息；程序崩溃/panic 也会写入 `[PANIC]` 记录。
- 日志单文件超过约 2 MB 自动轮转；日志文件上限可在设置中自定义（默认 3 个含当前日志，范围 1–50），超过上限自动删除最旧的归档日志。
- 主界面“运行日志”区域实时显示本次运行日志，可点击 **「打开日志」** 直接打开日志目录。

## 网易邮箱大师单独设置代理

在网易邮箱大师中：

1. 左下角齿轮 → **代理设置**
2. 选择 **HTTP代理**
3. IP 地址填 `127.0.0.1`
4. 端口填 `8080`
5. 用户名和密码留空，保存
6. 完全退出邮箱大师后重新打开，再添加/登录 Gmail

这样不会使用全局 TUN，其他国内 App 不受影响。

## 文件与构建

- 源码：`PhoneBridgeSwitch/src/main.rs`（Win32 界面/托盘/进度/设置/登录/首次使用协议弹窗/法律查看窗口、主题与重绘）、`PhoneBridgeSwitch/src/backend.rs`（备份、内置 ADB、控制器、日志/备份保留上限清理）、`PhoneBridgeSwitch/src/settings.rs`（设置 INI 持久化、密码哈希、国际化、存储限额）、`PhoneBridgeSwitch/src/legal.rs`（中英双语法律文本）、`PhoneBridgeSwitch/src/update.rs`（手动检查更新：固定仓库清单、WinHTTP 请求、清单解析、版本比较与下载地址校验）
- 内置 ADB 素材：`PhoneBridgeSwitch/vendor/adb/adb.exe`、`AdbWinApi.dll`、`AdbWinUsbApi.dll`（编译时通过 `include_bytes!` 嵌入 exe，运行时只使用这一来源）
- 更新清单：`PhoneBridgeSwitch/update.json`（固定由项目仓库 `main` 分支提供）
- 图标资源：`PhoneBridgeSwitch/assets/app-icon.ico`（多尺寸 16–256）
- 资源脚本：`PhoneBridgeSwitch/app.rc`（应用图标 + 版本信息）
- 构建脚本：`PhoneBridgeSwitch/build.rs`（自动调用 Windows SDK `rc.exe` 编译并嵌入资源）
- 配置：`PhoneBridgeSwitch/Cargo.toml`
- 已编译并签名程序：`PhoneBridgeSwitch.exe`（Windows x64 GUI，带图标，单文件约 9.5 MB，含内置 ADB，v1.5.0）
- 代码签名证书：`signing/PhoneBridgeSwitch-CodeSigning.cer`（本机当前用户自签名证书，RSA 3072 / SHA-256，有效期至 2031-12-19）
- 重新签名脚本：`signing/sign.ps1`
- 状态与备份文件：`%LOCALAPPDATA%\PhoneBridgeSwitch\state.cfg`、`%LOCALAPPDATA%\PhoneBridgeSwitch\backups\`、`%LOCALAPPDATA%\PhoneBridgeSwitch\logs\`、`%LOCALAPPDATA%\PhoneBridgeSwitch\adb\37.0.3\`

在本机 `PhoneBridgeSwitch` 目录重新编译：

```powershell
cargo test
cargo build --release
Copy-Item .\target\release\PhoneBridgeSwitch.exe .\PhoneBridgeSwitch.exe -Force
pwsh -File .\signing\sign.ps1
```

- 构建需要 Windows SDK 的 `rc.exe`；`build.rs` 会依次通过环境变量 `RC_EXE`、`WindowsSdkDir\bin\<版本>\x64\rc.exe`、标准 `C:\Program Files (x86)\Windows Kits\10\bin\<版本>\x64\rc.exe` 或 `C:\Program Files\Windows Kits\10\bin\<版本>\x64\rc.exe` 查找；未安装 SDK 时请设置 `RC_EXE`。
- `signing\sign.ps1` 依次通过 `-SignTool` 参数、环境变量 `SIGNTOOL_EXE`、PATH、`WindowsSdkDir` 或标准 Windows Kits 目录查找 `signtool.exe`；找不到时会给出设置环境变量或安装 SDK 的明确提示，不依赖任何特定开发机盘符。
- 签名证书为本机自签名证书，已加入当前用户的「受信任的根证书颁发机构」和「受信任的发布者」，仅在本机当前用户下显示为有效签名；**自签名不能保证在其他电脑或杀毒软件中避免 SmartScreen/误报**，正式分发需要购买 OV/EV 代码签名证书并做时间戳签名。
- 重新编译会覆盖 exe 并移除旧签名，因此每次替换最终 exe 后需重新运行 `signing\sign.ps1`。

## 单元测试

`cargo test` 覆盖：

- 网络备份必须生成全部预期文件且恢复脚本无未替换占位符；
- 内置 ADB 三个文件均已嵌入；
- SHA-256 已知向量与密码“设置—校验—错误密码拒绝”往返（`settings.rs`）；
- 首次使用协议同意状态默认关闭且可正确持久化（`settings.rs`）；
- 本地转发 TLS ClientHello 构造与 CONNECT 响应解析（`backend.rs`，共 4 项）；
- 更新清单固定仓库地址、下载地址与更新提示链接白名单、版本比较与清单解析（`update.rs`）；内置更新提醒文案（`main.rs`）。