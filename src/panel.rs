use crate::{
    directory, now,
    report::{self, Report},
    tray, wide,
};
use std::{
    cell::RefCell,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Controls::*, HiDpi::*, WindowsAndMessaging::*},
};

const NAME: &str = "DesktopClickStats.Report.Rust";
const PERIODS: [&str; 4] = ["今日", "近 7 天", "近 30 天", "累计"];
const ID_SEARCH: usize = 100;
const ID_IDLE: usize = 110;
const ID_REFRESH: usize = 111;
const ID_LIST: usize = 120;
const TAB: usize = 130;
const INK: u32 = 0x18354a;
const MUTED: u32 = 0x536f82;
const TEAL: u32 = 0x00766c;
const WHITE: u32 = 0xffffff;
const BG: u32 = 0xf1f5f8;
const PALE: u32 = 0xd9f3ee;
const REDRAW: u32 = WM_APP + 75;

fn rgb(hex: u32) -> u32 {
    hex.swap_bytes() >> 8
}
fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
fn fill(dc: HDC, r: RECT, color: u32) {
    unsafe {
        let b = GetStockObject(DC_BRUSH);
        SetDCBrushColor(dc, rgb(color));
        FillRect(dc, &r, b);
    }
}
fn round(dc: HDC, r: RECT, radius: i32, color: u32) {
    unsafe {
        let old_pen = SelectObject(dc, GetStockObject(NULL_PEN));
        let old_brush = SelectObject(dc, GetStockObject(DC_BRUSH));
        SetDCBrushColor(dc, rgb(color));
        RoundRect(dc, r.left, r.top, r.right, r.bottom, radius * 2, radius * 2);
        SelectObject(dc, old_brush);
        SelectObject(dc, old_pen);
    }
}
fn text(dc: HDC, mut area: RECT, label: &str, font: HFONT, color: u32, align: u32) {
    unsafe {
        let old = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, rgb(color));
        DrawTextW(
            dc,
            wide(label).as_ptr(),
            -1,
            &mut area,
            DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX | align,
        );
        SelectObject(dc, old);
    }
}

struct Fonts {
    normal: HFONT,
    small: HFONT,
    strong: HFONT,
    title: HFONT,
}
impl Fonts {
    fn new(dpi: u32) -> Self {
        let font = |n: i32, weight: i32| unsafe {
            CreateFontW(
                -(n * dpi as i32 / 96),
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET as _,
                0,
                0,
                CLEARTYPE_QUALITY as _,
                0,
                wide("Microsoft YaHei UI").as_ptr(),
            )
        };
        Self {
            normal: font(14, 400),
            small: font(13, 400),
            strong: font(14, 700),
            title: font(23, 700),
        }
    }
}
impl Drop for Fonts {
    fn drop(&mut self) {
        unsafe {
            for f in [self.normal, self.small, self.strong, self.title] {
                DeleteObject(f);
            }
        }
    }
}

struct Panel {
    win: HWND,
    tray: HWND,
    list: HWND,
    search: HWND,
    fonts: Fonts,
    dpi: u32,
    report: Report,
    visible: Vec<usize>,
    period: usize,
    idle: bool,
    query: String,
    day: String,
    state: usize,
    warning: String,
    maximum: i64,
    total: i64,
    used: usize,
}
impl Panel {
    fn px(&self, n: i32) -> i32 {
        (n * self.dpi as i32 + 48) / 96
    }
    fn client(&self) -> RECT {
        unsafe {
            let mut r = RECT::default();
            GetClientRect(self.win, &mut r);
            r
        }
    }
    fn control(&self, id: usize) -> HWND {
        unsafe { GetDlgItem(self.win, id as i32) }
    }
    fn layout(&self) {
        unsafe {
            let px = |n| self.px(n);
            let c = self.client();
            let place = |id, x, y, w, h| {
                let ctrl = self.control(id);
                SendMessageW(ctrl, WM_SETFONT, self.fonts.normal as usize, 0);
                MoveWindow(ctrl, x, y, w, h, 1);
            };
            place(ID_SEARCH, c.right - px(269), px(29), px(231), px(23));
            for i in 0..4 {
                place(TAB + i, px(22 + 92 * i as i32), px(96), px(86), px(34));
            }
            place(ID_IDLE, c.right - px(275), px(96), px(157), px(34));
            place(ID_REFRESH, c.right - px(108), px(96), px(86), px(34));
            place(
                ID_LIST,
                px(22),
                px(181),
                c.right - px(44),
                (c.bottom - px(228)).max(0),
            );
            SendMessageW(self.list, LB_SETITEMHEIGHT, 0, px(42) as isize);
            InvalidateRect(self.win, null(), 0);
        }
    }
    fn load(&mut self, state: usize) {
        self.state = state;
        let day = now()[..10].to_owned();
        match report::load(&directory(), &day) {
            Ok(data) => {
                self.day = day;
                self.warning = if data.backup {
                    "已从有效备份恢复旧版历史，最近一次更改可能丢失。".into()
                } else {
                    String::new()
                };
                self.report = data;
            }
            Err(e) => self.warning = format!("读取失败，请稍后刷新。{e}"),
        }
        self.filter(true);
    }
    fn filter(&mut self, keep: bool) {
        unsafe {
            self.visible = self.report.select(self.period, &self.query, self.idle);
            let counts = || {
                self.visible
                    .iter()
                    .map(|&i| self.report.rows[i].hits[self.period])
            };
            self.maximum = counts().next().unwrap_or(0);
            self.total = counts().fold(0i64, i64::saturating_add);
            self.used = counts().take_while(|n| *n > 0).count();
            let top = if keep {
                SendMessageW(self.list, LB_GETTOPINDEX, 0, 0).max(0) as usize
            } else {
                0
            };
            // 使用虚拟列表，仅为屏幕上可见的行绘图，切换周期不读数据库。
            SendMessageW(self.list, LB_SETCOUNT, self.visible.len(), 0);
            SendMessageW(
                self.list,
                LB_SETTOPINDEX,
                top.min(self.visible.len().saturating_sub(1)),
                0,
            );
            ShowWindow(
                self.list,
                if self.visible.is_empty() {
                    SW_HIDE
                } else {
                    SW_SHOWNA
                },
            );
            InvalidateRect(self.list, null(), 1);
            InvalidateRect(self.win, null(), 0);
            for id in [TAB, TAB + 1, TAB + 2, TAB + 3, ID_IDLE] {
                InvalidateRect(self.control(id), null(), 0);
            }
        }
    }
    fn columns(&self, area: RECT) -> [RECT; 6] {
        let l = area.left;
        let r = area.right;
        let p = |n| self.px(n);
        let col = |x, to| rect(x + p(8), area.top, to - x - p(16), area.bottom - area.top);
        [
            col(l, l + p(62)),
            col(l + p(62), r - p(515)),
            col(r - p(515), r - p(346)),
            col(r - p(346), r - p(275)),
            col(r - p(275), r - p(103)),
            col(r - p(103), r),
        ]
    }
    fn header(&self, dc: HDC) {
        let c = self.client();
        let px = |n| self.px(n);
        let area = |x, y, w, h| rect(px(x), px(y), px(w), px(h));
        let f = &self.fonts;
        fill(dc, c, BG);
        text(
            dc,
            area(22, 14, 175, 39),
            "桌面图标排行",
            f.title,
            INK,
            DT_LEFT,
        );
        let (status, color, bg) = match self.state & 3 {
            3 => ("正在统计", TEAL, PALE),
            1 => ("桌面不可用", 0x954708, 0xffedd8),
            _ => ("已暂停", MUTED, 0xe0e8ef),
        };
        let badge = area(190, 22, 96, 25);
        round(dc, badge, px(12), bg);
        text(dc, badge, status, f.small, color, DT_CENTER);
        let summary = format!(
            "{} 项    ·    {}双击 {} 次    ·    {} 个图标有记录",
            self.visible.len(),
            PERIODS[self.period],
            self.total,
            self.used
        );
        text(
            dc,
            rect(px(22), px(54), c.right - px(332), px(28)),
            &summary,
            f.normal,
            MUTED,
            DT_LEFT,
        );
        round(
            dc,
            rect(c.right - px(284), px(20), px(262), px(41)),
            px(10),
            WHITE,
        );
        let w = c.right - px(44);
        let head = rect(px(22), px(144), w, px(37));
        fill(dc, head, INK);
        let mut row = head;
        row.right -= unsafe { GetSystemMetricsForDpi(SM_CXVSCROLL, self.dpi) };
        let labels = ["排名", "图标名称", "双击次数", "累计", "上次双击", "状态"];
        for (i, r) in self.columns(row).into_iter().enumerate() {
            text(
                dc,
                r,
                labels[i],
                f.strong,
                WHITE,
                if i == 0 || i == 3 { DT_CENTER } else { DT_LEFT },
            );
        }
        let list = rect(px(22), px(181), w, (c.bottom - px(228)).max(0));
        fill(dc, list, WHITE);
        if self.visible.is_empty() {
            let label = if self.idle {
                "没有符合条件的图标。首次发现满 30 天后才会列入。"
            } else if !self.query.is_empty() {
                "未找到匹配的图标。"
            } else {
                "暂未读取到桌面图标。"
            };
            text(dc, list, label, f.normal, MUTED, DT_CENTER);
        }
        let (message, tint) = if !self.warning.is_empty() {
            (self.warning.clone(), 0x994309)
        } else if self.state & 4 != 0 {
            ("有数据尚未保存，程序会自动重试。".into(), 0x994309)
        } else {
            (format!("开始于 {}    ·    仅统计桌面左键双击，同名图标合并。关闭窗口后继续在托盘运行。",self.report.started),MUTED)
        };
        text(
            dc,
            rect(px(22), c.bottom - px(44), w, px(40)),
            &message,
            f.small,
            tint,
            DT_LEFT,
        );
    }

    fn draw(&self, d: &DRAWITEMSTRUCT) {
        let dc = d.hDC;
        let area = d.rcItem;
        let id = d.CtlID as usize;
        let f = &self.fonts;
        let p = |n| self.px(n);
        if id != ID_LIST {
            let tab = (TAB..TAB + 4).contains(&id);
            let active = (tab && id == TAB + self.period) || (id == ID_IDLE && self.idle);
            let label = if tab {
                PERIODS[id - TAB]
            } else if id == ID_IDLE {
                if self.idle {
                    "✓ 仅看 30 天未用"
                } else {
                    "仅看 30 天未用"
                }
            } else {
                "刷新"
            };
            fill(dc, area, BG);
            let pressed = d.itemState & ODS_SELECTED != 0;
            round(
                dc,
                area,
                p(8),
                if pressed {
                    0x075b59
                } else if active {
                    TEAL
                } else {
                    WHITE
                },
            );
            text(
                dc,
                area,
                label,
                f.strong,
                if active || pressed { WHITE } else { INK },
                DT_CENTER,
            );
            if d.itemState & ODS_FOCUS != 0 {
                unsafe {
                    DrawFocusRect(dc, &area);
                }
            }
            return;
        }
        let rank = d.itemID as usize;
        let Some(&idx) = self.visible.get(rank) else {
            return;
        };
        let item = &self.report.rows[idx];
        let cols = self.columns(area);
        let count = item.hits[self.period];
        let alt = if rank % 2 == 0 { WHITE } else { 0xf8fafb };
        fill(
            dc,
            area,
            if d.itemState & ODS_SELECTED != 0 {
                0xe0f3f2
            } else {
                alt
            },
        );
        let rank_text = if count > 0 {
            (rank + 1).to_string()
        } else {
            "—".into()
        };
        text(
            dc,
            cols[0],
            &rank_text,
            f.strong,
            if rank < 3 && count > 0 { TEAL } else { MUTED },
            DT_CENTER,
        );
        text(dc, cols[1], &item.name, f.normal, INK, DT_LEFT);
        let r = cols[2];
        text(dc, r, &count.to_string(), f.strong, TEAL, DT_LEFT);
        if self.maximum > 0 && count < 1_000_000 {
            let y = (r.top + r.bottom) / 2 - p(3);
            let bar = rect(r.left + p(65), y, p(82), p(6));
            round(dc, bar, p(3), 0xe3eded);
            if count > 0 {
                let length = (p(82) as f64 * count as f64 / self.maximum as f64).round() as i32;
                round(dc, rect(bar.left, y, length.max(p(4)), p(6)), p(3), TEAL);
            }
        }
        text(
            dc,
            cols[3],
            &item.hits[3].to_string(),
            f.normal,
            INK,
            DT_CENTER,
        );
        text(
            dc,
            cols[4],
            item.last.get(..16).unwrap_or("—"),
            f.small,
            MUTED,
            DT_LEFT,
        );
        let (status, color) = if !item.present {
            ("已移出", MUTED)
        } else if item.idle {
            ("30 天未用", 0x9c5504)
        } else if item.hits[3] == 0 {
            ("观察中", MUTED)
        } else {
            ("已有记录", TEAL)
        };
        text(dc, cols[5], status, f.small, color, DT_LEFT);
    }
}

thread_local! {
    static VIEW: RefCell<Option<Panel>> = const { RefCell::new(None) };
}
fn update(f: impl FnOnce(&mut Panel)) {
    VIEW.with(|s| {
        if let Ok(mut val) = s.try_borrow_mut() {
            if let Some(panel) = val.as_mut() {
                f(panel);
            }
        }
    });
}
unsafe extern "system" fn proc(win: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_CLOSE => {
            DestroyWindow(win);
        }
        WM_DESTROY => {
            PostQuitMessage(0);
        }
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(win, &mut ps);
            update(|v| v.header(dc));
            EndPaint(win, &ps);
        }
        WM_PRINTCLIENT => {
            update(|v| v.header(wp as HDC));
        }
        WM_MEASUREITEM => {
            if lp != 0 {
                (*(lp as *mut MEASUREITEMSTRUCT)).itemHeight = 42 * GetDpiForWindow(win) / 96;
            }
            return 1;
        }
        WM_DRAWITEM => {
            if lp != 0 {
                VIEW.with(|s| {
                    if let Ok(v) = s.try_borrow() {
                        if let Some(panel) = v.as_ref() {
                            panel.draw(&*(lp as *const DRAWITEMSTRUCT));
                        }
                    } else {
                        PostMessageW(win, REDRAW, wp, 0);
                    }
                });
            }
            return 1;
        }
        REDRAW => {
            let ctrl = GetDlgItem(win, wp as i32);
            if !ctrl.is_null() {
                InvalidateRect(ctrl, null(), 1);
            }
        }
        WM_SIZE => {
            if wp != SIZE_MINIMIZED as usize {
                update(|v| v.layout());
            }
        }
        WM_GETMINMAXINFO if lp != 0 => {
            let d = GetDpiForWindow(win).max(96) as i32;
            (*(lp as *mut MINMAXINFO)).ptMinTrackSize = POINT {
                x: 810 * d / 96,
                y: 470 * d / 96,
            };
        }
        WM_DPICHANGED if lp != 0 => {
            let r = *(lp as *const RECT);
            update(|v| {
                v.dpi = (wp & 0xffff) as u32;
                // 控件换用新字体后再释放旧字体。
                let _old = std::mem::replace(&mut v.fonts, Fonts::new(v.dpi));
                v.layout();
            });
            SetWindowPos(
                win,
                null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        tray::UPDATE => {
            update(|v| v.load(wp));
        }
        WM_TIMER => update(|v| {
            if IsWindow(v.tray) == 0 {
                PostMessageW(win, WM_CLOSE, 0, 0);
            } else if !now().starts_with(&v.day) {
                v.load(v.state)
            }
        }),
        WM_COMMAND => {
            let cmd = wp & 0xffff;
            update(|v| match cmd {
                ID_SEARCH if (wp >> 16) as u32 == EN_CHANGE => {
                    let mut buf = [0u16; 512];
                    let n = GetWindowTextW(v.search, buf.as_mut_ptr(), 512);
                    v.query = String::from_utf16_lossy(&buf[..n as usize]);
                    v.filter(false);
                }
                ID_REFRESH => {
                    PostMessageW(v.tray, tray::RELOAD, win as usize, 0);
                }
                ID_IDLE => {
                    v.idle = !v.idle;
                    v.filter(false);
                }
                id if (TAB..TAB + 4).contains(&id) => {
                    v.period = id - TAB;
                    v.filter(false);
                }
                id if id == IDCANCEL as usize => {
                    PostMessageW(win, WM_CLOSE, 0, 0);
                }
                _ => (),
            });
        }
        _ => return DefWindowProcW(win, msg, wp, lp),
    }
    0
}

pub fn run(tray: HWND) -> Result<(), String> {
    unsafe {
        let class_name = wide(NAME);
        let instance = GetModuleHandleW(null());
        let wc = WNDCLASSW {
            hInstance: instance,
            lpfnWndProc: Some(proc),
            lpszClassName: class_name.as_ptr(),
            hIcon: LoadIconW(instance, 1usize as _),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            return Err("无法注册排行窗口。".into());
        }
        let dpi = GetDpiForSystem().max(96) as i32;
        let sw = GetSystemMetrics(SM_CXSCREEN);
        let sh = GetSystemMetrics(SM_CYSCREEN);
        let width = (945 * dpi / 96).min(sw);
        let height = (655 * dpi / 96).min(sh - 48);
        let win = CreateWindowExW(
            0,
            class_name.as_ptr(),
            wide("桌面双击统计").as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            (sw - width) / 2,
            (sh - height) / 2,
            width,
            height,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if win.is_null() {
            return Err("无法创建排行窗口。".into());
        }
        let create = |id: usize, kind: &str, label: &str, style: u32| {
            CreateWindowExW(
                0,
                wide(kind).as_ptr(),
                wide(label).as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | style,
                0,
                0,
                1,
                1,
                win,
                id as _,
                instance,
                null(),
            )
        };
        let search = create(ID_SEARCH, "EDIT", "", ES_AUTOHSCROLL as u32);
        SendMessageW(
            search,
            EM_SETCUEBANNER,
            1,
            wide("搜索图标名称").as_ptr() as isize,
        );
        SendMessageW(search, EM_SETLIMITTEXT, 510, 0);
        for (i, label) in PERIODS.iter().enumerate() {
            create(TAB + i, "BUTTON", label, BS_OWNERDRAW as u32);
        }
        create(ID_IDLE, "BUTTON", "仅看 30 天未用", BS_OWNERDRAW as u32);
        create(ID_REFRESH, "BUTTON", "刷新", BS_OWNERDRAW as u32);
        let list = create(
            ID_LIST,
            "LISTBOX",
            "",
            WS_VSCROLL
                | (LBS_OWNERDRAWFIXED | LBS_NODATA | LBS_NOINTEGRALHEIGHT | LBS_DISABLENOSCROLL)
                    as u32,
        );
        if list.is_null() || search.is_null() {
            return Err("无法创建列表或搜索框。".into());
        }
        let dpi = GetDpiForWindow(win);
        let app = Panel {
            win,
            tray,
            list,
            search,
            dpi,
            fonts: Fonts::new(dpi),
            report: Report::default(),
            visible: vec![],
            period: 1,
            idle: false,
            state: 0,
            query: String::new(),
            day: String::new(),
            warning: String::new(),
            maximum: 0,
            total: 0,
            used: 0,
        };
        app.layout();
        VIEW.with(|v| v.replace(Some(app)));
        SetTimer(win, 1, 60000, None);
        PostMessageW(tray, tray::ATTACH, win as usize, 0);
        ShowWindow(win, SW_SHOWNORMAL);
        UpdateWindow(win);
        crate::messages(win);
        VIEW.with(|v| v.take());
        Ok(())
    }
}
