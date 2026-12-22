use crate::settings::is_en;

pub fn legal_title(kind: u8) -> &'static str {
    match (kind, is_en()) {
        (1, false) => "用户许可协议（EULA）",
        (1, true) => "End User License Agreement (EULA)",
        (2, false) => "用户隐私协议",
        (2, true) => "Privacy Policy",
        (3, false) => "免责声明",
        (3, true) => "Disclaimer",
        (4, false) => "第三方组件与开源许可",
        (4, true) => "Third-Party Components & Licenses",
        _ => "",
    }
}

pub fn legal_text(kind: u8) -> &'static str {
    match (kind, is_en()) {
        (1, false) => EULA_ZH,
        (1, true) => EULA_EN,
        (2, false) => PRIVACY_ZH,
        (2, true) => PRIVACY_EN,
        (3, false) => DISCLAIMER_ZH,
        (3, true) => DISCLAIMER_EN,
        (4, false) => THIRD_PARTY_ZH,
        (4, true) => THIRD_PARTY_EN,
        _ => "",
    }
}

const EULA_ZH: &str = r#"PhoneBridgeSwitch 用户许可协议（EULA）

版本：1.5　生效日期：2026-12-21

1. 许可授予
在您遵守本协议的前提下，开发者授予您一项有限的、非独占的、不可转让的许可，允许您在个人设备或经授权的内部环境中安装、运行和使用 PhoneBridgeSwitch，并为调试、兼容或合法合规的本地代理共享目的进行必要配置。若代码仓库中另行附带开源许可证（如 LICENSE 文件），则代码部分的具体授权以该许可证为准。

2. 使用限制
您承诺不会：
（1）将本软件用于任何违反适用法律、法规、规章或网络运营者规则的行为；
（2）未经授权访问、干扰、破坏他人计算机、网络、账号或数据，或绕过网络认证、计费、审计及安全控制；
（3）违反您所在地关于网络访问、代理服务、国际联网、数据保护、制裁或出口管制的适用法律法规；如您位于中国大陆境内，不得利用本软件建立、提供或使用非法国际联网信道，或从事任何规避监管的活动；
（4）移除、篡改本软件的版权、许可、免责声明等权利标识，或冒充开发者/官方版本进行发布、销售或背书；
（5）在未经设备所有人许可的情况下，在他人的电脑或手机上操作 ADB、系统代理、hosts 等配置。

3. 第三方组件与商标
本软件内置或依赖第三方组件，包括 Android SDK Platform-Tools（adb.exe、AdbWinApi.dll、AdbWinUsbApi.dll）、Rust 标准库及 winapi、winreg 等开源 crate。上述组件受其各自许可证约束，详见“第三方组件与开源许可”。Every Proxy、Android、Google、Windows 等名称与商标归各自权利人所有；本软件与上述权利人无任何关联、合作或背书关系。

4. 用户责任
您应自行备份重要数据与网络配置，自行评估使用环境与风险，并对在您的设备上运行本软件及进行代理、ADB、系统代理、hosts 等操作承担全部责任。若您设置本地登录密码，请自行妥善保管；忘记密码时可通过删除本机配置目录中的数据文件重置（将同时清除本软件保存的设置）。

5. 无担保
本软件按“现状”和“可用”基础提供，不附带任何明示或默示保证，包括但不限于适销性、特定用途适用性、不侵权、无错误、不中断或与第三方软硬件兼容的保证。

6. 责任限制
在适用法律允许的最大范围内，开发者不对因使用或无法使用本软件产生的任何直接、间接、附带、特殊、惩罚性或后果性损害承担责任，包括但不限于数据丢失、配置损坏、网络中断、设备故障、账号受限、利润损失或第三方索赔。在法律未禁止的范围内，开发者的累计责任不超过您为获得本软件而实际支付的金额（免费使用则为人民币 0 元）。若适用法律不允许上述排除或限制，则以法律强制规定为准。

7. 终止
如您违反本协议任何条款，本许可自动终止。终止后您应停止使用本软件并删除全部副本。终止不影响违约前已产生的责任。

8. 适用法律与争议解决
本协议适用中华人民共和国大陆地区法律（为本协议之目的，不包括香港特别行政区、澳门特别行政区及台湾地区法律，并排除冲突规范），但您惯常居住地或营业地法律中关于消费者保护、数据保护、隐私、劳动及其他不得通过合同排除或限制的强制性规定，在该等强制性规定适用的范围内优先适用。因本协议或本软件产生的争议，双方应先友好协商；协商不成的，任何一方均可向依法有管辖权的法院提起诉讼。本条不排除或限制您依据强制性法律规定向有管辖权的法院寻求救济的权利。

9. 其他
本协议任何条款被认定无效或不可执行，不影响其余条款的效力。开发者可能随版本更新调整本协议，更新后的文本随新版本提供；如您继续使用，视为接受更新后的条款。如您不同意本协议，请停止使用并删除本软件。

10. 提示
本协议不构成法律意见；如涉及商业发布、公开分发或跨境服务，请在使用或分发前咨询专业律师。"#;

const EULA_EN: &str = r#"PhoneBridgeSwitch End User License Agreement (EULA)

Version: 1.5  Effective date: 2026-12-21

1. License Grant
Subject to your compliance with this Agreement, the developer grants you a limited, non-exclusive, non-transferable license to install, run and use PhoneBridgeSwitch on your personal devices or in an authorized internal environment, and to configure it for debugging, compatibility testing, or lawful local proxy sharing. Where the source repository includes an open-source license (such as a LICENSE file), the license terms of that file govern the source code.

2. Restrictions
You agree not to:
(1) use the Software in violation of applicable laws, regulations, rules or network operator policies;
(2) access, disrupt or damage computers, networks, accounts or data without authorization, or bypass network authentication, billing, auditing or security controls;
(3) violate applicable laws or regulations of your location concerning network access, proxy services, international networking, data protection, sanctions or export controls; if you are located in mainland China, you must not use the Software to establish, provide or use unlawful international network channels or to evade regulatory supervision;
(4) remove or alter copyright, license or disclaimer notices, or publish, sell or endorse the Software as an official or developer-authorized product;
(5) operate ADB, system proxy or hosts settings on any computer or phone without the owner's permission.

3. Third-Party Components and Trademarks
The Software bundles or depends on third-party components, including Android SDK Platform-Tools (adb.exe, AdbWinApi.dll, AdbWinUsbApi.dll), the Rust standard library, and open-source crates such as winapi and winreg. Those components are governed by their respective licenses as described in the Third-Party Components & Licenses document. Every Proxy, Android, Google, Windows and other names or trademarks belong to their respective owners. The Software is not affiliated with, sponsored by or endorsed by any of them.

4. User Responsibilities
You are responsible for backing up important data and network settings, evaluating your environment and risks, and for all operations performed with the Software on your devices, including proxy, ADB, system proxy and hosts operations. If you configure a local login password, you must keep it safe. If you forget it, you may reset the Software by deleting its local settings file, which will also erase saved settings.

5. No Warranty
THE SOFTWARE IS PROVIDED "AS IS" AND "AS AVAILABLE", WITHOUT ANY EXPRESS OR IMPLIED WARRANTY, INCLUDING WITHOUT LIMITATION WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE, NON-INFRINGEMENT, ERROR-FREE OR UNINTERRUPTED OPERATION, OR COMPATIBILITY WITH THIRD-PARTY HARDWARE OR SOFTWARE.

6. Limitation of Liability
TO THE MAXIMUM EXTENT PERMITTED BY APPLICABLE LAW, THE DEVELOPER SHALL NOT BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, PUNITIVE OR CONSEQUENTIAL DAMAGES ARISING OUT OF OR IN CONNECTION WITH THE SOFTWARE, INCLUDING LOSS OF DATA, CORRUPTED SETTINGS, NETWORK OUTAGES, DEVICE FAILURE, ACCOUNT RESTRICTIONS, LOST PROFITS OR THIRD-PARTY CLAIMS. TO THE EXTENT NOT PROHIBITED BY LAW, THE DEVELOPER'S AGGREGATE LIABILITY SHALL NOT EXCEED THE AMOUNT YOU ACTUALLY PAID FOR THE SOFTWARE (ZERO IF PROVIDED FREE OF CHARGE). MANDATORY PROVISIONS OF APPLICABLE LAW PREVAIL WHERE THEY CANNOT BE EXCLUDED.

7. Termination
This license terminates automatically if you breach any term of this Agreement. Upon termination you must stop using the Software and delete all copies. Termination does not affect liability accrued before the breach.

8. Governing Law and Disputes
This Agreement is governed by the laws of the mainland region of the People's Republic of China (excluding, for purposes of this Agreement, the laws of Hong Kong SAR, Macao SAR and Taiwan, and excluding conflict-of-law rules), except that mandatory provisions of the law of your habitual residence or place of business concerning consumer protection, data protection, privacy, employment or other matters that cannot be excluded or limited by contract shall prevail to the extent they apply. Disputes shall first be resolved through friendly negotiation; failing that, either party may bring an action before a court of competent jurisdiction. Nothing in this section excludes or limits any right you may have to seek relief from a court of competent jurisdiction under mandatory law.

9. Miscellaneous
If any provision is held invalid or unenforceable, the remaining provisions remain in effect. The developer may update this Agreement with new versions; continued use after an update constitutes acceptance. If you do not agree, stop using the Software and delete it.

10. Notice
This Agreement is not legal advice. If you intend to distribute the Software commercially, make it publicly available or operate it across borders, consult a qualified lawyer first."#;

const PRIVACY_ZH: &str = r#"PhoneBridgeSwitch 用户隐私协议

版本：1.5　生效日期：2026-12-21

1. 概述
PhoneBridgeSwitch 是一款在您的 Windows 电脑上运行的本地网络辅助工具，用于通过 USB/ADB 将本机端口转发到手机上的 HTTP 代理，并按需切换 Windows 系统代理。我们高度重视您的隐私：本软件不设服务器账号体系，不收集、不上传、不出售您的个人信息，也不包含广告 SDK 或行为统计 SDK。

2. 我们不收集的信息
本软件不会向开发者或任何第三方服务器传输以下信息：您的姓名、手机号、邮箱、设备标识、浏览记录、代理访问内容、登录凭据、IP 地址或位置信息。软件内没有遥测、埋点、崩溃上报，也不会在后台自动发起更新请求。仅当您主动点击“检查更新”时，软件才会访问本项目固定 GitHub 仓库中的更新清单（`https://raw.githubusercontent.com/mocssd/PhoneBridgeSwitch/main/update.json`），读取版本号与更新说明；该请求不会上传您的设置、日志或备份。与访问普通网页相同，目标服务器（GitHub）可能看到您的 IP 地址及常规 HTTP 请求信息。更新源由软件固定指向项目仓库，设置中不提供自定义地址。访问 Google、X 等第三方网站时，相关数据由您与第三方服务及您的网络运营商直接处理，不经过开发者服务器。

3. 仅保存在本机的数据
为完成工具功能与您的设置，以下数据仅保存在您本机的 `%LOCALAPPDATA%\PhoneBridgeSwitch` 目录中，不会自动上传：
（1）`settings.ini`：界面语言、浅色/深色主题、本地用户名、加盐哈希后的密码（不保存明文密码）、协议确认状态、日志/备份保留上限；
（2）`logs\phone-bridge-switch.log`：运行日志，可能包含时间、设备序列号（ADB 序列号）、代理与端口状态、本机文件路径、错误信息等；
（3）`backups\backup-时间戳\`：开启代理时生成的网络配置备份，可能包含系统代理注册表设置、hosts 文件、DNS/路由/WinHTTP 快照等；
（4）`adb\`：从程序内置资源解压的 ADB 可执行文件及 DLL 缓存；
（5）`state.cfg`：本软件是否已开启代理及恢复所需的原始代理状态记录。

4. 数据的使用与保存期限
上述数据仅用于在您的设备上实现代理转发、自动恢复、故障排查和界面个性化。日志超过约 2 MB 时自动轮转；默认保留 3 个日志文件（含当前日志）与 5 份备份，您可在设置中自定义日志文件上限（1–50）与备份保留上限（1–100）；超过上限时自动删除最旧的归档日志或最旧的备份目录。备份仅在您主动开启代理时生成；您也可随时手动删除。密码采用随机盐加 SHA-256 哈希后存储，仅用于本机启动时校验本地登录，无法还原为明文。

5. 数据共享、转让与公开披露
我们不会共享、转让或公开披露您的本地数据，除非获得您的明确同意或法律法规强制要求。您主动将日志、备份、仓库或截图分享给他人或公开上传时，请自行检查并脱敏其中的设备序列号、路径、网络配置等敏感信息。

6. 您的权利与删除方式
您可以随时在设置中修改用户名、密码、语言、主题、日志/备份保留上限；可关闭并退出本软件；可删除 `%LOCALAPPDATA%\PhoneBridgeSwitch` 整个目录以清除日志、备份、ADB 缓存与本地配置（删除前请确认代理已恢复、重要备份已另行保存）。删除配置目录后将恢复默认设置并取消本地登录密码。

7. 未成年人保护
若您为未满 14 周岁的未成年人，请在监护人陪同下阅读本协议并在监护人同意和指导下使用本软件。

8. 信息安全
本软件采用本地存储并尽量减少敏感数据落盘，但任何设备都不存在绝对安全。请妥善保护您的 Windows 账号、锁屏与磁盘访问权限，不要在不可信电脑上保存密码或网络备份。

9. 协议更新
本协议可能随版本更新而调整，更新后的文本将在“设置—协议与法律声明”中提供。重大变更将在新版本说明中提示；继续使用即视为接受更新后的文本。

10. 联系我们
如对本协议或本软件有疑问，可通过项目代码仓库的 Issue 渠道反馈（请勿在公开 Issue 中粘贴个人日志、设备序列号或网络配置）。"#;

const PRIVACY_EN: &str = r#"PhoneBridgeSwitch Privacy Policy

Version: 1.5  Effective date: 2026-12-21

1. Overview
PhoneBridgeSwitch is a local network utility for Windows that forwards a local port over USB/ADB to an HTTP proxy running on your phone and switches the Windows system proxy when requested. We respect your privacy. The Software has no server-side account system, does not collect, upload or sell personal information, and contains no advertising or analytics SDKs.

2. Information We Do Not Collect
The Software does not transmit to the developer or any third-party server: your name, phone number, email, device identifiers, browsing history, proxied content, login credentials, IP address or location. There is no telemetry, tracking, crash reporting or automatic background update request. Only when you explicitly click “Check update” does the Software contact the fixed update manifest in this project's GitHub repository (`https://raw.githubusercontent.com/mocssd/PhoneBridgeSwitch/main/update.json`) to read the version number and release notes. That request does not upload your settings, logs or backups. As with any ordinary web request, the target server (GitHub) may see your IP address and standard HTTP request information. The update source is fixed to the project repository; Settings does not allow custom URLs. When you access third-party sites such as Google or X, data is handled directly between you, those third parties and your network operator, not through any developer server.

3. Data Stored Only on Your Device
To provide functionality and remember your settings, the following data is stored locally under `%LOCALAPPDATA%\PhoneBridgeSwitch` and is not uploaded automatically:
(1) `settings.ini`: UI language, light/dark theme, local username, salted password hash (never plaintext), legal acceptance state, log/backup retention limits;
(2) `logs\phone-bridge-switch.log`: runtime logs that may contain timestamps, ADB device serial numbers, proxy/port status, local paths and error messages;
(3) `backups\backup-<timestamp>\`: network configuration backups created when you enable the proxy, which may contain system proxy registry values, the hosts file, DNS/route/WinHTTP snapshots;
(4) `adb\`: cached ADB executable and DLLs extracted from bundled resources;
(5) `state.cfg`: whether the proxy is enabled and the original proxy settings needed for recovery.

4. Use and Retention
The data above is used solely on your device for proxy forwarding, automatic recovery, troubleshooting and UI personalization. Logs rotate at about 2 MB. By default, up to 3 log files (including the active log) and 5 backups are kept; you can customize the log file limit (1–50) and backup limit (1–100) in Settings. When a limit is exceeded, the oldest archive log or oldest backup folder is deleted automatically. Backups are created only when you enable the proxy; you may also delete them at any time. Your password is stored as a salted SHA-256 hash for local unlock verification only and cannot be reversed to plaintext.

5. Sharing, Transfer and Disclosure
We do not share, transfer or disclose local data except with your explicit consent or as required by law. If you share logs, backups, the repository or screenshots publicly, review and redact device serials, paths and network configuration first.

6. Your Choices and Deletion
You may change your username, password, language, theme, log/backup retention limits in Settings, exit the Software, or delete the whole `%LOCALAPPDATA%\PhoneBridgeSwitch` directory to remove logs, backups, ADB cache and local settings (make sure the proxy is restored and keep any backup you need first). Deleting the settings directory restores defaults and removes the local login password.

7. Minors
If you are under 14, please read this policy with your guardian and use the Software only with their consent and guidance.

8. Security
The Software stores data locally and minimizes sensitive persistence, but no device is absolutely secure. Protect your Windows account, lock screen and disk access; do not save passwords or network backups on untrusted computers.

9. Changes
This policy may be updated with new versions and the latest text is available under Settings — Legal & Agreements. Material changes will be noted in release notes; continued use constitutes acceptance.

10. Contact
For questions, use the project repository's Issue tracker (do not paste personal logs, device serials or network configuration in public issues)."#;

const DISCLAIMER_ZH: &str = r#"PhoneBridgeSwitch 免责声明

版本：1.5　生效日期：2026-12-21

1. 工具性质
本软件是一款本地网络辅助工具，仅用于通过 USB/ADB 在本机与您已获授权的手机之间转发 HTTP 代理端口，并辅助切换/恢复 Windows 系统代理。本软件不提供 VPN 服务、不提供代理服务器、网络节点、订阅或任何跨境联网通道，不包含加密伪装、流量混淆或绕过网络监管的专门功能。

2. 合法合规使用
您应自行判断并遵守适用于您本人及您所在地的全部法律、法规、监管要求和网络运营者规则；不同国家和地区的要求可能不同，包括但不限于：
（1）如您位于中国大陆境内，应遵守《中华人民共和国网络安全法》《中华人民共和国数据安全法》《中华人民共和国个人信息保护法》《计算机信息网络国际联网管理暂行规定》等适用法律法规，不得利用本软件擅自建立、使用非法国际联网信道或从事其他规避监管的行为；
（2）如您位于中国大陆境外，应遵守当地关于网络访问、代理服务、数据保护、隐私、计算机使用、制裁及出口管制的适用法律法规，不得以违反当地法律或侵犯第三方合法权益的方式使用本软件；
（3）在任何法域，您均不得利用本软件：
　　• 未经授权访问、扫描、干扰、控制他人网络、系统、设备或数据；
　　• 绕过校园网、单位网络或运营商的身份认证、计费、审计与安全管理；
　　• 从事网络攻击、传播恶意程序、侵犯他人隐私或知识产权等违法活动。
在单位、学校或其他受管网络中，请先取得网络管理方许可。

3. 使用风险自担
本软件会修改 Windows 系统代理设置，并可能通过 ADB 建立端口转发、读取网络配置、备份 hosts 等。尽管软件提供自动备份、校验与应急恢复脚本（restore.cmd / restore.ps1），但不保证在所有系统环境、权限状态、安全软件或第三方软件冲突下都能完整恢复。您应在使用前自行备份重要数据并确认恢复方法，因使用本软件导致的网络中断、配置异常、数据丢失、设备故障、账号受限、第三方索赔或其他损失，由您自行承担。

4. 第三方服务与内容
手机端 Every Proxy、VPN、运营商网络及您访问的网站/服务均由第三方提供，其可用性、安全性、合法性及条款由第三方负责。本软件不对第三方服务的中断、变更、封锁、数据或内容承担责任，也不对任何第三方商标主张权利。

5. 责任限制
在适用法律允许的最大范围内，开发者不对因使用或无法使用本软件产生的任何直接或间接损失承担责任。本软件按“现状”提供，不附带任何明示或默示担保。若适用法律不允许部分免责，则以法律规定为准。

6. 用户独立承担责任
您应独立判断使用场景的合法性，并独立承担因使用、修改或分发本软件产生的法律责任。开发者不鼓励、不授权也不参与任何违法或侵权用途；任何个人或组织不得以开发者名义作出承诺或宣传。

7. 其他
本免责声明不构成法律意见，也不能排除或减轻依法不得排除的责任。如您不同意本声明，请立即停止使用并删除本软件。"#;

const DISCLAIMER_EN: &str = r#"PhoneBridgeSwitch Disclaimer

Version: 1.5  Effective date: 2026-12-21

1. Nature of the Tool
This Software is a local network utility that only forwards an HTTP proxy port between your own Windows PC and an authorized phone over USB/ADB, and helps switch/recover the Windows system proxy. It does not provide a VPN service, proxy server, network nodes, subscriptions or any cross-border network channel, and contains no dedicated encryption obfuscation, traffic masquerading or regulatory-evasion features.

2. Lawful and Compliant Use
You must independently determine and comply with all laws, regulations, regulatory requirements and network operator policies applicable to you and your location; requirements vary by country or region, including without limitation:
(1) if you are located in mainland China, you must comply with the Cybersecurity Law of the People's Republic of China, the Data Security Law, the Personal Information Protection Law, the provisions on the administration of international networking of computer information networks and other applicable laws and regulations, and must not use the Software to establish or use unlawful international network channels or to evade regulatory supervision;
(2) if you are located outside mainland China, you must comply with applicable local laws and regulations concerning network access, proxy services, data protection, privacy, computer use, sanctions and export controls, and must not use the Software in violation of local law or the lawful rights of third parties;
(3) in any jurisdiction, you must not use the Software to:
    - access, scan, disrupt or control networks, systems, devices or data without authorization;
    - bypass authentication, billing, auditing or security management of campus, corporate or carrier networks;
    - conduct network attacks, distribute malware, or infringe privacy or intellectual property rights.
In managed networks (workplace, school, etc.), obtain permission from the network administrator first.

3. Assumption of Risk
The Software modifies Windows system proxy settings and may create ADB port forwards, read network configuration and back up the hosts file. Although it provides automatic backups, verification and emergency restore scripts (restore.cmd / restore.ps1), full recovery is not guaranteed under every OS configuration, permission state, security software or third-party conflict. Back up important data and verify recovery before use. You bear all risk for network outages, configuration errors, data loss, device faults, account restrictions, third-party claims or other losses resulting from use of the Software.

4. Third-Party Services and Content
Every Proxy, VPNs, carrier networks and websites/services you access are provided by third parties, who are responsible for their availability, security, legality and terms. The Software is not responsible for third-party interruption, changes, blocking, data or content, and claims no rights in third-party trademarks.

5. Limitation of Liability
To the maximum extent permitted by applicable law, the developer is not liable for any direct or indirect loss arising from use of or inability to use the Software. The Software is provided "AS IS" without express or implied warranties. Mandatory legal provisions prevail where partial exclusions are not permitted.

6. User Responsibility
You must independently assess the legality of your use case and bear any legal responsibility arising from use, modification or distribution of the Software. The developer does not encourage, authorize or participate in any unlawful or infringing use, and no person or organization may make commitments or promotions in the developer's name.

7. Miscellaneous
This Disclaimer is not legal advice and does not exclude or limit liability that cannot be excluded by law. If you do not agree, stop using the Software and delete it immediately."#;

const THIRD_PARTY_ZH: &str = r#"PhoneBridgeSwitch 第三方组件与开源许可说明

版本：1.5　生效日期：2026-12-21

本软件在开发和分发过程中使用了以下第三方组件与开源软件。各组件的版权与许可归其各自作者所有；本说明不改变其原始许可条款。

1. Android SDK Platform-Tools（内置）
包含文件：vendor/adb/adb.exe、AdbWinApi.dll、AdbWinUsbApi.dll（运行时解压至本机应用数据目录）。
来源：Google LLC / Android Open Source Project。
许可说明：adb 源代码主要采用 Apache License 2.0；Android SDK Platform-Tools 预编译包的下载与再分发受 Android SDK Terms of Service 约束（https://developer.android.com/studio/terms）。本软件未修改上述二进制文件，仅将其作为本地 USB 调试与端口转发工具随附。使用或再分发本软件时，请同时遵守上述条款。

2. Rust 标准库与 Cargo
许可：MIT License 或 Apache License 2.0（双许可）。

3. winapi（0.3.9）
用途：调用 Windows Win32 API（窗口、GDI、Shell、注册表等）。
许可：MIT License 或 Apache License 2.0。

4. winreg（0.52）
用途：读写 Windows 注册表。
许可：MIT License 或 Apache License 2.0。

5. 其他名称与商标
Every Proxy、Android、Google、X、Windows 等名称、图标和商标归其各自权利人所有。本软件与上述权利人不存在隶属、合作、赞助或背书关系；文档中提及仅用于说明兼容性或功能用途，不表示任何官方认可。

6. 图标与界面素材
本软件应用图标与界面视觉素材为本项目原创或已获合法授权使用；未经许可不得单独提取用于冒充官方版本或误导性宣传。

7. 许可文本获取
各开源组件的完整许可文本可在其官方仓库或发行包中查阅。若您再分发本软件或其修改版本，请保留本说明以及相关组件的版权与许可声明，并遵守对应许可证的署名、免责与源码提供要求。"#;

const THIRD_PARTY_EN: &str = r#"PhoneBridgeSwitch Third-Party Components & Licenses

Version: 1.5  Effective date: 2026-12-21

This Software uses the following third-party and open-source components. Copyright and license rights remain with their respective authors; this notice does not modify their original terms.

1. Android SDK Platform-Tools (bundled)
Files: vendor/adb/adb.exe, AdbWinApi.dll, AdbWinUsbApi.dll (extracted at runtime into local app data).
Source: Google LLC / Android Open Source Project.
License notes: adb source code is primarily licensed under Apache License 2.0; prebuilt Android SDK Platform-Tools binaries are downloaded and redistributed subject to the Android SDK Terms of Service (https://developer.android.com/studio/terms). The binaries are bundled unmodified as a local USB debugging and port forwarding helper. Use and redistribution of this Software must also comply with those terms.

2. Rust Standard Library and Cargo
License: MIT License or Apache License 2.0 (dual-licensed).

3. winapi (0.3.9)
Purpose: Windows Win32 API bindings (windows, GDI, Shell, registry, etc.).
License: MIT License or Apache License 2.0.

4. winreg (0.52)
Purpose: Windows registry access.
License: MIT License or Apache License 2.0.

5. Other Names and Trademarks
Every Proxy, Android, Google, X, Windows and other names, icons and trademarks belong to their respective owners. This Software is not affiliated with, partnered with, sponsored by or endorsed by them; references are solely for compatibility or functional description.

6. Icons and UI Assets
The application icon and UI visual assets are original or lawfully licensed for this project and may not be extracted to impersonate an official release or for misleading promotion.

7. Obtaining License Texts
Full license texts are available in each component's official repository or distribution. If you redistribute this Software or a modified version, retain this notice and the copyright/license notices of the relevant components, and comply with attribution, warranty-disclaimer and source-offer requirements."#;