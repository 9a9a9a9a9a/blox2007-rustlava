#include "platform/fs.hpp"

#include <windows.h>
#include <shlobj.h>

#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <ctime>
#include <filesystem>
#include <fstream>
#include <mutex>

namespace fs = std::filesystem;

namespace mbx {

namespace {
std::mutex g_log_mutex;
}

std::wstring utf8_to_wide(const std::string& s) {
    if (s.empty()) return L"";
    int len = MultiByteToWideChar(CP_UTF8, 0, s.data(), static_cast<int>(s.size()), nullptr, 0);
    if (len <= 0) return L"";
    std::wstring w(static_cast<size_t>(len), L'\0');
    MultiByteToWideChar(CP_UTF8, 0, s.data(), static_cast<int>(s.size()), &w[0], len);
    return w;
}

std::string wide_to_utf8(const std::wstring& w) {
    if (w.empty()) return "";
    int len = WideCharToMultiByte(CP_UTF8, 0, w.data(), static_cast<int>(w.size()), nullptr, 0, nullptr, nullptr);
    if (len <= 0) return "";
    std::string s(static_cast<size_t>(len), '\0');
    WideCharToMultiByte(CP_UTF8, 0, w.data(), static_cast<int>(w.size()), &s[0], len, nullptr, nullptr);
    return s;
}

std::string get_data_root() {
    wchar_t override_buf[MAX_PATH];
    DWORD n = GetEnvironmentVariableW(L"BLOX2007_DATA_DIR", override_buf, MAX_PATH);
    if (n > 0 && n < MAX_PATH) {
        return wide_to_utf8(std::wstring(override_buf, n));
    }
    wchar_t appdata[MAX_PATH];
    if (SUCCEEDED(SHGetFolderPathW(nullptr, CSIDL_LOCAL_APPDATA, nullptr, SHGFP_TYPE_CURRENT, appdata))) {
        return path_join(wide_to_utf8(appdata), "Blox2007");
    }
    n = GetEnvironmentVariableW(L"LOCALAPPDATA", override_buf, MAX_PATH);
    if (n > 0 && n < MAX_PATH) {
        return path_join(wide_to_utf8(std::wstring(override_buf, n)), "Blox2007");
    }
    return "C:\\Blox2007";
}

std::string get_self_exe_path() {
    wchar_t buf[32768];
    DWORD len = GetModuleFileNameW(nullptr, buf, 32768);
    if (len == 0 || len >= 32768) return "";
    return wide_to_utf8(std::wstring(buf, len));
}

std::string path_join(const std::string& a, const std::string& b) {
    if (a.empty()) return b;
    if (b.empty()) return a;
    if (a.back() == '\\' || a.back() == '/') return a + b;
    return a + "\\" + b;
}

std::string path_dirname(const std::string& p) {
    size_t pos = p.find_last_of("\\/");
    if (pos == std::string::npos) return ".";
    if (pos == 0) return p.substr(0, 1);
    return p.substr(0, pos);
}

std::string path_basename(const std::string& p) {
    size_t pos = p.find_last_of("\\/");
    return pos == std::string::npos ? p : p.substr(pos + 1);
}

bool path_exists(const std::string& p) {
    DWORD attr = GetFileAttributesW(utf8_to_wide(p).c_str());
    return attr != INVALID_FILE_ATTRIBUTES;
}

bool is_directory(const std::string& p) {
    DWORD attr = GetFileAttributesW(utf8_to_wide(p).c_str());
    return attr != INVALID_FILE_ATTRIBUTES && (attr & FILE_ATTRIBUTE_DIRECTORY) != 0;
}

bool is_regular_file(const std::string& p) {
    DWORD attr = GetFileAttributesW(utf8_to_wide(p).c_str());
    return attr != INVALID_FILE_ATTRIBUTES && (attr & FILE_ATTRIBUTE_DIRECTORY) == 0;
}

uint64_t file_size(const std::string& p) {
    WIN32_FILE_ATTRIBUTE_DATA data {};
    if (!GetFileAttributesExW(utf8_to_wide(p).c_str(), GetFileExInfoStandard, &data)) return 0;
    return (static_cast<uint64_t>(data.nFileSizeHigh) << 32) | data.nFileSizeLow;
}

uint64_t directory_size(const std::string& dir) {
    std::error_code ec;
    fs::path root(utf8_to_wide(dir));
    if (!fs::is_directory(root, ec)) return 0;
    uint64_t total = 0;
    for (auto it = fs::recursive_directory_iterator(root, fs::directory_options::skip_permission_denied, ec);
         !ec && it != fs::recursive_directory_iterator(); it.increment(ec)) {
        std::error_code fec;
        if (it->is_regular_file(fec)) {
            auto s = it->file_size(fec);
            if (!fec) total += static_cast<uint64_t>(s);
        }
    }
    return total;
}

bool create_directories(const std::string& dir, std::string& out_error) {
    if (dir.empty()) return true;
    std::error_code ec;
    fs::create_directories(fs::path(utf8_to_wide(dir)), ec);
    if (ec) {
        out_error = "Could not create directory " + dir + ": " + ec.message();
        return false;
    }
    return true;
}

bool remove_file(const std::string& path) {
    return DeleteFileW(utf8_to_wide(path).c_str()) != FALSE;
}

bool remove_all(const std::string& path, std::string& out_error) {
    std::error_code ec;
    fs::remove_all(fs::path(utf8_to_wide(path)), ec);
    if (ec) {
        out_error = "Could not remove " + path + ": " + ec.message();
        return false;
    }
    return true;
}

bool rename_replace(const std::string& from, const std::string& to, std::string& out_error) {
    if (MoveFileExW(utf8_to_wide(from).c_str(), utf8_to_wide(to).c_str(),
                    MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)) {
        return true;
    }
    DWORD e = GetLastError();
    out_error = "Could not move " + from + " to " + to + " (error " + std::to_string(e) + ")";
    return false;
}

bool copy_file_replace(const std::string& from, const std::string& to, std::string& out_error) {
    if (!create_directories(path_dirname(to), out_error)) return false;
    std::string tmp = to + ".tmp." + std::to_string(GetCurrentProcessId());
    if (!CopyFileW(utf8_to_wide(from).c_str(), utf8_to_wide(tmp).c_str(), FALSE)) {
        out_error = "Could not copy " + from + " to " + to + " (error " + std::to_string(GetLastError()) + ")";
        return false;
    }
    if (!rename_replace(tmp, to, out_error)) {
        remove_file(tmp);
        return false;
    }
    return true;
}

bool set_executable(const std::string&) {
    return true;
}

bool read_file_to_string(const std::string& path, std::string& out, std::string& out_error) {
    HANDLE hf = CreateFileW(utf8_to_wide(path).c_str(), GENERIC_READ, FILE_SHARE_READ, nullptr,
                            OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (hf == INVALID_HANDLE_VALUE) {
        out_error = "Could not open file: " + path;
        return false;
    }
    LARGE_INTEGER sz {};
    if (!GetFileSizeEx(hf, &sz)) {
        CloseHandle(hf);
        out_error = "Could not query file size: " + path;
        return false;
    }
    out.resize(static_cast<size_t>(sz.QuadPart));
    size_t offset = 0;
    while (offset < out.size()) {
        DWORD chunk = static_cast<DWORD>(std::min<size_t>(out.size() - offset, 1024 * 1024));
        DWORD read_n = 0;
        if (!ReadFile(hf, &out[offset], chunk, &read_n, nullptr) || read_n == 0) {
            CloseHandle(hf);
            out_error = "Failed reading file: " + path;
            return false;
        }
        offset += read_n;
    }
    CloseHandle(hf);
    return true;
}

bool write_file_atomic(const std::string& path, const std::string& data, std::string& out_error) {
    if (!create_directories(path_dirname(path), out_error)) return false;
    std::string tmp = path + ".tmp." + std::to_string(GetCurrentProcessId());
    HANDLE hf = CreateFileW(utf8_to_wide(tmp).c_str(), GENERIC_WRITE, 0, nullptr,
                            CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (hf == INVALID_HANDLE_VALUE) {
        out_error = "Could not open temporary file for writing: " + tmp;
        return false;
    }
    size_t offset = 0;
    while (offset < data.size()) {
        DWORD chunk = static_cast<DWORD>(std::min<size_t>(data.size() - offset, 1024 * 1024));
        DWORD written = 0;
        if (!WriteFile(hf, data.data() + offset, chunk, &written, nullptr) || written == 0) {
            CloseHandle(hf);
            remove_file(tmp);
            out_error = "Failed writing file: " + tmp;
            return false;
        }
        offset += written;
    }
    CloseHandle(hf);
    if (!rename_replace(tmp, path, out_error)) {
        remove_file(tmp);
        return false;
    }
    return true;
}

int64_t now_epoch_ms() {
    using namespace std::chrono;
    return duration_cast<milliseconds>(system_clock::now().time_since_epoch()).count();
}

int64_t now_epoch_sec() {
    using namespace std::chrono;
    return duration_cast<seconds>(system_clock::now().time_since_epoch()).count();
}

void log_line(const std::string& level, const std::string& msg) {
    std::lock_guard<std::mutex> lk(g_log_mutex);
    std::string log_dir = path_join(get_data_root(), "logs");
    std::string err;
    create_directories(log_dir, err);
    std::string log_path = path_join(log_dir, "launcher.log");
    if (file_size(log_path) > 2 * 1024 * 1024) {
        std::string old = log_path + ".old";
        rename_replace(log_path, old, err);
    }
    SYSTEMTIME st {};
    GetLocalTime(&st);
    char ts[32];
    std::snprintf(ts, sizeof(ts), "%04u-%02u-%02u %02u:%02u:%02u",
                  st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond);
    std::string line = "[" + std::string(ts) + "] [" + level + "] " + msg + "\r\n";
    HANDLE hf = CreateFileW(utf8_to_wide(log_path).c_str(), FILE_APPEND_DATA, FILE_SHARE_READ | FILE_SHARE_WRITE,
                            nullptr, OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (hf != INVALID_HANDLE_VALUE) {
        DWORD written = 0;
        WriteFile(hf, line.data(), static_cast<DWORD>(line.size()), &written, nullptr);
        CloseHandle(hf);
    }
}

void log_info(const std::string& msg) { log_line("INFO", msg); }
void log_error(const std::string& msg) { log_line("ERROR", msg); }

std::string format_bytes(uint64_t bytes) {
    char buf[64];
    if (bytes >= 1024ULL * 1024ULL * 1024ULL) {
        std::snprintf(buf, sizeof(buf), "%.2f GB", static_cast<double>(bytes) / (1024.0 * 1024.0 * 1024.0));
    } else if (bytes >= 1024ULL * 1024ULL) {
        std::snprintf(buf, sizeof(buf), "%.1f MB", static_cast<double>(bytes) / (1024.0 * 1024.0));
    } else if (bytes >= 1024ULL) {
        std::snprintf(buf, sizeof(buf), "%.1f KB", static_cast<double>(bytes) / 1024.0);
    } else {
        std::snprintf(buf, sizeof(buf), "%llu B", static_cast<unsigned long long>(bytes));
    }
    return buf;
}

} // namespace mbx
