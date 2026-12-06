#include "platform/registry.hpp"
#include "platform/fs.hpp"
#include "ui/app_icon_data.hpp"

#include <algorithm>
#include <cctype>
#include <cstdlib>
#include <fcntl.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

namespace mbx {

namespace {

std::string to_lower(std::string s) {
    for (char& c : s) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    return s;
}

std::string xdg_applications_dir() {
    if (const char* override_dir = std::getenv("BLOX2007_APPS_DIR"); override_dir && override_dir[0] != '\0') {
        return std::string(override_dir);
    }
    if (const char* xdg = std::getenv("XDG_DATA_HOME"); xdg && xdg[0] != '\0') {
        return path_join(xdg, "applications");
    }
    if (const char* home = std::getenv("HOME"); home && home[0] != '\0') {
        return path_join(home, ".local/share/applications");
    }
    return "/tmp/applications";
}

std::string desktop_dir() {
    if (const char* home = std::getenv("HOME"); home && home[0] != '\0') {
        return path_join(home, "Desktop");
    }
    return "";
}

void run_helper_silent(const std::vector<std::string>& argv) {
    if (argv.empty()) return;
    if (std::getenv("BLOX2007_SKIP_XDG_EXEC")) return;
    // Build argv array before fork() so the child performs only async-signal-safe syscalls.
    std::vector<char*> cargs;
    cargs.reserve(argv.size() + 1);
    for (const auto& a : argv) cargs.push_back(const_cast<char*>(a.c_str()));
    cargs.push_back(nullptr);

    pid_t pid = fork();
    if (pid == 0) {
        int devnull = open("/dev/null", O_WRONLY);
        if (devnull >= 0) {
            dup2(devnull, STDOUT_FILENO);
            dup2(devnull, STDERR_FILENO);
            if (devnull > 2) close(devnull);
        }
        execvp(cargs[0], cargs.data());
        _exit(127);
    } else if (pid > 0) {
        int status = 0;
        waitpid(pid, &status, 0);
    }
}

bool valid_scheme_chars(const std::string& s) {
    if (s.empty()) return false;
    for (char c : s) {
        if (!(std::isalnum(static_cast<unsigned char>(c)) || c == '-' || c == '.' || c == '_')) return false;
    }
    return true;
}

std::string xdg_icon_path() {
    std::string base;
    if (const char* override_dir = std::getenv("BLOX2007_APPS_DIR"); override_dir && override_dir[0] != '\0') {
        base = override_dir;
    } else if (const char* xdg = std::getenv("XDG_DATA_HOME"); xdg && xdg[0] != '\0') {
        base = xdg;
    } else if (const char* home = std::getenv("HOME"); home && home[0] != '\0') {
        base = path_join(home, ".local/share");
    } else {
        base = "/tmp";
    }
    return path_join(base, "icons/hicolor/128x128/apps/blox2007-launcher.png");
}

std::string ensure_desktop_icon() {
    std::string icon_path = xdg_icon_path();
    std::string err;
    std::string png(reinterpret_cast<const char*>(kAppIcon128Png), kAppIcon128PngSize);
    if (write_file_atomic(icon_path, png, err)) {
        return icon_path;
    }
    return "blox2007-launcher";
}

} // namespace

bool is_forbidden_scheme(const std::string& scheme) {
    std::string s = to_lower(scheme);
    return s == "roblox" || s == "roblox-player" || s == "roblox-studio";
}

bool register_uri_schemes(const std::vector<SchemeEntry>& schemes,
                          const std::string& launcher_exe_path,
                          std::string& out_error) {
    std::string apps_dir = xdg_applications_dir();
    if (!create_directories(apps_dir, out_error)) return false;

    std::string mime_types;
    std::vector<std::string> valid_schemes;
    for (const auto& sc : schemes) {
        std::string name = to_lower(sc.name);
        if (!valid_scheme_chars(name) || is_forbidden_scheme(name)) {
            continue;
        }
        valid_schemes.push_back(name);
        mime_types += "x-scheme-handler/" + name + ";";
    }

    std::string icon_ref = ensure_desktop_icon();
    std::string desktop_file = path_join(apps_dir, "blox2007-launcher.desktop");
    std::string content =
        "[Desktop Entry]\n"
        "Type=Application\n"
        "Name=Blox2007 Launcher\n"
        "Comment=Launch Blox2007 games and Studio\n"
        "Icon=" + icon_ref + "\n"
        "Exec=\"" + launcher_exe_path + "\" %u\n"
        "Terminal=false\n"
        "Categories=Game;\n";
    if (!mime_types.empty()) {
        content += "MimeType=" + mime_types + "\n";
    }
    if (!write_file_atomic(desktop_file, content, out_error)) return false;

    for (const auto& name : valid_schemes) {
        run_helper_silent({"xdg-mime", "default", "blox2007-launcher.desktop", "x-scheme-handler/" + name});
    }
    run_helper_silent({"update-desktop-database", apps_dir});
    return true;
}

bool unregister_uri_schemes(const std::vector<SchemeEntry>&, std::string& out_error) {
    std::string apps_dir = xdg_applications_dir();
    remove_file(path_join(apps_dir, "blox2007-launcher.desktop"));
    run_helper_silent({"update-desktop-database", apps_dir});

    std::string desk = desktop_dir();
    if (!desk.empty()) {
        remove_file(path_join(desk, "Blox2007 Launcher.desktop"));
    }
    (void)out_error;
    return true;
}

bool is_scheme_registered(const std::string& scheme, const std::string& expected_exe_path) {
    std::string name = to_lower(scheme);
    if (is_forbidden_scheme(name)) return false;
    std::string desktop_file = path_join(xdg_applications_dir(), "blox2007-launcher.desktop");
    std::string content, err;
    if (!read_file_to_string(desktop_file, content, err)) return false;
    if (content.find("x-scheme-handler/" + name + ";") == std::string::npos) return false;
    if (!expected_exe_path.empty() && content.find(expected_exe_path) == std::string::npos) return false;
    return true;
}

bool sync_shortcuts(const std::string& launcher_exe_path,
                    bool desktop_shortcut,
                    bool,
                    std::string& out_error) {
    std::string desk = desktop_dir();
    if (desk.empty() || !is_directory(desk)) return true;
    std::string link_path = path_join(desk, "Blox2007 Launcher.desktop");
    if (!desktop_shortcut) {
        remove_file(link_path);
        return true;
    }
    std::string icon_ref = ensure_desktop_icon();
    std::string content =
        "[Desktop Entry]\n"
        "Type=Application\n"
        "Name=Blox2007 Launcher\n"
        "Comment=Launch Blox2007 games and Studio\n"
        "Icon=" + icon_ref + "\n"
        "Exec=\"" + launcher_exe_path + "\"\n"
        "Terminal=false\n"
        "Categories=Game;\n";
    if (!write_file_atomic(link_path, content, out_error)) return false;
    chmod(link_path.c_str(), 0755);
    return true;
}

} // namespace mbx
