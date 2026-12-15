#pragma once
#include "Desktop.h"

struct sqlite3;
struct sqlite3_stmt;

// 仅从系统目录加载 Windows 自带的 SQLite。所有 SQL 参数均使用绑定变量。
class Store {
    HMODULE module = nullptr;
    sqlite3* db = nullptr;
    int (*open16)(const void*, sqlite3**) = nullptr;
    int (*closeDb)(sqlite3*) = nullptr;
    int (*timeout)(sqlite3*, int) = nullptr;
    int (*exec)(sqlite3*, const char*, int (*)(void*, int, char**, char**), void*, char**) = nullptr;
    int (*prepare)(sqlite3*, const char*, int, sqlite3_stmt**, const char**) = nullptr;
    int (*bind)(sqlite3_stmt*, int, const void*, int, void (*)(void*)) = nullptr;
    int (*step)(sqlite3_stmt*) = nullptr;
    int (*finish)(sqlite3_stmt*) = nullptr;

    template<class T> bool load(T& dest, const char* name) {
        auto addr = GetProcAddress(module, name);
        static_assert(sizeof(dest) == sizeof(addr));
        memcpy(&dest, &addr, sizeof(addr));
        return dest != nullptr;
    }

    bool run(const char* sql) { return exec(db, sql, nullptr, nullptr, nullptr) == 0; }

    bool statement(const char* sql, const wchar_t* first, const wchar_t* second = nullptr) {
        sqlite3_stmt* stmt = nullptr;
        if (prepare(db, sql, -1, &stmt, nullptr)) return false;
        // 字符串在语句释放前一直有效，SQLite 无需另行复制。
        constexpr int done = 101;
        bool ok = !bind(stmt, 1, first, -1, nullptr) &&
            (!second || !bind(stmt, 2, second, -1, nullptr)) && step(stmt) == done;
        return finish(stmt) == 0 && ok;
    }

    bool commit(bool ok) {
        if (ok && run("COMMIT")) return true;
        run("ROLLBACK");
        return false;
    }

    bool observe(const wchar_t* name, const wchar_t* time) {
        return statement("INSERT OR IGNORE INTO icons(name,firstSeen,present) "
                         "VALUES(?1,substr(?2,1,10),1)", name, time);
    }

public:
    Store() = default;
    Store(const Store&) = delete;
    Store& operator=(const Store&) = delete;
    ~Store() {
        if (db) closeDb(db);
        if (module) FreeLibrary(module);
    }

    bool open(const std::wstring& path, const wchar_t* time) {
        module = LoadLibraryExW(L"winsqlite3.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
        if (!module || !load(open16, "sqlite3_open16") || !load(closeDb, "sqlite3_close") ||
            !load(timeout, "sqlite3_busy_timeout") || !load(exec, "sqlite3_exec") ||
            !load(prepare, "sqlite3_prepare_v2") || !load(bind, "sqlite3_bind_text16") ||
            !load(step, "sqlite3_step") || !load(finish, "sqlite3_finalize")) return false;

        return !open16(path.c_str(), &db) && !timeout(db, 200) &&
            run("PRAGMA cache_size=-128; BEGIN IMMEDIATE;") &&
            commit(run("CREATE TABLE IF NOT EXISTS info(id INTEGER PRIMARY KEY,started TEXT NOT NULL);"
                       "CREATE TABLE IF NOT EXISTS icons(name TEXT PRIMARY KEY,firstSeen TEXT NOT NULL,"
                       "present INTEGER NOT NULL) WITHOUT ROWID;"
                       "CREATE TABLE IF NOT EXISTS daily(name TEXT,day TEXT,hits INTEGER NOT NULL,"
                       "last TEXT NOT NULL,PRIMARY KEY(name,day)) WITHOUT ROWID;") &&
                   statement("INSERT OR IGNORE INTO info VALUES(1,?1)", time));
    }

    bool inventory(const Names& names, const wchar_t* time) {
        if (!run("BEGIN IMMEDIATE;")) return false;
        bool ok = run("CREATE TEMP TABLE IF NOT EXISTS visible(name TEXT PRIMARY KEY) WITHOUT ROWID;"
                      "DELETE FROM visible;");
        for (const auto& name : names) {
            if (!ok) break;
            ok = observe(name.c_str(), time) &&
                statement("INSERT OR IGNORE INTO visible VALUES(?1)", name.c_str());
        }
        // 只更新确实发生变化的状态。桌面未变时不写主数据库。
        return commit(ok && run("UPDATE icons SET present=1 WHERE present=0 AND name IN visible;"
                                "UPDATE icons SET present=0 WHERE present=1 AND name NOT IN visible;"));
    }

    bool count(const std::wstring& name, const wchar_t* time) {
        // 一次双击只改当天的一条汇总，历史再长也无需整体重写。
        if (!run("BEGIN IMMEDIATE;")) return false;
        return commit(observe(name.c_str(), time) &&
            statement("INSERT OR IGNORE INTO daily VALUES(?1,substr(?2,1,10),0,?2)", name.c_str(), time) &&
            statement("UPDATE daily SET hits=hits+1,last=?2 WHERE name=?1 AND day=substr(?2,1,10)",
                      name.c_str(), time));
    }
};
