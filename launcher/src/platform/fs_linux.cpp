#include "platform/fs.hpp"

#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <ctime>
#include <filesystem>
#include <fstream>
#include <mutex>

#include <sys/stat.h>
#include <unistd.h>

namespace fs = std::filesystem;

namespace mbx {

namespace {
std::mutex g_log_mutex;
}

std::string get_data_root() {
    if (const char* override_dir = std::getenv("BLOX2007_DATA_DIR"); override_dir && override_dir[0] != '\0') {
        return std::string(override_dir);
    }
    if (const char* xdg = std::getenv("XDG_DATA_HOME"); xdg && xdg[0] != '\0') {
        return path_join(xdg, "blox2007");
    }
    if (const char* home = std::getenv("HOME"); home && home[0] != '\0') {
        return path_join(path_join(home, ".local/share"), "blox2007");
    }
    return "/tmp/blox2007";
}

std::string get_self_exe_path() {
    char buf[4096];
    ssize_t n = readlink("/proc/self/exe", buf, sizeof(buf) - 1);
    if (n > 0) {
        buf[n] = '\0';
        return std::string(buf);
    }
    return "";
}

std::string path_join(const std::string& a, const std::string& b) {
    if (a.empty()) return b;
    if (b.empty()) return a;
    if (a.back() == '/') return a + b;
    return a + "/" + b;
}

std::string path_dirname(const std::string& p) {
    size_t pos = p.find_last_of('/');
    if (pos == std::string::npos) return ".";
    if (pos == 0) return "/";
    return p.substr(0, pos);
}

std::string path_basename(const std::string& p) {
    size_t pos = p.find_last_of('/');
    return pos == std::string::npos ? p : p.substr(pos + 1);
}

bool path_exists(const std::string& p) {
    std::error_code ec;
    return fs::exists(fs::path(p), ec) || fs::is_symlink(fs::path(p), ec);
}

bool is_directory(const std::string& p) {
    std::error_code ec;
    return fs::is_directory(fs::path(p), ec);
}

bool is_regular_file(const std::string& p) {
    std::error_code ec;
    return fs::is_regular_file(fs::path(p), ec);
}

uint64_t file_size(const std::string& p) {
    std::error_code ec;
    auto sz = fs::file_size(fs::path(p), ec);
    return ec ? 0 : static_cast<uint64_t>(sz);
}

uint64_t directory_size(const std::string& dir) {
    std::error_code ec;
    if (!fs::is_directory(dir, ec)) return 0;
    uint64_t total = 0;
    for (auto it = fs::recursive_directory_iterator(dir, fs::directory_options::skip_permission_denied, ec);
         !ec && it != fs::recursive_directory_iterator(); it.increment(ec)) {
        std::error_code fec;
        if (!it->is_symlink(fec) && it->is_regular_file(fec)) {
            auto s = it->file_size(fec);
            if (!fec) total += static_cast<uint64_t>(s);
        }
    }
    return total;
}

bool create_directories(const std::string& dir, std::string& out_error) {
    if (dir.empty()) return true;
    std::error_code ec;
    fs::create_directories(fs::path(dir), ec);
    if (ec) {
        out_error = "Could not create directory " + dir + ": " + ec.message();
        return false;
    }
    return true;
}

bool remove_file(const std::string& path) {
    std::error_code ec;
    return fs::remove(fs::path(path), ec);
}

bool remove_all(const std::string& path, std::string& out_error) {
    std::error_code ec;
    fs::remove_all(fs::path(path), ec);
    if (ec) {
        out_error = "Could not remove " + path + ": " + ec.message();
        return false;
    }
    return true;
}

bool rename_replace(const std::string& from, const std::string& to, std::string& out_error) {
    std::error_code ec;
    fs::rename(fs::path(from), fs::path(to), ec);
    if (ec) {
        out_error = "Could not rename " + from + " to " + to + ": " + ec.message();
        return false;
    }
    return true;
}

bool copy_file_replace(const std::string& from, const std::string& to, std::string& out_error) {
    std::string dir = path_dirname(to);
    if (!create_directories(dir, out_error)) return false;
    std::string tmp = to + ".tmp." + std::to_string(getpid());
    std::error_code ec;
    fs::copy_file(fs::path(from), fs::path(tmp), fs::copy_options::overwrite_existing, ec);
    if (ec) {
        out_error = "Could not copy " + from + " to " + to + ": " + ec.message();
        return false;
    }
    struct stat st {};
    if (stat(from.c_str(), &st) == 0) {
        chmod(tmp.c_str(), st.st_mode & 0777);
    }
    return rename_replace(tmp, to, out_error);
}

bool set_executable(const std::string& path) {
    struct stat st {};
    if (stat(path.c_str(), &st) != 0) return false;
    return chmod(path.c_str(), (st.st_mode & 0777) | 0755) == 0;
}

bool read_file_to_string(const std::string& path, std::string& out, std::string& out_error) {
    std::ifstream in(path, std::ios::binary);
    if (!in) {
        out_error = "Could not open file: " + path;
        return false;
    }
    out.assign((std::istreambuf_iterator<char>(in)), std::istreambuf_iterator<char>());
    if (in.bad()) {
        out_error = "Failed reading file: " + path;
        return false;
    }
    return true;
}

bool write_file_atomic(const std::string& path, const std::string& data, std::string& out_error) {
    if (!create_directories(path_dirname(path), out_error)) return false;
    std::string tmp = path + ".tmp." + std::to_string(getpid());
    {
        std::ofstream out(tmp, std::ios::binary | std::ios::trunc);
        if (!out) {
            out_error = "Could not open temporary file for writing: " + tmp;
            return false;
        }
        out.write(data.data(), static_cast<std::streamsize>(data.size()));
        if (!out) {
            out_error = "Failed writing file: " + tmp;
            remove_file(tmp);
            return false;
        }
    }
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
    std::time_t t = std::time(nullptr);
    std::tm tm_val {};
    localtime_r(&t, &tm_val);
    char ts[32];
    std::strftime(ts, sizeof(ts), "%Y-%m-%d %H:%M:%S", &tm_val);
    std::ofstream out(log_path, std::ios::app);
    if (out) {
        out << "[" << ts << "] [" << level << "] " << msg << "\n";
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
