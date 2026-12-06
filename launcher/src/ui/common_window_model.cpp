#include "ui/common_window_model.hpp"

#include "core/sha256.hpp"
#include "platform/fs.hpp"
#include "platform/registry.hpp"
#include "ui/progress_dialog.hpp"

#include <chrono>
#include <thread>

namespace mbx {

MainWindowSnapshot build_window_snapshot(LauncherCore& core, bool fetch_remote) {
    MainWindowSnapshot snap;
    std::string err;

    if (fetch_remote) {
        snap.manifest_loaded = core.load_manifest(snap.manifest, snap.manifest_from_cache, err);
        if (!snap.manifest_loaded) snap.manifest_error = err;
    } else if (!core.state().cached_manifest_xml.empty()) {
        std::string perr;
        snap.manifest_loaded = parse_manifest_xml(core.state().cached_manifest_xml, snap.manifest, perr);
        snap.manifest_from_cache = true;
        if (!snap.manifest_loaded) snap.manifest_error = perr;
    }

    std::string expected_exe = core.installed_launcher_path();
    if (!is_regular_file(expected_exe)) expected_exe = get_self_exe_path();

    for (const auto& sc : snap.manifest.schemes) {
        if (is_forbidden_scheme(sc.name)) continue;
        SchemeStatusRow row;
        row.name = sc.name;
        row.friendly_name = sc.friendly_name;
        row.legacy = sc.legacy;
        row.registered = is_scheme_registered(sc.name, expected_exe);
        snap.schemes.push_back(std::move(row));
    }

    std::string os = current_os();
    for (const auto& c : snap.manifest.clients) {
        if (c.fflags && !c.fflag_keys.empty()) {
            if (c.fflag_keys.count("d3d11") || c.fflag_keys.count("vulkan") || c.fflag_keys.count("opengl")) {
                snap.any_renderer_fflag = true;
            }
            if (c.id != "2009" && c.fflag_keys.count("fps")) {
                snap.any_non2009_fps_fflag = true;
            }
        }
        const PackageEntry* pkg = c.package_for(os);
        if (!pkg) continue;
        VersionRow row;
        row.id = c.id;
        row.name = c.name;
        row.version = c.version;
        row.kind = c.kind;
        row.supports_app = c.supports_app;
        row.wine = pkg->wine;
        row.remote_bytes = pkg->size;
        row.install_dir = path_join(path_join(core.data_root(), "versions"), c.id);

        bool exe_ok = is_regular_file(path_join(row.install_dir, pkg->exe));
        auto it = core.state().installed.find(c.id);
        if (exe_ok) {
            row.disk_bytes = directory_size(row.install_dir);
            if (it != core.state().installed.end() &&
                !pkg->sha256.empty() &&
                !sha256_equals(it->second.sha256, pkg->sha256)) {
                row.state = VersionInstallState::UpdateAvailable;
            } else {
                row.state = VersionInstallState::Installed;
            }
        } else {
            row.state = VersionInstallState::NotInstalled;
        }
        snap.versions.push_back(std::move(row));
    }

    snap.cache_bytes = directory_size(path_join(core.data_root(), "downloads"));
    return snap;
}

#ifndef BLOX2007_TESTING
void preview_progress_dialog(const Settings& settings) {
    run_with_progress_dialog(settings, "Connecting to ROBLOX...", [](IProgressUi& ui) {
        ui.set_subtitle("Checking manifest");
        ui.set_progress(-1);
        for (int i = 0; i < 20 && !ui.cancel_token().load(); ++i) {
            std::this_thread::sleep_for(std::chrono::milliseconds(40));
        }
        if (ui.cancel_token().load()) return 0;

        ui.set_title("Installing ROBLOX...");
        for (int p = 0; p <= 100 && !ui.cancel_token().load(); p += 4) {
            ui.set_progress(p);
            uint64_t done = (52428800ULL * static_cast<uint64_t>(p)) / 100ULL;
            ui.set_subtitle(format_bytes(done) + " / 50.0 MB");
            std::this_thread::sleep_for(std::chrono::milliseconds(55));
        }
        if (ui.cancel_token().load()) return 0;

        ui.set_title("Starting ROBLOX...");
        ui.set_subtitle("Preview complete");
        ui.set_progress(100);
        for (int i = 0; i < 12 && !ui.cancel_token().load(); ++i) {
            std::this_thread::sleep_for(std::chrono::milliseconds(40));
        }
        return 0;
    });
}
#endif

} // namespace mbx
