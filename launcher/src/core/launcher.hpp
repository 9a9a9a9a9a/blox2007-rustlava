#pragma once

#include "core/manifest.hpp"
#include "core/state.hpp"
#include "core/uri.hpp"
#include "ui/progress_dialog.hpp"

#include <string>
#include <vector>

namespace mbx {

class LauncherCore {
public:
    explicit LauncherCore(std::string data_root);

    const std::string& data_root() const { return data_root_; }
    Settings& settings() { return settings_; }
    const Settings& settings() const { return settings_; }
    State& state() { return state_; }
    const State& state() const { return state_; }

    // Canonical path of the installed launcher binary inside data_root.
    std::string installed_launcher_path() const;

    // Copies the running binary into data_root on first run (and cleans up any .old binary
    // left over from a prior Windows self-update).
    bool ensure_self_installed(std::string& out_error);

    // Fetches uri.xml from the server and caches it in state.json.
    // Falls back to the cached manifest if offline (sets out_from_cache = true).
    bool load_manifest(Manifest& out_manifest, bool& out_from_cache, std::string& out_error);

    // Registers all URI schemes listed in the manifest for the current user.
    bool register_all_schemes(const Manifest& manifest, std::string& out_error);

    // Checks if the manifest lists a newer launcher binary (SHA-256 differs).
    // If so, downloads, verifies, atomically swaps, and relaunches with `orig_args`.
    // Returns true if a relaunch was initiated (caller should exit immediately).
    bool maybe_self_update(const Manifest& manifest,
                           const std::vector<std::string>& orig_args,
                           IProgressUi& ui,
                           bool& out_updated_and_relaunched,
                           std::string& out_error);

    // Ensures `client` is downloaded, SHA-256 verified, and atomically extracted into versions/<id>.
    // Sets `out_did_install = true` if a download/install occurred.
    bool ensure_client_installed(const ClientEntry& client,
                                 const PackageEntry& pkg,
                                 bool force_reinstall,
                                 IProgressUi& ui,
                                 bool& out_did_install,
                                 std::string& out_error);

    int handle_uri(const std::string& raw_uri,
                   const std::vector<std::string>& orig_args,
                   bool skip_self_update,
                   IProgressUi& ui);

    // Direct launch of a client by id and mode (e.g. "2020"/"app-standalone" or "studio-2021"/"ide").
    int handle_direct_launch(const std::string& client_id,
                             const std::string& mode,
                             IProgressUi& ui);

    // Removes an installed client directory and its state entry.
    bool remove_client(const std::string& client_id, std::string& out_error);

    // Clears staging downloads folder.
    bool clear_download_cache(std::string& out_error);

private:
    std::string data_root_;
    Settings settings_;
    State state_;
};

} // namespace mbx
