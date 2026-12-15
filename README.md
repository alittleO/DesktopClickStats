# DesktopClickStats · 桌面双击统计

Windows 桌面上，哪些图标真的经常双击？DesktopClickStats 在系统托盘（System tray）里运行，按图标列出双击次数和上次双击时间，方便你决定哪些快捷方式值得留在桌面。

**Windows x64** · **轻量托盘** · **本地存储** · **[MIT 许可证（MIT License）](LICENSE)**

![桌面图标排行窗口，使用虚构数据展示近 7 天双击次数、累计和上次双击时间](docs/dashboard.png)

*示例截图使用虚构数据生成。程序不会移动、改名或删除桌面文件。*

## 快速开始（Quick start）

适用于 Windows 10 1703 及以上或 Windows 11，需安装 .NET Framework 4.8 或更高版本。日常使用无需管理员权限。

1. 在仓库的发布页（Releases）下载 `DesktopClickStats-v1.0.0-win-x64.zip`，解压到固定位置。如果尚无发布包，可按下方步骤从源码构建。
2. 将 `DesktopClickStats.exe` 和 `DesktopClickStats.Panel.exe` 放在同一目录，运行 `DesktopClickStats.exe`。双击几个桌面图标，切换到“今日”查看次数。
3. 关闭排行窗口后，单击托盘的绿色柱状图图标可重新打开。右键菜单提供暂停、继续、登录时启动、打开数据目录和退出。新安装默认不启用登录自启。

用 `DesktopClickStats.exe --tray` 可以直接进入托盘。再次运行主程序会唤起排行窗口，不会启动第二份统计进程。

## 后台开销（Background resource usage）

- C++ 托盘进程（Tray process）使用 Windows 消息循环等待输入。鼠标移动和滚轮消息会直接返回，只有左键按下且位于原生桌面上时才读取图标名称。
- 桌面清单在启动、恢复统计、打开或刷新排行时读取。平时通过系统通知（Shell notifications）合并处理目录增删和改名，无需按固定间隔遍历桌面。桌面暂时不可用时会稍后重试。
- 排行窗口（Dashboard）使用独立的 C# 进程。关闭窗口后进程退出，托盘不加载 .NET 运行时。最小化仍会保留窗口。
- 可在排行窗口关闭后执行 `.\scripts\Measure-Tray.ps1 -Seconds 30`，查看本机平均工作集（Working set）、私有内存（Private bytes）和累计处理器时间（CPU time）。鼠标回报率、桌面变动和系统缓存都会影响结果。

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

在仓库根目录打开 Windows PowerShell 5.1 或 PowerShell 7。编译托盘需要 64 位 MinGW-w64 的 `g++.exe`（支持 C++17）和 `windres.exe`。脚本会查找 MSYS2 的 UCRT64 环境和系统路径，也可通过 `-MinGW 'D:\Tools\mingw64\bin'` 指定目录。排行窗口由 Windows 自带的 .NET Framework 编译器构建，无需下载 NuGet 包。

```powershell
# 编译主程序并执行不依赖桌面的单元测试
.\build.ps1 -Test

# 可选，在已登录且显示桌面图标的环境中检查真实图标坐标，模拟配对
.\build.ps1 -DesktopTest

# 用固定的示例名称和次数重新生成截图
.\build.ps1 -Preview

# 执行单元测试，生成便携包和 SHA-256 校验文件
.\build.ps1 -Package
```

两个可执行文件位于 `artifacts`。`dist` 下的发布包只包含托盘、排行组件、使用说明和许可证。用以下命令核对下载文件，结果应与旁边的 `.sha256` 文件第一列一致。

```powershell
Get-FileHash .\dist\DesktopClickStats-v1.0.0-win-x64.zip -Algorithm SHA256
```

## 参与开发（Development）

- `src/Tray.cpp` 和 `src/Desktop.h` 负责托盘菜单、鼠标输入、桌面命中测试及双击配对。
- `src/Store.h` 负责按日写入数据库，`src/Report.cs` 和 `src/History.cs` 负责合并旧版历史与统计各周期的次数。
- `src/App.cs` 和 `src/Panel.cs` 负责显示和刷新排行窗口。
- `tests/` 分离无界面测试、需要交互式桌面的检查和示例截图生成。桌面测试不会点击或打开真实图标。
- [持续集成（CI）](.github/workflows/windows.yml) 在 Windows 上构建、运行无界面测试并保存便携包。发布前同步更新 `src/Stats.rc` 和 `src/AssemblyInfo.cs` 中的版本号。

提交更改前请执行 `.\build.ps1 -Test`。改动输入逻辑后，请在本地检查单击、双击、暂停恢复和非桌面窗口的行为。
