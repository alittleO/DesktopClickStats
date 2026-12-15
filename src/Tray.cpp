#include "Store.h"
#include <windowsx.h>
#include <shlobj.h>

namespace {
constexpr wchar_t title[] = L"桌面双击统计";
constexpr wchar_t product[] = L"DesktopClickStats";
constexpr wchar_t runKey[] = L"Software\\Microsoft\\Windows\\CurrentVersion\\Run";
constexpr wchar_t windowClass[] = L"DesktopClickStats.Tray.v2";
constexpr UINT trayEvent = WM_APP + 1, changed = WM_APP + 2, show = WM_APP + 3;
// 与 App.cs 对应，仅交换窗口句柄和状态位，不传递文件名或地址。
constexpr UINT attach = WM_APP + 38, refresh = WM_APP + 39, update = WM_APP + 40;
constexpr UINT_PTR rescan = 1, retry = 2, retryIcon = 3;
HWND window, panel;
HANDLE panelProcess;
UINT taskbar;
NOTIFYICONDATAW tray{};
std::wstring folder, executable, startup;
ULONG subscriptions[2]{};
bool active, ready, scanFailed;
Store db;
PairDetector pairDetector;
Names desktop;
struct Pending { std::wstring name, time; };
std::vector<Pending> pending;

std::wstring now() {
    SYSTEMTIME t;
    GetLocalTime(&t);
    wchar_t stamp[32];
    swprintf(stamp, 32, L"%04d-%02d-%02d %02d:%02d:%02d",
             t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    return stamp;
}

bool owns(HWND target) {
    DWORD pid = 0;
    return target && panelProcess && WaitForSingleObject(panelProcess, 0) == WAIT_TIMEOUT &&
        GetWindowThreadProcessId(target, &pid) && pid == GetProcessId(panelProcess);
}

void sendState() {
    if (owns(panel)) PostMessageW(panel, update, (active ? 1 : 0) | (ready ? 2 : 0) |
                                 (!pending.empty() || scanFailed ? 4 : 0), 0);
}

void notify(const wchar_t* text) {
    auto info = tray;
    info.uFlags = NIF_INFO;
    info.dwInfoFlags = NIIF_WARNING;
    lstrcpynW(info.szInfoTitle, title, ARRAYSIZE(info.szInfoTitle));
    lstrcpynW(info.szInfo, text, ARRAYSIZE(info.szInfo));
    Shell_NotifyIconW(NIM_MODIFY, &info);
}

void addTray() {
    if (!Shell_NotifyIconW(NIM_ADD, &tray) && !Shell_NotifyIconW(NIM_MODIFY, &tray))
        SetTimer(window, retryIcon, 5000, nullptr);
    else KillTimer(window, retryIcon);
}

void flush() {
    KillTimer(window, retry);
    size_t written = 0;
    for (const auto& item : pending) {
        if (!db.count(item.name, item.time.c_str())) break;
        ++written;
    }
    pending.erase(pending.begin(), pending.begin() + written);
    if (!pending.empty()) SetTimer(window, retry, 15000, nullptr);
    sendState();
}

void scan() {
    KillTimer(window, rescan);
    if (!active) return;
    Names names;
    bool found = DesktopList(findDesktop()).each(
        [&](VARIANT, const std::wstring& name) { names.push_back(name); });
    if (found) {
        std::sort(names.begin(), names.end());
        if (!ready || names != desktop || scanFailed) {
            scanFailed = !db.inventory(names, now().c_str());
            if (!scanFailed) desktop.swap(names);
        }
    }
    ready = found;
    if (!ready || scanFailed) SetTimer(window, rescan, 30000, nullptr);
    sendState();
}

void listen(int index, int specialFolder) {
    PIDLIST_ABSOLUTE pidl = nullptr;
    if (FAILED(SHGetSpecialFolderLocation(nullptr, specialFolder, &pidl))) return;
    SHChangeNotifyEntry entry{pidl, FALSE};
    // 只订阅两个桌面目录的直接子项，忽略文件内容写入与图标缓存更新。
    constexpr LONG changes = SHCNE_CREATE | SHCNE_DELETE | SHCNE_MKDIR | SHCNE_RMDIR |
                             SHCNE_RENAMEITEM | SHCNE_RENAMEFOLDER;
    subscriptions[index] = SHChangeNotifyRegister(window, SHCNRF_ShellLevel | SHCNRF_InterruptLevel |
        SHCNRF_NewDelivery, changes, changed, 1, &entry);
    CoTaskMemFree(pidl);
}

void watch(bool enabled) {
    for (auto& token : subscriptions) {
        if (token) SHChangeNotifyDeregister(token);
        token = 0;
    }
    if (enabled) {
        listen(0, CSIDL_DESKTOPDIRECTORY);
        listen(1, CSIDL_COMMON_DESKTOPDIRECTORY);
    }
}

bool enable(bool enabled) {
    RAWINPUTDEVICE mouse{1, 2, enabled ? DWORD(RIDEV_INPUTSINK) : DWORD(RIDEV_REMOVE),
                         enabled ? window : nullptr};
    if (!RegisterRawInputDevices(&mouse, 1, sizeof(mouse))) return false;
    active = enabled;
    pairDetector.clear();
    watch(enabled);
    lstrcpynW(tray.szTip, enabled ? title : L"桌面双击统计 · 已暂停", ARRAYSIZE(tray.szTip));
    if (enabled) scan();
    else {
        KillTimer(window, rescan);
        sendState();
    }
    return true;
}

void input(LPARAM data) {
    // 高频路径只读栈上结构。移动、抬起、滚轮都在这里返回，不访问桌面、不写盘。
    RAWINPUT record;
    UINT size = sizeof(record);
    if (GetRawInputData(reinterpret_cast<HRAWINPUT>(data), RID_INPUT, &record, &size,
                        sizeof(RAWINPUTHEADER)) != sizeof(RAWINPUT) || record.header.dwType != RIM_TYPEMOUSE)
        return;
    constexpr USHORT down = RI_MOUSE_LEFT_BUTTON_DOWN | RI_MOUSE_RIGHT_BUTTON_DOWN |
        RI_MOUSE_MIDDLE_BUTTON_DOWN | RI_MOUSE_BUTTON_4_DOWN | RI_MOUSE_BUTTON_5_DOWN;
    USHORT buttons = record.data.mouse.usButtonFlags & down;
    if (!buttons) return;
    if (buttons != RI_MOUSE_LEFT_BUTTON_DOWN) {
        pairDetector.clear();
        return;
    }
    DWORD pos = GetMessagePos();
    POINT point{GET_X_LPARAM(pos), GET_Y_LPARAM(pos)};
    auto name = pairDetector.press(WindowFromPoint(point), point, GetMessageTime());
    if (name.empty()) return;
    if (!std::binary_search(desktop.begin(), desktop.end(), name))
        SetTimer(window, rescan, 750, nullptr);
    auto time = now();
    if (!pending.empty() || !db.count(name, time.c_str())) {
        if (pending.empty()) {
            notify(L"暂时无法保存双击记录，将自动重试。");
            SetTimer(window, retry, 15000, nullptr);
        }
        pending.push_back({name, time});
    }
    sendState();
}

void showPanel() {
    if (panelProcess) {
        if (WaitForSingleObject(panelProcess, 0) == WAIT_TIMEOUT) {
            if (owns(panel)) {
                if (IsIconic(panel)) ShowWindowAsync(panel, SW_RESTORE);
                SetForegroundWindow(panel);
                if (active) scan();
            }
            return;
        }
        CloseHandle(panelProcess);
        panelProcess = nullptr;
        panel = nullptr;
    }
    if (active) scan();
    auto path = executable.substr(0, executable.find_last_of(L'\\') + 1) + L"DesktopClickStats.Panel.exe";
    STARTUPINFOW si{};
    si.cb = sizeof(si);
    PROCESS_INFORMATION pi{};
    auto command = L"\"" + path + L"\" --panel";
    if (!CreateProcessW(path.c_str(), command.data(), nullptr, nullptr, FALSE, 0, nullptr, nullptr, &si, &pi)) {
        notify(L"无法打开排行。请确认同一目录下有 DesktopClickStats.Panel.exe。");
        return;
    }
    panelProcess = pi.hProcess;
    CloseHandle(pi.hThread);
}

void menu() {
    wchar_t current[1024]{};
    DWORD size = sizeof(current);
    bool autoRun = RegGetValueW(HKEY_CURRENT_USER, runKey, product, RRF_RT_REG_SZ, nullptr, current, &size)
        == ERROR_SUCCESS && !_wcsicmp(current, startup.c_str());
    HMENU popup = CreatePopupMenu();
    AppendMenuW(popup, MF_STRING, 1, L"查看排行");
    AppendMenuW(popup, MF_STRING, 2, active ? L"暂停统计" : L"继续统计");
    AppendMenuW(popup, autoRun ? MF_CHECKED : MF_UNCHECKED, 3, L"登录时启动");
    AppendMenuW(popup, MF_STRING, 4, L"打开数据目录");
    AppendMenuW(popup, MF_SEPARATOR, 0, nullptr);
    AppendMenuW(popup, MF_STRING, 5, L"退出");
    POINT p;
    GetCursorPos(&p);
    SetForegroundWindow(window);
    int command = TrackPopupMenu(popup, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, 0, window, nullptr);
    DestroyMenu(popup);
    PostMessageW(window, WM_NULL, 0, 0);
    switch (command) {
    case 1: showPanel(); break;
    case 2:
        if (!enable(!active)) notify(L"切换统计状态失败。");
        Shell_NotifyIconW(NIM_MODIFY, &tray);
        break;
    case 3: {
        auto result = autoRun ? RegDeleteKeyValueW(HKEY_CURRENT_USER, runKey, product) :
            RegSetKeyValueW(HKEY_CURRENT_USER, runKey, product, REG_SZ, startup.c_str(),
                            DWORD((startup.size() + 1) * sizeof(wchar_t)));
        if (result != ERROR_SUCCESS) notify(L"修改登录启动项失败。");
        break;
    }
    case 4: ShellExecuteW(nullptr, L"open", folder.c_str(), nullptr, nullptr, SW_SHOWNORMAL); break;
    case 5: PostMessageW(window, WM_CLOSE, 0, 0); break;
    }
}

LRESULT CALLBACK proc(HWND handle, UINT msg, WPARAM wp, LPARAM lp) {
    switch (msg) {
    case WM_INPUT:
        if (active) input(lp);
        break;
    case changed: {
        PIDLIST_ABSOLUTE* items = nullptr;
        LONG event = 0;
        HANDLE lock = SHChangeNotification_Lock(reinterpret_cast<HANDLE>(wp), DWORD(lp), &items, &event);
        if (lock) SHChangeNotification_Unlock(lock);
        if (active) SetTimer(handle, rescan, 900, nullptr);
        return 0;
    }
    case WM_TIMER:
        if (wp == rescan) scan();
        if (wp == retry) flush();
        if (wp == retryIcon) addTray();
        return 0;
    case trayEvent:
        if (lp == WM_LBUTTONUP) showPanel();
        if (lp == WM_RBUTTONUP) menu();
        return 0;
    case show: showPanel(); return 0;
    case attach:
        if (owns(reinterpret_cast<HWND>(wp))) {
            panel = reinterpret_cast<HWND>(wp);
            sendState();
        }
        return 0;
    case refresh:
        if (owns(reinterpret_cast<HWND>(wp))) {
            if (active) scan();
            else sendState();
        }
        return 0;
    case WM_CLOSE:
        flush();
        if (!pending.empty() && MessageBoxW(nullptr, L"还有未保存的双击记录。仍要退出吗？", title,
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING) != IDYES) return 0;
        DestroyWindow(handle);
        return 0;
    case WM_ENDSESSION:
        if (wp) flush();
        return 0;
    case WM_DESTROY:
        if (owns(panel)) PostMessageW(panel, WM_CLOSE, 0, 0);
        if (active) enable(false);
        Shell_NotifyIconW(NIM_DELETE, &tray);
        PostQuitMessage(0);
        return 0;
    default:
        if (taskbar && msg == taskbar) {
            addTray();
            watch(active);
            if (active) SetTimer(handle, rescan, 1500, nullptr);
            return 0;
        }
    }
    return DefWindowProcW(handle, msg, wp, lp);
}

int run(HINSTANCE instance, bool hidden) {
    wchar_t path[32768];
    DWORD length = GetModuleFileNameW(nullptr, path, ARRAYSIZE(path));
    if (!length || length >= ARRAYSIZE(path)) return 1;
    executable = path;
    startup = L"\"" + executable + L"\" --tray";
    if (FAILED(SHGetFolderPathW(nullptr, CSIDL_LOCAL_APPDATA, nullptr, SHGFP_TYPE_CURRENT, path))) return 1;
    folder = std::wstring(path) + L"\\DesktopClickStats";
    if ((!CreateDirectoryW(folder.c_str(), nullptr) && GetLastError() != ERROR_ALREADY_EXISTS) ||
        !db.open(folder + L"\\counts.db", now().c_str())) {
        MessageBoxW(nullptr, L"无法打开本地统计数据库 counts.db，请检查目录权限和可用空间。", title, MB_ICONERROR);
        return 1;
    }

    WNDCLASSW wc{};
    wc.hInstance = instance;
    wc.lpszClassName = windowClass;
    wc.lpfnWndProc = proc;
    if (!RegisterClassW(&wc)) return 1;
    window = CreateWindowW(windowClass, title, WS_POPUP, 0, 0, 0, 0, nullptr, nullptr, instance, nullptr);
    if (!window) return 1;
    taskbar = RegisterWindowMessageW(L"TaskbarCreated");
    tray.cbSize = sizeof(tray);
    tray.hWnd = window;
    tray.uID = 1;
    tray.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    tray.uCallbackMessage = trayEvent;
    tray.hIcon = LoadIconW(instance, MAKEINTRESOURCEW(1));
    if (!enable(true)) {
        MessageBoxW(nullptr, L"无法注册鼠标输入，统计未启动。", title, MB_ICONERROR);
        return 1;
    }
    addTray();
    if (!hidden) showPanel();
    MSG message;
    while (GetMessageW(&message, nullptr, 0, 0) > 0) {
        TranslateMessage(&message);
        DispatchMessageW(&message);
    }
    if (panelProcess) CloseHandle(panelProcess);
    return 0;
}
}

int WINAPI wWinMain(HINSTANCE instance, HINSTANCE, PWSTR args, int) {
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    bool hidden = !wcscmp(args, L"--tray");
    HANDLE single = CreateMutexW(nullptr, FALSE, L"Local\\DesktopClickStats.Tray.v2");
    if (!single) return 1;
    if (GetLastError() == ERROR_ALREADY_EXISTS) {
        if (!hidden) {
            HWND existing = nullptr;
            for (int attempt = 0; !existing && attempt < 40; ++attempt) {
                existing = FindWindowW(windowClass, nullptr);
                if (!existing) Sleep(50);
            }
            if (existing) PostMessageW(existing, show, 0, 0);
        }
        CloseHandle(single);
        return 0;
    }
    if (FAILED(CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED))) return 1;
    int result = run(instance, hidden);
    CoUninitialize();
    CloseHandle(single);
    return result;
}
