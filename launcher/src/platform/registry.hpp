#pragma once

#include "core/manifest.hpp"

#include <string>
#include <vector>

namespace mbx {

// Returns true if a scheme is forbidden from being registered (stock Roblox schemes).
bool is_forbidden_scheme(const std::string& scheme);

// Registers all allowed schemes from `schemes` for the current user (no UAC/root),
// pointing to `launcher_exe_path`, plus per-user uninstall entry on Windows.
bool register_uri_schemes(const std::vector<SchemeEntry>& schemes,
                          const std::string& launcher_exe_path,
                          std::string& out_error);

// Unregisters all allowed schemes from `schemes` and removes per-user shortcuts/uninstall entry.
bool unregister_uri_schemes(const std::vector<SchemeEntry>& schemes, std::string& out_error);

// Returns true if `scheme` is currently registered to `expected_exe_path`.
bool is_scheme_registered(const std::string& scheme, const std::string& expected_exe_path);

// Creates or removes Desktop / Start Menu shortcuts for the launcher.
bool sync_shortcuts(const std::string& launcher_exe_path,
                    bool desktop_shortcut,
                    bool start_menu_shortcut,
                    std::string& out_error);

} // namespace mbx
