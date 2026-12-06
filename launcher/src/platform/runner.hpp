#pragma once

#include "core/manifest.hpp"
#include "core/state.hpp"

#include <string>
#include <vector>

namespace mbx {

// Merges `addition` (e.g. "version=n,b") into an existing WINEDLLOVERRIDES string without duplicating it.
std::string merge_wine_dll_overrides(const std::string& existing, const std::string& addition);

// Builds a Windows command-line string with proper CreateProcessW escaping from argv.
std::string build_windows_cmdline(const std::vector<std::string>& argv);

// Closes running processes matching `process_name` owned by the current user (when multi-instance is off).
void kill_stale_processes(const std::string& process_name);

// Launches the installed client binary (native or via Wine on Linux) in `version_dir`.
// On Linux, stdout/stderr are redirected to <data_root>/logs/client-<log_tag>.log when log_tag is non-empty.
bool launch_client_process(const PackageEntry& pkg,
                           const std::string& version_dir,
                           const std::vector<std::string>& args,
                           const Settings& settings,
                           std::string& out_error,
                           const std::string& log_tag = "",
                           bool is_studio = false);

// Re-executes the launcher binary at `exe_path` with `args` (used after self-update).
bool relaunch_self(const std::string& exe_path, const std::vector<std::string>& args, std::string& out_error);

// Opens a URL or folder in the user's default browser / file manager.
bool open_external(const std::string& target);

} // namespace mbx
