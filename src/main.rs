#![windows_subsystem = "windows"]
mod db;
mod desktop;
mod report;
use std::{
    path::PathBuf,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*, System::SystemInformation::GetLocalTime, UI::WindowsAndMessaging::*,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
fn now() -> String {
    let mut t = SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut t) };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    )
}
fn directory() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("需要 Windows 用户目录"))
        .join("DesktopClickStats")
}
fn error(text: &str) {
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(text).as_ptr(),
            wide("桌面双击统计").as_ptr(),
            MB_ICONWARNING | MB_OK,
        );
    }
}

mod panel;
mod tray;
use windows_sys::Win32::System::{Com::*, Threading::CreateMutexW};

unsafe fn messages(dialog: HWND) {
    let mut msg = MSG::default();
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        if !dialog.is_null() && IsDialogMessageW(dialog, &mut msg) != 0 {
            continue;
        }
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
}

fn main() {
    unsafe {
        let args: Vec<_> = std::env::args_os().collect();
        let panel = args.iter().any(|x| x == "--panel");
        let hidden = args.iter().any(|x| x == "--tray");
        if panel {
            let tray = FindWindowW(wide(tray::CLASS).as_ptr(), null());
            if !tray.is_null() {
                if let Err(e) = panel::run(tray) {
                    error(&e)
                }
            }
            return;
        }
        let lock_name = wide(r"Local\DesktopClickStats.Tray.v2");
        let single = CreateMutexW(null(), 0, lock_name.as_ptr());
        let already_running = GetLastError() == ERROR_ALREADY_EXISTS;
        if single.is_null() {
            error("无法创建单实例锁。");
            return;
        }
        if already_running {
            if !hidden {
                for _ in 0..40 {
                    let hwnd = FindWindowW(wide(tray::CLASS).as_ptr(), null());
                    if !hwnd.is_null() {
                        PostMessageW(hwnd, tray::SHOW, 0, 0);
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
            }
            CloseHandle(single);
            return;
        }
        let hr = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        if hr >= 0 {
            if let Err(e) = tray::run(hidden) {
                error(&e);
            }
            CoUninitialize();
        } else {
            error("初始化 Windows 无障碍服务失败。")
        }
        CloseHandle(single);
    }
}
