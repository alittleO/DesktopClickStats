use crate::wide;
use std::ptr::{null, null_mut};
use windows::{
    core::Interface,
    Win32::{
        Foundation::HWND as ComWindow,
        System::{
            Com::IDispatch,
            Variant::{VARIANT, VT_DISPATCH, VT_I4},
        },
        UI::Accessibility::{AccessibleChildren, AccessibleObjectFromWindow, IAccessible},
    },
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
use windows_sys::Win32::{
    Foundation::*,
    UI::{Input::*, WindowsAndMessaging::*},
};

pub fn locate() -> HWND {
    unsafe {
        for host in ["Progman", "WorkerW"] {
            let class = wide(host);
            let mut cur = null_mut();
            loop {
                cur = FindWindowExW(null_mut(), cur, class.as_ptr(), null());
                if cur.is_null() {
                    break;
                }
                let view =
                    FindWindowExW(cur, null_mut(), wide("SHELLDLL_DefView").as_ptr(), null());
                if !view.is_null() {
                    let list =
                        FindWindowExW(view, null_mut(), wide("SysListView32").as_ptr(), null());
                    if !list.is_null() {
                        return list;
                    }
                }
            }
        }
        null_mut()
    }
}
fn class_is(hwnd: HWND, expected: &str) -> bool {
    unsafe {
        let mut buf = [0u16; 64];
        if hwnd.is_null() {
            return false;
        }
        let len = GetClassNameW(hwnd, buf.as_mut_ptr(), 64);
        buf[..len as usize]
            .iter()
            .copied()
            .eq(expected.encode_utf16())
    }
}
fn desktop(win: HWND) -> bool {
    unsafe {
        if !class_is(win, "SysListView32") {
            return false;
        }
        let view = GetParent(win);
        if !class_is(view, "SHELLDLL_DefView") {
            return false;
        }
        let host = GetParent(view);
        class_is(host, "Progman") || class_is(host, "WorkerW")
    }
}

// 每次只持有当前操作需要的无障碍对象。资源管理器重启后不沿用旧引用。
fn list(win: HWND) -> Option<IAccessible> {
    unsafe {
        if win.is_null() {
            return None;
        }
        let mut ptr = null_mut();
        AccessibleObjectFromWindow(
            ComWindow(win),
            OBJID_CLIENT as u32,
            &IAccessible::IID,
            &mut ptr,
        )
        .ok()?;
        if ptr.is_null() {
            return None;
        }
        Some(IAccessible::from_raw(ptr))
    }
}
fn name(list: &IAccessible, child: &VARIANT) -> Option<String> {
    unsafe {
        let value = match child.vt() {
            VT_I4 if i32::try_from(child).ok()? > 0 => list.get_accName(child).ok()?,
            VT_DISPATCH => {
                let item: IAccessible = IDispatch::try_from(child).ok()?.cast().ok()?;
                let me = VARIANT::from(0i32);
                if i32::try_from(&item.get_accRole(&me).ok()?).ok()? != 0x22 {
                    return None;
                }
                item.get_accName(&me).ok()?
            }
            _ => return None,
        };
        (!value.is_empty()).then(|| value.to_string())
    }
}

fn each(mut f: impl FnMut(&IAccessible, &VARIANT, String)) -> Option<()> {
    unsafe {
        let obj = list(locate())?;
        let count = obj.accChildCount().ok()?;
        let mut index = 0;
        while index < count {
            let mut batch: [VARIANT; 32] = std::array::from_fn(|_| VARIANT::default());
            let size = (count - index).min(32) as usize;
            let mut found = 0;
            AccessibleChildren(&obj, index, &mut batch[..size], &mut found).ok()?;
            if found <= 0 || found as usize > size {
                return None;
            }
            for child in &batch[..found as usize] {
                if let Some(n) = name(&obj, child) {
                    f(&obj, child, n)
                }
            }
            index += found;
        }
        Some(())
    }
}
pub fn icons() -> Option<Vec<String>> {
    let mut items = Vec::new();
    each(|_, _, n| items.push(n))?;
    items.sort_unstable();
    items.dedup();
    Some(items)
}

#[derive(Default)]
pub struct Pair {
    previous: Option<(String, POINT, u32)>,
}
impl Pair {
    pub fn clear(&mut self) {
        self.previous = None;
    }
    fn accept(
        &mut self,
        n: String,
        p: POINT,
        time: u32,
        limit: u32,
        dx: u32,
        dy: u32,
    ) -> Option<String> {
        // 无符号差值可跨消息时钟回绕，每次按下最多计入一对。
        if let Some((prev, at, t)) = self.previous.take() {
            if !n.is_empty()
                && prev == n
                && time.wrapping_sub(t) <= limit
                && p.x.abs_diff(at.x) <= dx
                && p.y.abs_diff(at.y) <= dy
            {
                return Some(n);
            }
        }
        if !n.is_empty() {
            self.previous = Some((n, p, time));
        }
        None
    }
    fn press(&mut self, hwnd: HWND, p: POINT, time: u32) -> Option<String> {
        unsafe {
            if !desktop(hwnd) {
                self.clear();
                return None;
            }
            let label = list(hwnd).and_then(|obj| name(&obj, &obj.accHitTest(p.x, p.y).ok()?));
            self.accept(
                label.unwrap_or_default(),
                p,
                time,
                GetDoubleClickTime(),
                GetSystemMetrics(SM_CXDOUBLECLK) as u32 / 2,
                GetSystemMetrics(SM_CYDOUBLECLK) as u32 / 2,
            )
        }
    }
    pub fn input(&mut self, data: LPARAM) -> Option<String> {
        unsafe {
            let mut raw = RAWINPUT::default();
            let mut len = size_of::<RAWINPUT>() as u32;
            let result = GetRawInputData(
                data as _,
                RID_INPUT,
                (&mut raw as *mut RAWINPUT).cast(),
                &mut len,
                size_of::<RAWINPUTHEADER>() as u32,
            );
            if result != size_of::<RAWINPUT>() as u32 || raw.header.dwType != RIM_TYPEMOUSE {
                return None;
            }
            // 鼠标移动和滚轮直接返回，不分配内存，也不查询桌面图标。
            match raw.data.mouse.Anonymous.Anonymous.usButtonFlags & 0x155 {
                0 => None,
                1 => {
                    let pos = GetMessagePos();
                    let p = POINT {
                        x: pos as i16 as i32,
                        y: (pos >> 16) as i16 as i32,
                    };
                    self.press(WindowFromPoint(p), p, GetMessageTime() as u32)
                }
                _ => {
                    self.clear();
                    None
                }
            }
        }
    }
}
pub fn enable(hwnd: HWND, active: bool) -> bool {
    unsafe {
        let device = RAWINPUTDEVICE {
            usUsagePage: 1,
            usUsage: 2,
            dwFlags: if active {
                RIDEV_INPUTSINK
            } else {
                RIDEV_REMOVE
            },
            hwndTarget: if active { hwnd } else { null_mut() },
        };
        RegisterRawInputDevices(&device, 1, size_of::<RAWINPUTDEVICE>() as u32) != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pairing() {
        let mut d = Pair::default();
        let mut push = |n: &str, x, t| {
            d.accept(n.into(), POINT { x, y: 50 }, t, 500, 2, 2)
                .is_some()
        };
        assert!(!push("甲", -50, 0) && !push("乙", -50, 1) && !push("乙", -50, 502));
        assert!(push("乙", -49, 505) && !push("乙", -49, 506));
        assert!(!push("乙", -60, 507) && !push("", -60, 508) && !push("乙", -60, 509));
        assert!(!push("甲", -60, u32::MAX - 20) && push("甲", -60, 21));
        d.clear();
        assert!(d
            .accept("甲".into(), POINT::default(), 40, 500, 2, 2)
            .is_none());
    }

    #[test]
    #[ignore = "需要已登录并显示图标的 Windows 桌面"]
    fn live_desktop() {
        unsafe {
            use windows_sys::Win32::System::Com::*;
            use windows_sys::Win32::UI::HiDpi::*;
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            assert!(CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) >= 0);
            let hwnd = locate();
            let mut points = vec![];
            each(|list, child, n| {
                if child.vt() != VT_I4 {
                    return;
                }
                let (mut x, mut y, mut w, mut h) = (0, 0, 0, 0);
                if list
                    .accLocation(&mut x, &mut y, &mut w, &mut h, child)
                    .is_ok()
                {
                    points.push((
                        POINT {
                            x: x + w / 2,
                            y: y + (h / 2).min(18),
                        },
                        n,
                    ));
                }
            })
            .unwrap();
            assert!(!points.is_empty());
            let mut pair = Pair::default();
            let mut matched = 0;
            for (p, n) in &points {
                assert!(pair.press(hwnd, *p, 100).is_none());
                pair.clear();
                assert!(pair.press(hwnd, *p, 140).is_none());
                assert!(pair.press(null_mut(), *p, 160).is_none());
                assert!(pair.press(hwnd, *p, 200).is_none());
                if pair.press(hwnd, *p, 210).as_ref() == Some(n) {
                    matched += 1;
                }
            }
            println!("{} icons, {} pairs", points.len(), matched);
            assert_eq!(matched, points.len());
            CoUninitialize();
        }
    }
}
