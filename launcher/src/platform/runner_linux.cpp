#include "platform/runner.hpp"
#include "platform/fs.hpp"

#include <algorithm>
#include <cctype>
#include <csignal>
#include <cstdlib>
#include <dirent.h>
#include <fcntl.h>
#include <fstream>
#include <sys/stat.h>
#include <unistd.h>

namespace mbx {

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
    uid_t my_uid = getuid();
    pid_t my_pid = getpid();

    DIR* proc = opendir("/proc");
    if (!proc) return;
    struct dirent* ent = nullptr;
    while ((ent = readdir(proc)) != nullptr) {
        if (!std::isdigit(static_cast<unsigned char>(ent->d_name[0]))) continue;
        pid_t pid = static_cast<pid_t>(std::atoi(ent->d_name));
        if (pid <= 1 || pid == my_pid) continue;

        std::string proc_dir = std::string("/proc/") + ent->d_name;
        struct stat st {};
        if (stat(proc_dir.c_str(), &st) != 0 || st.st_uid != my_uid) continue;

        std::ifstream cmdline_in(proc_dir + "/cmdline", std::ios::binary);
        std::string cmdline((std::istreambuf_iterator<char>(cmdline_in)), std::istreambuf_iterator<char>());
        for (char& c : cmdline) if (c == '\0') c = ' ';

        std::ifstream comm_in(proc_dir + "/comm");
        std::string comm;
        std::getline(comm_in, comm);

        if (comm == process_name || cmdline.find(process_name) != std::string::npos) {
            kill(pid, SIGTERM);
        }
    }
    closedir(proc);
}

bool launch_client_process(const PackageEntry& pkg,
                           const std::string& version_dir,
                           const std::vector<std::string>& args,
                           const Settings& settings,
                           std::string& out_error,
                           const std::string& log_tag,
                           bool is_studio) {
    std::string exe_full = path_join(version_dir, pkg.exe);
    if (!is_regular_file(exe_full)) {
        out_error = "Client executable not found: " + exe_full;
        return false;
    }

    std::vector<std::string> argv;
    if (pkg.wine) {
        std::string wine_bin = settings.wine_binary.empty() ? "wine" : settings.wine_binary;
        argv.push_back(wine_bin);
        argv.push_back(exe_full);
    } else {
        set_executable(exe_full);
        if (exe_full.size() >= 3 && exe_full.compare(exe_full.size() - 3, 3, ".sh") == 0) {
            argv.push_back("/bin/sh");
            argv.push_back(exe_full);
        } else {
            argv.push_back(exe_full);
        }
    }
    for (const auto& a : args) argv.push_back(a);

    if (!settings.multi_instance && !pkg.process_name.empty()) {
        kill_stale_processes(pkg.process_name);
    }

    // Prepare argv, merged environment, and per-client log path before fork() for async-signal safety.
    std::string merged_overrides;
    if (pkg.wine && !pkg.wine_dll_overrides.empty()) {
        const char* cur = std::getenv("WINEDLLOVERRIDES");
        merged_overrides = merge_wine_dll_overrides(cur ? cur : "", pkg.wine_dll_overrides);
    }
    std::string client_log_path;
    if (!log_tag.empty()) {
        std::string log_dir = path_join(get_data_root(), "logs");
        std::string derr;
        create_directories(log_dir, derr);
        client_log_path = path_join(log_dir, "client-" + log_tag + ".log");
    }
    std::string qt_plugins_dir;
    if (!pkg.wine) {
        std::string candidate = path_join(version_dir, "plugins");
        if (is_directory(candidate)) {
            qt_plugins_dir = candidate;
        }
    }
    std::vector<char*> cargs;
    cargs.reserve(argv.size() + 1);
    for (const auto& a : argv) cargs.push_back(const_cast<char*>(a.c_str()));
    cargs.push_back(nullptr);

    pid_t pid = fork();
    if (pid < 0) {
        out_error = "Could not start child process (fork failed)";
        return false;
    }
    if (pid == 0) {
        setsid();
        if (!client_log_path.empty()) {
            int log_fd = open(client_log_path.c_str(), O_WRONLY | O_CREAT | O_TRUNC, 0644);
            if (log_fd >= 0) {
                dup2(log_fd, STDOUT_FILENO);
                dup2(log_fd, STDERR_FILENO);
                if (log_fd > 2) close(log_fd);
            }
        }
        if (chdir(version_dir.c_str()) != 0) {
            _exit(126);
        }
        if (!qt_plugins_dir.empty()) {
            setenv("QT_PLUGIN_PATH", qt_plugins_dir.c_str(), 1);
        }
        if (settings.linux_display == "wayland") {
            // Use Wine's native Wayland driver (winewayland.drv) by unsetting DISPLAY for Wine clients only.
            // Native X11 clients like 2009E keep DISPLAY intact.
            if (pkg.wine) {
                unsetenv("DISPLAY");
            }
        } else if (settings.linux_display == "x11" && is_studio) {
            // Force Studio (Wine/Qt/SDL/GTK) onto XWayland/X11; player clients keep session defaults.
            unsetenv("WAYLAND_DISPLAY");
            setenv("SDL_VIDEODRIVER", "x11", 1);
            setenv("QT_QPA_PLATFORM", "xcb", 1);
            setenv("GDK_BACKEND", "x11", 1);
        }
        if (pkg.wine) {
            if (!settings.wine_prefix.empty()) {
                setenv("WINEPREFIX", settings.wine_prefix.c_str(), 1);
            }
            if (!merged_overrides.empty()) {
                setenv("WINEDLLOVERRIDES", merged_overrides.c_str(), 1);
            }
        }
        execvp(cargs[0], cargs.data());
        _exit(127);
    }

    log_info("Launched process pid=" + std::to_string(pid) + " exe=" + exe_full +
             (client_log_path.empty() ? "" : (" log=" + client_log_path)));
    return true;
}

bool relaunch_self(const std::string& exe_path, const std::vector<std::string>& args, std::string& out_error) {
    set_executable(exe_path);
    std::vector<char*> cargs;
    cargs.push_back(const_cast<char*>(exe_path.c_str()));
    for (const auto& a : args) cargs.push_back(const_cast<char*>(a.c_str()));
    cargs.push_back(nullptr);
    execv(exe_path.c_str(), cargs.data());
    out_error = "Failed to re-execute updated launcher: " + exe_path;
    return false;
}

bool open_external(const std::string& target) {
    pid_t pid = fork();
    if (pid == 0) {
        setsid();
        int devnull = open("/dev/null", O_WRONLY);
        if (devnull >= 0) {
            dup2(devnull, STDOUT_FILENO);
            dup2(devnull, STDERR_FILENO);
            if (devnull > 2) close(devnull);
        }
        execlp("xdg-open", "xdg-open", target.c_str(), static_cast<char*>(nullptr));
        _exit(127);
    }
    return pid > 0;
}

} // namespace mbx
