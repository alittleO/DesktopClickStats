use crate::{
    db::Db,
    desktop::{self, Pair},
    directory, now, wide,
};
use std::{
    cell::RefCell,
    collections::VecDeque,
    process::{Child, Command},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    System::{Com::CoTaskMemFree, LibraryLoader::GetModuleHandleW, Registry::*},
    UI::{Shell::*, WindowsAndMessaging::*},
};

// 沿用原来的单实例标识，防止升级时新旧两份程序同时写入。
pub const CLASS: &str = "DesktopClickStats.Tray.v2";
pub const SHOW: u32 = WM_APP + 3;
pub const ATTACH: u32 = WM_APP + 38;
pub const RELOAD: u32 = WM_APP + 39;
pub const UPDATE: u32 = WM_APP + 40;
const ICON: u32 = WM_APP + 1;
const CHANGED: u32 = WM_APP + 2;
const SCAN: usize = 1;
const FLUSH: usize = 2;
const RESTORE: usize = 3;
const TITLE: &str = "桌面双击统计";
const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE: &str = "DesktopClickStats";

fn copy(dst: &mut [u16], s: &str) {
    dst.fill(0);
    let limit = dst.len() - 1;
    for (target, c) in dst.iter_mut().take(limit).zip(s.encode_utf16()) {
        *target = c;
    }
}
fn startup_command() -> String {
    format!("\"{}\" --tray", std::env::current_exe().unwrap().display())
}
fn startup() -> bool {
    unsafe {
        let mut buf = [0u16; 1024];
        let mut size = size_of_val(&buf) as u32;
        if RegGetValueW(
            HKEY_CURRENT_USER,
            wide(KEY).as_ptr(),
            wide(VALUE).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            buf.as_mut_ptr().cast(),
            &mut size,
        ) != 0
        {
            return false;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..end]).eq_ignore_ascii_case(&startup_command())
    }
}
// 只响应用户主动选择菜单项，从不在初始化中改动启动设置。
fn set_startup(on: bool) -> bool {
    unsafe {
        let key = wide(KEY);
        let name = wide(VALUE);
        let command = wide(&startup_command());
        let code = if on {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                command.as_ptr().cast(),
                (command.len() * 2) as u32,
            )
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr())
        };
        code == 0
    }
}

struct Tray {
    win: HWND,
    icon: NOTIFYICONDATAW,
    taskbar: u32,
    pair: Pair,
    active: bool,
    ready: bool,
    failed: bool,
    watches: [u32; 2],
    names: Vec<String>,
    db: Db,
    pending: VecDeque<(String, String)>,
    child: Option<Child>,
    panel: HWND,
}
impl Tray {
    fn new(win: HWND, db: Db) -> Self {
        unsafe {
            let mut icon = NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: win,
                uID: 1,
                uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
                uCallbackMessage: ICON,
                hIcon: LoadIconW(GetModuleHandleW(null()), 1usize as _),
                ..Default::default()
            };
            copy(&mut icon.szTip, TITLE);
            Self {
                win,
                icon,
                taskbar: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
                pair: Pair::default(),
                active: false,
                ready: false,
                failed: false,
                watches: [0; 2],
                names: vec![],
                db,
                pending: VecDeque::new(),
                child: None,
                panel: null_mut(),
            }
        }
    }
    fn notify(&self, text: &str) {
        unsafe {
            let mut info = self.icon;
            info.uFlags = NIF_INFO;
            info.dwInfoFlags = NIIF_WARNING;
            copy(&mut info.szInfoTitle, TITLE);
            copy(&mut info.szInfo, text);
            Shell_NotifyIconW(NIM_MODIFY, &info);
        }
    }
    fn register(&self) {
        unsafe {
            if Shell_NotifyIconW(NIM_ADD, &self.icon) == 0
                && Shell_NotifyIconW(NIM_MODIFY, &self.icon) == 0
            {
                SetTimer(self.win, RESTORE, 5000, None);
            } else {
                KillTimer(self.win, RESTORE);
            }
        }
    }
    fn watch(&mut self, on: bool) {
        unsafe {
            // 只订阅桌面顶层的增删和重命名。内容写入、鼠标移动均不触发清单更新。
            for (token, folder) in self
                .watches
                .iter_mut()
                .zip([CSIDL_DESKTOPDIRECTORY, CSIDL_COMMON_DESKTOPDIRECTORY])
            {
                if *token != 0 {
                    SHChangeNotifyDeregister(*token);
                    *token = 0;
                }
                if !on {
                    continue;
                }
                let mut pidl = null_mut();
                if SHGetSpecialFolderLocation(null_mut(), folder as i32, &mut pidl) < 0 {
                    continue;
                }
                let entry = SHChangeNotifyEntry {
                    pidl,
                    fRecursive: 0,
                };
                let flags = SHCNE_CREATE
                    | SHCNE_DELETE
                    | SHCNE_MKDIR
                    | SHCNE_RMDIR
                    | SHCNE_RENAMEITEM
                    | SHCNE_RENAMEFOLDER;
                *token = SHChangeNotifyRegister(
                    self.win,
                    SHCNRF_ShellLevel | SHCNRF_InterruptLevel | SHCNRF_NewDelivery,
                    flags as i32,
                    CHANGED,
                    1,
                    &entry,
                );
                CoTaskMemFree(pidl.cast());
            }
        }
    }
    fn enable(&mut self, on: bool) -> bool {
        unsafe {
            if !desktop::enable(self.win, on) {
                return false;
            }
            self.active = on;
            self.pair.clear();
            self.watch(on);
            copy(
                &mut self.icon.szTip,
                if on {
                    TITLE
                } else {
                    "桌面双击统计 · 已暂停"
                },
            );
            if on {
                self.scan()
            } else {
                KillTimer(self.win, SCAN);
                self.update()
            }
            true
        }
    }
    fn scan(&mut self) {
        unsafe {
            KillTimer(self.win, SCAN);
            if self.active {
                if let Some(names) = desktop::icons() {
                    if !self.ready || self.failed || self.names != names {
                        self.failed = self.db.inventory(&names, &now()).is_err();
                        if !self.failed {
                            self.names = names;
                        }
                    }
                    self.ready = true;
                } else {
                    self.ready = false;
                }
                if !self.ready || self.failed {
                    SetTimer(self.win, SCAN, 30000, None);
                }
            }
            self.update();
        }
    }
    fn count(&mut self, name: String) {
        unsafe {
            if self.names.binary_search(&name).is_err() {
                SetTimer(self.win, SCAN, 750, None);
            }
            let time = now();
            if !self.pending.is_empty() || self.db.count(&name, &time).is_err() {
                if self.pending.is_empty() {
                    self.notify("暂时无法保存双击记录，将自动重试。");
                    SetTimer(self.win, FLUSH, 15000, None);
                }
                self.pending.push_back((name, time));
            }
            self.update();
        }
    }
    fn flush(&mut self) {
        unsafe {
            KillTimer(self.win, FLUSH);
            while let Some((name, time)) = self.pending.front() {
                if self.db.count(name, time).is_err() {
                    SetTimer(self.win, FLUSH, 15000, None);
                    break;
                }
                self.pending.pop_front();
            }
            self.update();
        }
    }
    fn owns(&self, hwnd: HWND) -> bool {
        unsafe {
            let mut pid = 0;
            !hwnd.is_null()
                && GetWindowThreadProcessId(hwnd, &mut pid) != 0
                && self.child.as_ref().is_some_and(|p| p.id() == pid)
        }
    }
    fn update(&self) {
        unsafe {
            if self.owns(self.panel) {
                let status = (self.active as usize)
                    | ((self.ready as usize) << 1)
                    | (((!self.pending.is_empty() || self.failed) as usize) << 2);
                PostMessageW(self.panel, UPDATE, status, 0);
            }
        }
    }
    fn show(&mut self) {
        unsafe {
            self.scan();
            if let Some(p) = &mut self.child {
                if matches!(p.try_wait(), Ok(None)) {
                    if self.owns(self.panel) {
                        if IsIconic(self.panel) != 0 {
                            ShowWindowAsync(self.panel, SW_RESTORE);
                        }
                        SetForegroundWindow(self.panel);
                    }
                    return;
                }
            }
            self.panel = null_mut();
            self.child = std::env::current_exe()
                .and_then(|exe| Command::new(exe).arg("--panel").spawn())
                .ok();
            if self.child.is_none() {
                self.notify("排行窗口启动失败。");
            }
        }
    }
    fn menu(&mut self) {
        unsafe {
            let auto = startup();
            let popup = CreatePopupMenu();
            for (id, text) in [
                (1, "查看排行"),
                (
                    2,
                    if self.active {
                        "暂停统计"
                    } else {
                        "继续统计"
                    },
                ),
                (3, "登录时启动"),
                (4, "打开数据目录"),
                (0, ""),
                (5, "退出"),
            ] {
                let flag = match id {
                    0 => MF_SEPARATOR,
                    3 if auto => MF_CHECKED,
                    _ => MF_STRING,
                };
                AppendMenuW(popup, flag, id, wide(text).as_ptr());
            }
            let mut pt = POINT::default();
            GetCursorPos(&mut pt);
            SetForegroundWindow(self.win);
            let cmd = TrackPopupMenu(
                popup,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                pt.x,
                pt.y,
                0,
                self.win,
                null(),
            );
            DestroyMenu(popup);
            PostMessageW(self.win, WM_NULL, 0, 0);
            match cmd {
                1 => self.show(),
                2 => {
                    if !self.enable(!self.active) {
                        self.notify("切换统计状态失败。");
                    }
                    Shell_NotifyIconW(NIM_MODIFY, &self.icon);
                }
                3 => {
                    if !set_startup(!auto) {
                        self.notify("修改登录启动项失败。")
                    }
                }
                4 => {
                    ShellExecuteW(
                        null_mut(),
                        wide("open").as_ptr(),
                        wide(&directory().to_string_lossy()).as_ptr(),
                        null(),
                        null(),
                        SW_SHOWNORMAL,
                    );
                }
                5 => {
                    PostMessageW(self.win, WM_CLOSE, 0, 0);
                }
                _ => (),
            }
        }
    }
}

thread_local! {
    static STATE: RefCell<Option<Tray>> = const { RefCell::new(None) };
    // 菜单的嵌套消息循环退出后再投递，每种请求最多暂存一条。
    static DEFERRED: RefCell<[Option<(WPARAM, LPARAM)>; 4]> = const { RefCell::new([None; 4]) };
}
const REQUESTS: [u32; 4] = [SHOW, ATTACH, RELOAD, WM_CLOSE];
unsafe extern "system" fn wnd(win: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // 避免处理系统菜单和 COM 回调时重复借用应用状态。
    let handled = STATE.with(|s| {
        let Ok(mut guard) = s.try_borrow_mut() else {
            if let Some(i) = REQUESTS.iter().position(|&m| m == msg) {
                DEFERRED.with(|queue| queue.borrow_mut()[i] = Some((wp, lp)));
                return true;
            }
            return false;
        };
        let Some(app) = guard.as_mut() else {
            return false;
        };
        match msg {
            WM_INPUT => {
                if app.active {
                    if let Some(name) = app.pair.input(lp) {
                        app.count(name);
                    }
                }
                return false;
            }
            ICON => match lp as u32 {
                WM_LBUTTONUP => app.show(),
                WM_RBUTTONUP => app.menu(),
                _ => (),
            },
            SHOW => app.show(),
            CHANGED => {
                let mut items = null_mut();
                let mut event = 0;
                let lock = SHChangeNotification_Lock(wp as _, lp as u32, &mut items, &mut event);
                if !lock.is_null() {
                    SHChangeNotification_Unlock(lock);
                }
                if app.active {
                    SetTimer(win, SCAN, 900, None);
                }
            }
            WM_TIMER => match wp {
                SCAN => app.scan(),
                FLUSH => app.flush(),
                RESTORE => app.register(),
                _ => (),
            },
            ATTACH if app.owns(wp as HWND) => {
                app.panel = wp as HWND;
                app.update();
            }
            RELOAD if app.owns(wp as HWND) => app.scan(),
            WM_CLOSE => {
                app.flush();
                if app.pending.is_empty()
                    || MessageBoxW(
                        null_mut(),
                        wide("还有未保存的双击记录。仍要退出吗？").as_ptr(),
                        wide(TITLE).as_ptr(),
                        MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
                    ) == IDYES
                {
                    PostQuitMessage(0);
                }
            }
            WM_ENDSESSION if wp != 0 => app.flush(),
            _ if msg == app.taskbar && msg != 0 => {
                app.register();
                app.watch(app.active);
                if app.active {
                    SetTimer(win, SCAN, 1500, None);
                }
            }
            _ => return false,
        }
        true
    });
    if msg != WM_INPUT && STATE.with(|s| s.try_borrow().is_ok()) {
        DEFERRED.with(|queue| {
            for (id, args) in REQUESTS.into_iter().zip(queue.take()) {
                if let Some((w, l)) = args {
                    PostMessageW(win, id, w, l);
                }
            }
        });
    }
    if handled {
        0
    } else {
        DefWindowProcW(win, msg, wp, lp)
    }
}

pub fn run(hidden: bool) -> Result<(), String> {
    unsafe {
        let folder = directory();
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let db = Db::open(&folder, false)?;
        let name = wide(CLASS);
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSW {
            hInstance: instance,
            lpszClassName: name.as_ptr(),
            lpfnWndProc: Some(wnd),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err("无法注册托盘窗口。".into());
        }
        let win = CreateWindowExW(
            0,
            name.as_ptr(),
            wide(TITLE).as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if win.is_null() {
            return Err("无法创建托盘窗口。".into());
        }
        let mut app = Tray::new(win, db);
        if !app.enable(true) {
            return Err("无法注册鼠标输入。".into());
        }
        app.register();
        STATE.with(|s| s.replace(Some(app)));
        if !hidden {
            PostMessageW(win, SHOW, 0, 0);
        }
        crate::messages(null_mut());
        if let Some(mut app) = STATE.with(|s| s.take()) {
            if app.owns(app.panel) {
                PostMessageW(app.panel, WM_CLOSE, 0, 0);
            }
            if app.active {
                app.enable(false);
            }
            Shell_NotifyIconW(NIM_DELETE, &app.icon);
        }
        DestroyWindow(win);
        Ok(())
    }
}
