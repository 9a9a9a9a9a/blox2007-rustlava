#include "core/launcher.hpp"
#include "core/manifest.hpp"
#include "core/sha256.hpp"
#include "core/state.hpp"
#include "core/uri.hpp"
#include "platform/fs.hpp"
#include "platform/registry.hpp"
#include "ui/common_window_model.hpp"
#include "ui/progress_dialog.hpp"

#include <cstdio>
#include <string>
#include <vector>

#ifdef _WIN32
#include <windows.h>
#include <shellapi.h>
#endif

namespace {

int run_main(const std::vector<std::string>& args) {
    bool post_update = false;
    bool flag_version = false;
    bool flag_register = false;
    bool flag_uninstall = false;
    bool flag_self_test = false;
    bool flag_menu = false;
    std::string direct_client;
    std::string direct_mode;
    std::string launch_uri;

    for (size_t i = 0; i < args.size(); ++i) {
        const std::string& a = args[i];
        if (a == "--post-update") {
            post_update = true;
        } else if (a == "--version" || a == "-v") {
            flag_version = true;
        } else if (a == "--register" || a == "-register") {
            flag_register = true;
        } else if (a == "--uninstall" || a == "--unregister" || a == "-uninstall") {
            flag_uninstall = true;
        } else if (a == "--self-test") {
            flag_self_test = true;
        } else if (a == "--menu" || a == "-menu" || a == "-settings") {
            flag_menu = true;
        } else if (a == "--launch" && i + 1 < args.size()) {
            direct_client = args[++i];
            if (i + 1 < args.size() && args[i + 1].rfind("--", 0) != 0) {
                direct_mode = args[++i];
            }
        } else if (a.find("://") != std::string::npos ||
                   a.rfind("roblox-june2007", 0) == 0 ||
                   a.find("+launchmode:") != std::string::npos) {
            launch_uri = a;
        }
    }

    if (flag_version) {
        std::printf("Blox2007 Launcher %s (%s/%s)\n",
                    mbx::kLauncherVersion, mbx::current_os().c_str(), mbx::current_arch().c_str());
        return 0;
    }

    mbx::LauncherCore core(mbx::get_data_root());

    if (flag_self_test) {
        std::string h = mbx::sha256_string("blox2007");
        std::string err;
        mbx::Manifest m;
        const std::string sample =
            "<?xml version=\"1.0\"?><blox2007Manifest version=\"1\" baseUrl=\"http://127.0.0.1:8000\">"
            "<schemes><scheme name=\"roblox-june2007\" defaultClient=\"2007\"/></schemes>"
            "<clients><client id=\"2007\" name=\"ROBLOX\"><args mode=\"play\">-BaseUrl \"{baseUrl}\" -Script \"{joinUrl}\"</args></client></clients>"
            "</blox2007Manifest>";
        bool xml_ok = mbx::parse_manifest_xml(sample, m, err);
        mbx::LaunchUri u;
        bool uri_ok = mbx::parse_launch_uri("roblox-june2007:1+launchmode:play+clientversion:2007+placelauncherurl:http%3A%2F%2F127.0.0.1%3A8000%2FGame%2Fvisit.ashx", u, err);
        bool blocked_ok = mbx::is_forbidden_scheme("roblox-player") && !mbx::is_forbidden_scheme("roblox-june2007");
        std::printf("SELF_TEST ok=%d root=%s sha256=%s xml=%d uri=%d blocked=%d\n",
                    (xml_ok && uri_ok && blocked_ok) ? 1 : 0,
                    core.data_root().c_str(),
                    h.c_str(),
                    xml_ok ? 1 : 0,
                    uri_ok ? 1 : 0,
                    blocked_ok ? 1 : 0);
        return (xml_ok && uri_ok && blocked_ok) ? 0 : 2;
    }

    if (flag_uninstall) {
        mbx::Manifest m;
        bool from_cache = false;
        std::string err;
        if (!core.load_manifest(m, from_cache, err)) {
            m.schemes = {
                {"roblox-june2007", "ROBLOX (June 2007)", "2007", false},
                {"roblox-june2007-studio", "ROBLOX Studio (June 2007)", "2007", false},
            };
        }
        mbx::unregister_uri_schemes(m.schemes, err);
        mbx::show_standalone_message("ROBLOX Launcher",
                                     "Unregistered ROBLOX URI handlers and shortcuts. Client files remain in " + core.data_root() + ".",
                                     false);
        return 0;
    }

    if (flag_register) {
        return mbx::run_with_progress_dialog(core.settings(), "Registering ROBLOX Launcher...", [&](mbx::IProgressUi& ui) {
            std::string err;
            if (!core.ensure_self_installed(err)) {
                ui.show_message("ROBLOX Launcher", "Could not install launcher:\n\n" + err, true);
                return 1;
            }
            mbx::Manifest m;
            bool from_cache = false;
            if (!core.load_manifest(m, from_cache, err)) {
                ui.show_message("ROBLOX Launcher", "Could not fetch manifest:\n\n" + err, true);
                return 1;
            }
            if (!core.register_all_schemes(m, err)) {
                ui.show_message("ROBLOX Launcher", "Could not register URI schemes:\n\n" + err, true);
                return 1;
            }
            return 0;
        });
    }

    if (!launch_uri.empty()) {
        return mbx::run_with_progress_dialog(core.settings(), "Starting ROBLOX...", [&](mbx::IProgressUi& ui) {
            return core.handle_uri(launch_uri, args, post_update, ui);
        });
    }

    if (!direct_client.empty()) {
        std::string mode = direct_mode.empty() ? "ide" : direct_mode;
        return mbx::run_with_progress_dialog(core.settings(), "Starting ROBLOX...", [&](mbx::IProgressUi& ui) {
            return core.handle_direct_launch(direct_client, mode, ui);
        });
    }

    // Default / --menu: open the standalone 760x520 launcher window (Launch / Versions / Settings).
    (void)flag_menu;
    return mbx::run_main_window(core);
}

} // namespace

#ifdef _WIN32
int WINAPI wWinMain(HINSTANCE, HINSTANCE, PWSTR, int) {
    int argc = 0;
    LPWSTR* wargv = CommandLineToArgvW(GetCommandLineW(), &argc);
    std::vector<std::string> args;
    if (wargv) {
        for (int i = 1; i < argc; ++i) {
            args.push_back(mbx::wide_to_utf8(wargv[i]));
        }
        LocalFree(wargv);
    }
    return run_main(args);
}
#else
int main(int argc, char** argv) {
    std::vector<std::string> args;
    for (int i = 1; i < argc; ++i) {
        args.emplace_back(argv[i]);
    }
    return run_main(args);
}
#endif
