# DesktopClickStats · 桌面双击统计

Windows 桌面上，哪些图标真的经常双击？DesktopClickStats 在系统托盘（System tray）里运行，按图标列出双击次数和上次双击时间，方便你决定哪些快捷方式值得留在桌面。

**Windows x64** · **Rust · 单文件（Single executable）** · **本地存储** · **[MITNC-1.0](LICENSE)**

![桌面图标排行窗口，使用虚构数据展示近 7 天双击次数、累计和上次双击时间](docs/dashboard.png)

*示例截图使用虚构数据生成。程序不会移动、改名或删除桌面文件。*

## 快速开始（Quick start）

适用于 Windows 10 1703 及以上或 Windows 11 的 64 位系统。日常使用无需管理员权限，无需另装 .NET。

1. 下载并解压 [Windows x64 便携包](https://github.com/alittleO/DesktopClickStats/releases/download/v2.0.1/DesktopClickStats-v2.0.1-win-x64.zip)。如果从 1.x 升级，先退出旧版，备份数据目录，再替换主程序。新版无需 `DesktopClickStats.Panel.exe`。
2. 运行 `DesktopClickStats.exe`，在桌面双击图标，切换到“今日”查看次数。
3. 关闭排行窗口后，单击托盘的绿色柱状图图标可重新打开。右键菜单提供暂停、继续、登录时启动、打开数据目录和退出。新安装默认不启用登录自启。

用 `DesktopClickStats.exe --tray` 可以直接进入托盘。再次运行主程序会唤起排行窗口，不会启动第二份统计进程。

## 后台开销（Background resource usage）

- Rust 托盘进程（Tray process）使用 Windows 消息循环等待输入。鼠标移动和滚轮消息会直接返回，只有左键按下且位于原生桌面上时才读取图标名称。
- 桌面清单在启动、恢复统计、打开或刷新排行时读取。平时通过系统通知（Shell notifications）合并处理目录增删和改名，无需按固定间隔遍历桌面。桌面暂时不可用时会稍后重试。
- 排行窗口（Dashboard）由同一程序以 `--panel` 参数在独立进程中打开，采用 Windows 原生控件（Win32 controls），只绘制可见行。关闭窗口后界面进程退出。最小化仍会保留窗口。
- 可在排行窗口关闭后执行 `.\scripts\Measure-Tray.ps1 -Seconds 30`，查看本机平均工作集（Working set）、私有内存（Private bytes）和累计处理器时间（CPU time）。鼠标回报率、桌面变动和系统缓存都会影响结果。

本机实测见[性能对比（Benchmarks）](docs/性能对比.md)，包含常驻占用、排行窗口开销和批量双击识别用时。

## 怎样读排行（Reading the ranking）

| 选项 | 统计口径 |
| --- | --- |
| 今日、近 7 天、近 30 天 | 按本地自然日统计，包含今天。例如近 7 天包括今天及此前 6 天。 |
| 累计 | 从首次运行开始保存的双击记录，不补录安装前的历史。 |
| 搜索 | 按图标显示名筛选，次数合计和条形图随结果更新。 |
| 仅看 30 天未用 | 首次发现已满 30 天，仍在桌面，近 30 个自然日未记录双击。暂停和关机的日期也算在这段时间内。 |
| 已移出 | 当前桌面上没有此名称，历史双击次数仍可查看。 |

程序从 Windows 原始输入（Raw Input）中筛选鼠标左键按下事件，只对原生桌面的图标列表执行命中测试（Hit testing）。两次按下必须命中相同显示名，并满足系统双击时间和距离设置。

- 单击打开模式、键盘回车、开始菜单、任务栏和普通文件夹里的操作不属于统计目标。双击计数不能证明程序启动成功。
- 同名图标共享记录。改名后会按新名字统计，重新使用一个旧名字时会接续已有记录。
- 第三方桌面替代程序、部分触控设备和远程会话可能无法提供匹配的鼠标输入。请先用本机鼠标测试。

## 隐私与恢复（Privacy and recovery）

数据目录为 `%LOCALAPPDATA%\DesktopClickStats`，可从托盘菜单打开。记录内容限于开始时间、图标显示名、首次发现日期、是否仍在桌面、每日次数和最后双击时间。程序不记录鼠标轨迹、文件内容或键盘输入，不联网。暂停后会注销鼠标输入并停止扫描桌面。

| 本地文件（Local file） | 用途 |
| --- | --- |
| `counts.db` | Windows 自带的 SQLite 数据库（Database）。按显示名和自然日累加，使用事务（Transaction）提交，保留每个图标的首次发现日期及是否仍在桌面。 |
| `history.json`、`history.json.bak` | 旧版历史及其备份。打开排行时在内存中与新记录合并，保留原文件。没有使用过旧版时无需这两个文件。 |

备份前请从托盘退出，再复制整个数据目录。旧版主文件损坏且备份有效时，排行组件会保留损坏原件并恢复旧版备份。两份都无效时会报告错误。请勿公开实际数据库、旧版记录或含有私人文件名的截图。

升级前从托盘退出，同时替换两个可执行文件后重新打开即可。移动程序或卸载前先取消“登录时启动”。程序不会自动清除历史。更多操作见[使用说明（User guide）](docs/使用说明.txt)。

## 从源码构建（Build from source）

安装稳定版 Rust（Stable Rust，`x86_64-pc-windows-msvc`）、Visual Studio 的 C++ 桌面开发工具（Desktop development with C++）和 Windows SDK。在仓库根目录打开 PowerShell，首次构建将按依赖锁文件（Cargo.lock）下载依赖。

```powershell
# 运行无界面单元测试并生成发布版
.\build.ps1 -Test

# 在已登录且显示图标的桌面上验证命中与配对，不移动鼠标或打开文件
.\build.ps1 -DesktopTest

# 执行单元测试，生成便携包和 SHA-256 校验文件
.\build.ps1 -Package

# 与对应 .sha256 文件的第一列核对
Get-FileHash .\dist\DesktopClickStats-v2.0.1-win-x64.zip -Algorithm SHA256
```

可执行文件位于 `artifacts`。便携包位于 `dist`，包含主程序、使用说明、项目许可证和第三方许可声明（Third-party notices）。构建脚本不会覆盖正在运行的安装副本。

## 参与开发（Development）

- `src/main.rs` 负责单实例（Single instance）与启动模式，`src/tray.rs` 管理托盘菜单、桌面变化通知与失败重试。
- `src/desktop.rs` 处理鼠标输入、桌面图标识别和双击配对。
- `src/db.rs` 封装系统自带的 SQLite，`src/report.rs` 合并旧版历史并计算时间范围和未使用状态。
- `src/panel.rs` 绘制排行窗口，支持高分屏缩放（DPI scaling）、周期切换和搜索。
- 单元测试（Unit tests）随模块存放。[持续集成（CI）](.github/workflows/windows.yml) 在 Windows 上执行无界面测试并保存便携包。

修改后执行 `cargo fmt --check` 和 `.\build.ps1 -Test`。改动桌面识别后，另执行 `.\build.ps1 -DesktopTest`。发布前同步更新 `Cargo.toml`、`Cargo.lock`、`assets/app.rc` 和 `assets/app.manifest` 中的版本号。

## 许可（License）

自 v2.0.1 起，本项目采用 [MIT + NO CLAUDE License（MITNC-1.0）](LICENSE)。除第 2 条定义的排除方外，使用者可按许可条款使用、修改、分发和商用。再分发时须保留版权声明、许可声明和第 2 条限制。第三方依赖保留各自的许可。
