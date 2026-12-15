#include "../src/Store.h"
#include <cstdio>

#define CHECK(expr) do { if (!(expr)) { std::fprintf(stderr, "Failed: %s [%d]\n", #expr, __LINE__); return 1; } } while (0)

int desktopTest() {
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    HWND desktop = findDesktop();
    CHECK(isDesktop(desktop));
    DesktopList icons(desktop);
    int total = 0, tested = 0, matched = 0;
    bool ok = icons.each([&](VARIANT child, const std::wstring& name) {
        ++total;
        if (child.vt != VT_I4) return;
        LONG x, y, w, h;
        if (FAILED(icons.list->accLocation(&x, &y, &w, &h, child))) return;
        // 只传入已知图标坐标，不向操作系统注入点击或打开图标。
        POINT point{x + w / 2, y + std::min<LONG>(18, h / 2)};
        if (icons.hit(point) != name) return;
        ++tested;
        PairDetector pair;
        if (!pair.press(desktop, point, 100).empty()) return;
        pair.clear();
        if (!pair.press(desktop, point, 140).empty()) return;
        if (!pair.press(nullptr, point, 160).empty()) return;
        if (!pair.press(desktop, point, 200).empty()) return;
        if (pair.press(desktop, point, 210) == name) ++matched;
    });
    std::printf("Desktop: %d icons, %d hits, %d matched pairs\n", total, tested, matched);
    CHECK(ok && total && total == tested && tested == matched);
    return 0;
}

int wmain(int argc, wchar_t** args) {
    CHECK(argc == 2);
    if (!wcscmp(args[1], L"--desktop")) {
        CHECK(SUCCEEDED(CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED)));
        int result = desktopTest();
        CoUninitialize();
        return result;
    }

    PairDetector pair;
    auto press = [&](const wchar_t* name, DWORD tick) {
        return pair.accept(name, {-230, 90}, tick, 500, 4, 4);
    };
    CHECK(!press(L"甲", 1) && !press(L"乙", 10));
    CHECK(!press(L"乙", 520) && press(L"乙", 600));
    CHECK(!press(L"乙", 610));
    CHECK(!pair.accept(L"乙", {-215, 90}, 630, 500, 4, 4));
    CHECK(!press(L"", 640) && !press(L"乙", 650));
    pair.clear();
    CHECK(!press(L"甲", MAXDWORD - 20) && press(L"甲", 21));
    CHECK(!press(L"甲", 50));
    pair.clear();
    CHECK(!press(L"甲", 70));
    // 用中文、单引号和重名覆盖参数绑定及去重场景。
    CHECK(GetFileAttributesW(args[1]) == INVALID_FILE_ATTRIBUTES);
    Store db;
    CHECK(db.open(args[1], L"2026-01-01 07:00:00"));
    CHECK(db.inventory({L"图标'甲", L"移出", L"图标'甲"}, L"2026-01-01 08:00:00"));
    CHECK(db.count(L"图标'甲", L"2026-01-01 10:00:00"));
    CHECK(db.count(L"图标'甲", L"2026-01-01 12:00:00"));
    CHECK(db.count(L"图标'甲", L"2026-01-02 08:00:00"));
    CHECK(db.inventory({L"图标'甲", L"新增"}, L"2026-01-02 09:00:00"));
    std::puts("Native pairing and storage OK");
    return 0;
}
