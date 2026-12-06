#pragma once

#include "core/launcher.hpp"
#include "core/manifest.hpp"

#include <cstdint>
#include <string>
#include <vector>

namespace mbx {

struct SchemeStatusRow {
    std::string name;
    std::string friendly_name;
    bool legacy = false;
    bool registered = false;
};

enum class VersionInstallState {
    NotInstalled,
    Installed,
    UpdateAvailable,
};

struct VersionRow {
    std::string id;
    std::string name;
    std::string version;
    std::string kind;
    bool supports_app = false;
    bool wine = false;
    VersionInstallState state = VersionInstallState::NotInstalled;
    uint64_t disk_bytes = 0;
    uint64_t remote_bytes = 0;
    std::string install_dir;
};

// Shared view-model snapshot used by both the Windows (Win32/GDI+) and Linux (X11/Xft) standalone windows.
struct MainWindowSnapshot {
    bool manifest_loaded = false;
    bool manifest_from_cache = false;
    std::string manifest_error;
    Manifest manifest;
    std::vector<SchemeStatusRow> schemes;
    std::vector<VersionRow> versions;
    uint64_t cache_bytes = 0;
    // True when at least one manifest client defines verified renderer / non-2009 FPS FFlag keys.
    bool any_renderer_fflag = false;
    bool any_non2009_fps_fflag = false;
};

// Refreshes manifest + URI registration status + installed version sizes from disk.
MainWindowSnapshot build_window_snapshot(LauncherCore& core, bool fetch_remote);

// Opens the standalone 920x620 launcher window (Launch / Versions / Settings).
int run_main_window(LauncherCore& core);

} // namespace mbx
