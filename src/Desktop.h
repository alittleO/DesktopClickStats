#pragma once

#include <windows.h>
#include <oleacc.h>
#include <algorithm>
#include <string>
#include <vector>

using Names = std::vector<std::wstring>;

inline HWND findDesktop() {
    for (auto cls : {L"Progman", L"WorkerW"}) {
        HWND host = nullptr;
        while ((host = FindWindowExW(nullptr, host, cls, nullptr))) {
            HWND view = FindWindowExW(host, nullptr, L"SHELLDLL_DefView", nullptr);
            if (view) {
                HWND list = FindWindowExW(view, nullptr, L"SysListView32", nullptr);
                if (list) return list;
            }
        }
    }
    return nullptr;
}

inline bool hasClass(HWND window, const wchar_t* expected) {
    wchar_t cls[64];
    return window && GetClassNameW(window, cls, 64) && !wcscmp(cls, expected);
}

inline bool isDesktop(HWND window) {
    if (!hasClass(window, L"SysListView32")) return false;
    HWND view = GetParent(window);
    if (!hasClass(view, L"SHELLDLL_DefView")) return false;
    HWND host = GetParent(view);
    return hasClass(host, L"Progman") || hasClass(host, L"WorkerW");
}

// 不缓存资源管理器的无障碍对象。每次用完即归还，桌面重建后重新定位。
struct DesktopList {
    IAccessible* list = nullptr;
    explicit DesktopList(HWND window) {
        if (window) AccessibleObjectFromWindow(window, OBJID_CLIENT, IID_IAccessible,
                                               reinterpret_cast<void**>(&list));
    }
    ~DesktopList() { if (list) list->Release(); }
    DesktopList(const DesktopList&) = delete;
    DesktopList& operator=(const DesktopList&) = delete;

    std::wstring name(VARIANT child) const {
        BSTR text = nullptr;
        if (child.vt == VT_I4 && child.lVal > 0) {
            list->get_accName(child, &text);
        } else if (child.vt == VT_DISPATCH && child.pdispVal) {
            IAccessible* item = nullptr;
            if (SUCCEEDED(child.pdispVal->QueryInterface(IID_PPV_ARGS(&item)))) {
                VARIANT self{}, role{};
                self.vt = VT_I4;
                self.lVal = CHILDID_SELF;
                if (SUCCEEDED(item->get_accRole(self, &role)) && role.vt == VT_I4 &&
                    role.lVal == ROLE_SYSTEM_LISTITEM) item->get_accName(self, &text);
                VariantClear(&role);
                item->Release();
            }
        }
        std::wstring result = text ? text : L"";
        SysFreeString(text);
        return result;
    }

    std::wstring hit(POINT p) const {
        VARIANT child{};
        std::wstring result;
        if (list && list->accHitTest(p.x, p.y, &child) == S_OK) result = name(child);
        VariantClear(&child);
        return result;
    }

    template<class Callback> bool each(Callback visit) const {
        LONG count = 0;
        if (!list || FAILED(list->get_accChildCount(&count))) return false;
        // 分批读取，避免几千个图标时一次性分配大量 COM 对象。
        for (LONG i = 0; i < count;) {
            VARIANT batch[32]{};
            LONG found = 0;
            HRESULT hr = AccessibleChildren(list, i, std::min<LONG>(32, count - i), batch, &found);
            for (LONG j = 0; j < found; ++j) {
                if (SUCCEEDED(hr)) {
                    auto text = name(batch[j]);
                    if (!text.empty()) visit(batch[j], text);
                }
                VariantClear(&batch[j]);
            }
            if (FAILED(hr) || !found) return false;
            i += found;
        }
        return true;
    }
};

struct PairDetector {
    std::wstring previous;
    POINT point{};
    DWORD tick = 0;
    void clear() { previous.clear(); }

    bool accept(const std::wstring& name, POINT p, DWORD now, DWORD limit, int width, int height) {
        // 无符号减法兼容消息时间回绕。三次连续按下至多组成一对。
        if (!name.empty() && name == previous && now - tick <= limit &&
            std::abs(p.x - point.x) <= width / 2 && std::abs(p.y - point.y) <= height / 2) {
            clear();
            return true;
        }
        point = p;
        tick = now;
        previous = name;
        return false;
    }

    std::wstring press(HWND window, POINT p, DWORD now) {
        if (!isDesktop(window)) {
            clear();
            return {};
        }
        auto name = DesktopList(window).hit(p);
        if (accept(name, p, now, GetDoubleClickTime(), GetSystemMetrics(SM_CXDOUBLECLK),
                   GetSystemMetrics(SM_CYDOUBLECLK))) return name;
        return {};
    }
};
