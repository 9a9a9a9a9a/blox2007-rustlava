#include "platform/runner.hpp"
#include "platform/fs.hpp"

#include <windows.h>
#include <shellapi.h>
#include <tlhelp32.h>

#include <algorithm>
#include <cctype>

namespace mbx {

namespace {

std::string to_lower(std::string s) {
    for (char& c : s) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    return s;
}

} // namespace

std::string merge_wine_dll_overrides(const std::string& existing, const std::string& addition) {
    if (addition.empty()) return existing;
    if (existing.empty()) return addition;
    if (existing.find(addition) != std::string::npos) return existing;
    if (existing.back() == ';') return existing + addition;
    return existing + ";" + addition;
}

std::string build_windows_cmdline(const std::vector<std::string>& argv) {
    std::string cmd;
    for (size_t i = 0; i < argv.size(); ++i) {
        if (i > 0) cmd.push_back(' ');
        const std::string& a = argv[i];
        bool need_quote = a.empty() || a.find_first_of(" \t\n\v\"") != std::string::npos;
        if (!need_quote) {
            cmd += a;
            continue;
        }
        cmd.push_back('"');
        size_t backslashes = 0;
        for (char c : a) {
            if (c == '\\') {
                ++backslashes;
            } else if (c == '"') {
                cmd.append(backslashes * 2 + 1, '\\');
                cmd.push_back('"');
                backslashes = 0;
            } else {
                cmd.append(backslashes, '\\');
                backslashes = 0;
                cmd.push_back(c);
            }
        }
        cmd.append(backslashes * 2, '\\');
        cmd.push_back('"');
    }
    return cmd;
}

void kill_stale_processes(const std::string& process_name) {
    if (process_name.empty()) return;
    std::string target = to_lower(process_name);
    DWORD self_pid = GetCurrentProcessId();

    HANDLE snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if (snap == INVALID_HANDLE_VALUE) return;

    PROCESSENTRY32W pe {};
    pe.dwSize = sizeof(pe);
    if (Process32FirstW(snap, &pe)) {
        do {
            if (pe.th32ProcessID == self_pid) continue;
            std::string name = to_lower(wide_to_utf8(pe.szExeFile));
            if (name == target) {
                HANDLE hp = OpenProcess(PROCESS_TERMINATE, FALSE, pe.th32ProcessID);
                if (hp) {
                    TerminateProcess(hp, 0);
                    CloseHandle(hp);
                }
            }
        } while (Process32NextW(snap, &pe));
    }
    CloseHandle(snap);
}

bool launch_client_process(const PackageEntry& pkg,
                           const std::string& version_dir,
                           const std::vector<std::string>& args,
                           const Settings& settings,
                           std::string& out_error,
                           const std::string& log_tag,
                           bool) {
    std::string exe_full = path_join(version_dir, pkg.exe);
    if (!is_regular_file(exe_full)) {
        out_error = "Client executable not found: " + exe_full;
        return false;
    }

    if (!settings.multi_instance && !pkg.process_name.empty()) {
        kill_stale_processes(pkg.process_name);
        Sleep(150);
    }

    HANDLE h_mutex = nullptr;
    if (settings.multi_instance) {
        h_mutex = CreateMutexW(nullptr, TRUE, L"ROBLOX_singletonMutex");
    }

    std::vector<std::string> full_argv;
    full_argv.push_back(exe_full);
    for (const auto& a : args) full_argv.push_back(a);

    std::string cmd_utf8 = build_windows_cmdline(full_argv);
    std::wstring wcmd = utf8_to_wide(cmd_utf8);
    std::wstring wdir = utf8_to_wide(version_dir);
    std::wstring wexe = utf8_to_wide(exe_full);

    std::string client_log_path;
    HANDLE h_log = INVALID_HANDLE_VALUE;
    if (!log_tag.empty()) {
        std::string log_dir = path_join(get_data_root(), "logs");
        std::string derr;
        create_directories(log_dir, derr);
        client_log_path = path_join(log_dir, "client-" + log_tag + ".log");
        SECURITY_ATTRIBUTES sa {};
        sa.nLength = sizeof(sa);
        sa.bInheritHandle = TRUE;
        h_log = CreateFileW(utf8_to_wide(client_log_path).c_str(),
                            GENERIC_WRITE,
                            FILE_SHARE_READ | FILE_SHARE_WRITE,
                            &sa,
                            CREATE_ALWAYS,
                            FILE_ATTRIBUTE_NORMAL,
                            nullptr);
        if (h_log != INVALID_HANDLE_VALUE) {
            std::string header = "[Launcher] " + cmd_utf8 + "\r\n";
            DWORD written = 0;
            WriteFile(h_log, header.data(), static_cast<DWORD>(header.size()), &written, nullptr);
        }
    }

    STARTUPINFOW si {};
    si.cb = sizeof(si);
    BOOL inherit_handles = FALSE;
    if (h_log != INVALID_HANDLE_VALUE) {
        si.dwFlags = STARTF_USESTDHANDLES;
        si.hStdInput = INVALID_HANDLE_VALUE;
        si.hStdOutput = h_log;
        si.hStdError = h_log;
        inherit_handles = TRUE;
    }
    PROCESS_INFORMATION pi {};

    std::vector<wchar_t> cmd_mut(wcmd.begin(), wcmd.end());
    cmd_mut.push_back(L'\0');

    BOOL ok = CreateProcessW(
        wexe.c_str(),
        cmd_mut.data(),
        nullptr, nullptr, inherit_handles,
        CREATE_DEFAULT_ERROR_MODE,
        nullptr,
        wdir.c_str(),
        &si, &pi);

    if (h_log != INVALID_HANDLE_VALUE) {
        CloseHandle(h_log);
    }

    if (!ok) {
        DWORD err = GetLastError();
        if (h_mutex) CloseHandle(h_mutex);
        out_error = "Could not start " + pkg.exe + " (Windows error " + std::to_string(err) + ")";
        return false;
    }

    if (h_mutex) {
        WaitForInputIdle(pi.hProcess, 4000);
        ReleaseMutex(h_mutex);
        CloseHandle(h_mutex);
    }

    log_info("Launched Windows process pid=" + std::to_string(pi.dwProcessId) + " exe=" + exe_full +
             (client_log_path.empty() ? "" : (" log=" + client_log_path)));
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    return true;
}

bool relaunch_self(const std::string& exe_path, const std::vector<std::string>& args, std::string& out_error) {
    std::vector<std::string> full_argv;
    full_argv.push_back(exe_path);
    for (const auto& a : args) full_argv.push_back(a);

    std::wstring wcmd = utf8_to_wide(build_windows_cmdline(full_argv));
    std::wstring wexe = utf8_to_wide(exe_path);
    std::wstring wdir = utf8_to_wide(path_dirname(exe_path));
    std::vector<wchar_t> cmd_mut(wcmd.begin(), wcmd.end());
    cmd_mut.push_back(L'\0');

    STARTUPINFOW si {};
    si.cb = sizeof(si);
    PROCESS_INFORMATION pi {};
    if (!CreateProcessW(wexe.c_str(), cmd_mut.data(), nullptr, nullptr, FALSE, 0, nullptr, wdir.c_str(), &si, &pi)) {
        out_error = "Failed to relaunch updated launcher (Windows error " + std::to_string(GetLastError()) + ")";
        return false;
    }
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    return true;
}

bool open_external(const std::string& target) {
    HINSTANCE res = ShellExecuteW(nullptr, L"open", utf8_to_wide(target).c_str(), nullptr, nullptr, SW_SHOWNORMAL);
    return reinterpret_cast<intptr_t>(res) > 32;
}

} // namespace mbx
