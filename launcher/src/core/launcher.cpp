#include "core/launcher.hpp"

#include "core/archive.hpp"
#include "core/client_config.hpp"
#include "core/sha256.hpp"
#include "platform/fs.hpp"
#include "platform/http.hpp"
#include "platform/registry.hpp"
#include "platform/runner.hpp"

#include <algorithm>
#include <cctype>

namespace mbx {

namespace {

std::string normalize_cmp_path(std::string p) {
#ifdef _WIN32
    for (char& c : p) {
        if (c == '/') c = '\\';
        c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    }
#endif
    return p;
}

bool is_trusted_script_url(const std::string& url, const std::string& base_url) {
    if (url.empty()) return true;
    if (base_url.empty()) return false;
    std::string prefix = base_url;
    while (!prefix.empty() && prefix.back() == '/') prefix.pop_back();
    if (prefix.empty() || url.size() <= prefix.size()) return false;
    for (size_t i = 0; i < prefix.size(); ++i) {
        if (std::tolower(static_cast<unsigned char>(url[i])) !=
            std::tolower(static_cast<unsigned char>(prefix[i]))) {
            return false;
        }
    }
    return url[prefix.size()] == '/';
}

PackageEntry effective_package_for_mode(const PackageEntry& pkg, bool is_studio) {
    PackageEntry out = pkg;
    if (is_studio && !pkg.studio_exe.empty()) {
        out.exe = pkg.studio_exe;
        if (!pkg.studio_process_name.empty()) {
            out.process_name = pkg.studio_process_name;
        }
    }
    return out;
}

} // namespace

LauncherCore::LauncherCore(std::string data_root)
    : data_root_(std::move(data_root)),
      settings_(load_settings(data_root_)),
      state_(load_state(data_root_)) {}

std::string LauncherCore::installed_launcher_path() const {
#ifdef _WIN32
    return path_join(data_root_, "Blox2007Launcher.exe");
#else
    return path_join(data_root_, "blox2007-launcher");
#endif
}

bool LauncherCore::ensure_self_installed(std::string& out_error) {
    if (!create_directories(data_root_, out_error)) return false;

    std::string target = installed_launcher_path();
    // Clean up leftover .old binary from previous Windows self-update
    std::string old_bin = target + ".old";
    if (path_exists(old_bin)) {
        remove_file(old_bin);
    }

    std::string self = get_self_exe_path();
    if (self.empty()) return true;
    if (normalize_cmp_path(self) == normalize_cmp_path(target)) return true;

    // Copy ourselves into data_root if missing or different hash
    bool need_copy = !is_regular_file(target);
    if (!need_copy) {
        std::string h_self, h_target, herr;
        if (sha256_file(self, h_self, herr) && sha256_file(target, h_target, herr)) {
            need_copy = !sha256_equals(h_self, h_target);
        }
    }
    if (need_copy) {
        if (!copy_file_replace(self, target, out_error)) {
            log_error("Self-copy failed: " + out_error);
            return false;
        }
        set_executable(target);
        log_info("Installed launcher binary to " + target);
    }
    return true;
}

bool LauncherCore::load_manifest(Manifest& out_manifest, bool& out_from_cache, std::string& out_error) {
    out_from_cache = false;
    std::string url = effective_manifest_url(settings_);
    std::string xml, http_err;

    if (http_get_string(url, xml, http_err, 15000)) {
        std::string parse_err;
        if (parse_manifest_xml(xml, out_manifest, parse_err)) {
            state_.cached_manifest_xml = xml;
            state_.cached_manifest_at = now_epoch_sec();
            std::string save_err;
            save_state(data_root_, state_, save_err);
            return true;
        }
        http_err = "Invalid manifest from " + url + ": " + parse_err;
    }

    log_error("Manifest fetch failed (" + url + "): " + http_err);

    if (!state_.cached_manifest_xml.empty()) {
        std::string parse_err;
        if (parse_manifest_xml(state_.cached_manifest_xml, out_manifest, parse_err)) {
            out_from_cache = true;
            log_info("Using cached manifest from state.json");
            return true;
        }
    }

    out_error = http_err;
    return false;
}

bool LauncherCore::register_all_schemes(const Manifest& manifest, std::string& out_error) {
    std::string target = installed_launcher_path();
    if (!is_regular_file(target)) {
        target = get_self_exe_path();
    }
    if (!register_uri_schemes(manifest.schemes, target, out_error)) {
        return false;
    }
    std::string sc_err;
    sync_shortcuts(target, settings_.desktop_shortcut, settings_.start_menu_shortcut, sc_err);
    return true;
}

bool LauncherCore::maybe_self_update(const Manifest& manifest,
                                     const std::vector<std::string>& orig_args,
                                     IProgressUi& ui,
                                     bool& out_updated_and_relaunched,
                                     std::string& out_error) {
    out_updated_and_relaunched = false;
    const LauncherBinary* remote = manifest.launcher_for(current_os(), current_arch());
    if (!remote || remote->url.empty() || remote->sha256.empty()) {
        return true; // Manifest does not advertise a binary for this platform yet
    }

    std::string target = installed_launcher_path();
    std::string current_hash, herr;
    std::string check_path = is_regular_file(target) ? target : get_self_exe_path();
    if (!check_path.empty() && sha256_file(check_path, current_hash, herr)) {
        if (sha256_equals(current_hash, remote->sha256)) {
            return true; // Up to date
        }
    }

    ui.set_title("Updating ROBLOX Launcher...");
    ui.set_subtitle("Downloading version " + manifest.launcher_version);
    ui.set_progress(0);

    std::string dl_dir = path_join(data_root_, "downloads");
    std::string new_path = path_join(dl_dir, (remote->filename.empty() ? "launcher.new" : remote->filename) + ".new");

    auto progress_cb = [&](uint64_t done, uint64_t total) {
        uint64_t denom = total > 0 ? total : remote->size;
        if (denom > 0) {
            int pct = static_cast<int>(std::min<uint64_t>(100, (done * 100) / denom));
            ui.set_progress(pct);
            ui.set_subtitle(format_bytes(done) + " / " + format_bytes(denom));
        } else {
            ui.set_progress(-1);
            ui.set_subtitle(format_bytes(done));
        }
    };

    if (!http_download_file(remote->url, new_path, progress_cb, ui.cancel_token(), out_error)) {
        return false;
    }

    ui.set_subtitle("Verifying update...");
    ui.set_progress(-1);
    std::string got_hash;
    if (!sha256_file(new_path, got_hash, out_error)) {
        remove_file(new_path);
        return false;
    }
    if (!sha256_equals(got_hash, remote->sha256)) {
        remove_file(new_path);
        out_error = "Launcher update failed SHA-256 verification. Expected " + remote->sha256.substr(0, 12) +
                    "..., got " + got_hash.substr(0, 12) + "...";
        return false;
    }

    // Atomic replacement: on Windows rename running exe to .old first, then move new into place.
    std::string old_path = target + ".old";
#ifdef _WIN32
    if (path_exists(old_path)) remove_file(old_path);
    if (path_exists(target)) {
        if (!rename_replace(target, old_path, out_error)) {
            remove_file(new_path);
            return false;
        }
    }
#endif
    if (!rename_replace(new_path, target, out_error)) {
#ifdef _WIN32
        std::string rollback_err;
        if (path_exists(old_path) && !path_exists(target)) {
            rename_replace(old_path, target, rollback_err);
        }
#endif
        remove_file(new_path);
        return false;
    }
    set_executable(target);

    // Relaunch with --post-update so we never enter an update loop
    std::vector<std::string> next_args;
    next_args.push_back("--post-update");
    for (const auto& a : orig_args) {
        if (a != "--post-update") next_args.push_back(a);
    }

    log_info("Self-updated launcher to " + remote->sha256 + "; relaunching");
    if (!relaunch_self(target, next_args, out_error)) {
        return false;
    }
    out_updated_and_relaunched = true;
    return true;
}

bool LauncherCore::ensure_client_installed(const ClientEntry& client,
                                           const PackageEntry& pkg,
                                           bool force_reinstall,
                                           IProgressUi& ui,
                                           bool& out_did_install,
                                           std::string& out_error) {
    out_did_install = false;
    std::string ver_dir = path_join(path_join(data_root_, "versions"), client.id);
    std::string exe_path = path_join(ver_dir, pkg.exe);

    auto it = state_.installed.find(client.id);
    bool already_valid = !force_reinstall &&
                         it != state_.installed.end() &&
                         is_regular_file(exe_path) &&
                         (pkg.sha256.empty() || sha256_equals(it->second.sha256, pkg.sha256));
    if (already_valid) {
        return true;
    }

    if (ui.cancel_token().load()) {
        out_error = "Cancelled by user";
        return false;
    }

    // Download to staging archive
    std::string dl_dir = path_join(data_root_, "downloads");
    std::string ext = (pkg.format == "tar.gz" || pkg.format == "tgz") ? ".tar.gz" : ".zip";
    std::string archive_path = path_join(dl_dir, client.id + "-" + pkg.os + ext);

    // Reuse staged download if SHA-256 already matches
    bool have_staged = false;
    if (!pkg.sha256.empty() && is_regular_file(archive_path)) {
        std::string h, herr;
        if (sha256_file(archive_path, h, herr) && sha256_equals(h, pkg.sha256)) {
            have_staged = true;
        }
    }

    if (!have_staged) {
        ui.set_title("Downloading " + client.name + "...");
        ui.set_progress(0);
        auto dl_prog = [&](uint64_t done, uint64_t total) {
            uint64_t denom = total > 0 ? total : pkg.size;
            if (denom > 0) {
                int pct = static_cast<int>(std::min<uint64_t>(100, (done * 100) / denom));
                ui.set_progress(pct);
                ui.set_subtitle(format_bytes(done) + " / " + format_bytes(denom));
            } else {
                ui.set_progress(-1);
                ui.set_subtitle(format_bytes(done));
            }
        };
        if (!http_download_file(pkg.url, archive_path, dl_prog, ui.cancel_token(), out_error)) {
            return false;
        }

        if (!pkg.sha256.empty()) {
            ui.set_title("Verifying " + client.name + "...");
            ui.set_subtitle("Checking SHA-256 integrity");
            ui.set_progress(-1);
            std::string got_hash;
            if (!sha256_file(archive_path, got_hash, out_error)) {
                remove_file(archive_path);
                return false;
            }
            if (!sha256_equals(got_hash, pkg.sha256)) {
                remove_file(archive_path);
                out_error = "Downloaded archive for " + client.name + " failed SHA-256 check. Try again.";
                return false;
            }
        }
    }

    // Extract into staging directory first so a failure or cancel never corrupts an existing install
    std::string staging_dir = ver_dir + ".staging";
    std::string rm_err;
    if (path_exists(staging_dir)) remove_all(staging_dir, rm_err);

    ui.set_title("Installing " + client.name + "...");
    ui.set_subtitle("Extracting files");
    ui.set_progress(0);

    auto ex_prog = [&](uint64_t done, uint64_t total) {
        if (total > 0) {
            int pct = static_cast<int>(std::min<uint64_t>(100, (done * 100) / total));
            ui.set_progress(pct);
            ui.set_subtitle("Extracting... " + std::to_string(pct) + "%");
        } else {
            ui.set_progress(-1);
        }
    };

    if (!extract_archive(archive_path, pkg.format, staging_dir, pkg.strip_components,
                         ex_prog, ui.cancel_token(), out_error)) {
        remove_all(staging_dir, rm_err);
        return false;
    }

    if (!is_regular_file(path_join(staging_dir, pkg.exe))) {
        remove_all(staging_dir, rm_err);
        out_error = "Extracted package for " + client.name + " is missing expected executable: " + pkg.exe;
        return false;
    }
    if (!pkg.studio_exe.empty() && !is_regular_file(path_join(staging_dir, pkg.studio_exe))) {
        remove_all(staging_dir, rm_err);
        out_error = "Extracted package for " + client.name + " is missing expected Studio executable: " + pkg.studio_exe;
        return false;
    }

    // Swap staging_dir -> ver_dir atomically
    ui.set_cancel_enabled(false);
    std::string backup_dir = ver_dir + ".old";
    if (path_exists(backup_dir)) remove_all(backup_dir, rm_err);
    if (path_exists(ver_dir)) {
        if (!rename_replace(ver_dir, backup_dir, out_error)) {
            remove_all(staging_dir, rm_err);
            return false;
        }
    }
    if (!rename_replace(staging_dir, ver_dir, out_error)) {
        if (path_exists(backup_dir)) rename_replace(backup_dir, ver_dir, rm_err);
        remove_all(staging_dir, rm_err);
        return false;
    }
    if (path_exists(backup_dir)) remove_all(backup_dir, rm_err);

    // Clean up archive after successful install to save disk space
    remove_file(archive_path);

    InstalledClient ic;
    ic.sha256 = pkg.sha256;
    ic.version = client.version;
    ic.installed_at = now_epoch_sec();
    ic.exe = pkg.exe;
    ic.package_url = pkg.url;
    state_.installed[client.id] = ic;
    std::string save_err;
    save_state(data_root_, state_, save_err);

    out_did_install = true;
    log_info("Installed client " + client.id + " (" + client.version + ") into " + ver_dir);
    return true;
}

int LauncherCore::handle_uri(const std::string& raw_uri,
                             const std::vector<std::string>& orig_args,
                             bool skip_self_update,
                             IProgressUi& ui) {
    LaunchUri uri;
    std::string err;
    if (!parse_launch_uri(raw_uri, uri, err)) {
        log_error("Invalid launch URI: " + err);
        ui.show_message("ROBLOX Launcher", "Invalid launch link: " + err, true);
        return 1;
    }

    ensure_self_installed(err);

    ui.set_title("Connecting to ROBLOX...");
    ui.set_subtitle("Checking manifest");
    ui.set_progress(-1);

    Manifest manifest;
    bool from_cache = false;
    if (!load_manifest(manifest, from_cache, err)) {
        ui.show_message("ROBLOX Launcher", "Could not fetch launcher manifest.\n\n" + err, true);
        return 1;
    }

    if (!is_trusted_script_url(uri.place_launcher_url, manifest.base_url)) {
        log_error("Rejected untrusted script URL: " + uri.place_launcher_url);
        ui.show_message("ROBLOX Launcher", "Refused to launch untrusted script URL.", true);
        return 1;
    }

    std::string reg_err;
    register_all_schemes(manifest, reg_err);

    if (!from_cache && !skip_self_update) {
        bool relaunched = false;
        if (!maybe_self_update(manifest, orig_args, ui, relaunched, err)) {
            if (ui.cancel_token().load()) return 0;
            log_error("Self-update failed (continuing): " + err);
        } else if (relaunched) {
            return 0;
        }
    }

    const ClientEntry* client = resolve_client_for_uri(manifest, uri);
    if (!client) {
        std::string msg = "No client in the manifest matches this link (scheme: " + uri.scheme +
                          (uri.client_version.empty() ? "" : ", version: " + uri.client_version) + ").";
        ui.show_message("ROBLOX Launcher", msg, true);
        return 1;
    }

    const PackageEntry* pkg = client->package_for(current_os());
    if (!pkg) {
        ui.show_message("ROBLOX Launcher",
                        client->name + " is not available for " + current_os() + ".", true);
        return 1;
    }

    std::string mode = uri.launch_mode;
    bool is_studio = (client->kind == "studio") || (mode == "edit") || (mode == "ide") ||
                     (uri.scheme.find("studio") != std::string::npos);
    PackageEntry launch_pkg = effective_package_for_mode(*pkg, is_studio);

    std::string ver_dir = path_join(path_join(data_root_, "versions"), client->id);
    if (from_cache && !is_regular_file(path_join(ver_dir, launch_pkg.exe))) {
        ui.show_message("ROBLOX Launcher",
                        client->name + " is not installed yet, and the server could not be reached to download it.",
                        true);
        return 1;
    }

    bool did_install = false;
    if (!from_cache) {
        if (!ensure_client_installed(*client, *pkg, false, ui, did_install, err)) {
            if (ui.cancel_token().load()) return 0;
            ui.show_message("ROBLOX Launcher", "Could not install " + client->name + ".\n\n" + err, true);
            return 1;
        }
    }

    if ((did_install || skip_self_update) && (!uri.game_info.empty() || !uri.place_launcher_url.empty()) &&
        is_ticket_likely_expired(uri.launch_time_ms, now_epoch_ms())) {
        std::string msg = "Installed " + client->name +
                          ". Your launch ticket expired during setup — press Play on the website again.";
        log_info("Ticket likely expired after install/update; prompting user to retry.");
        ui.show_message("ROBLOX Launcher", msg, false);
        return 0;
    }

    std::string cfg_err;
    if (!apply_client_config(*client, ver_dir, settings_, cfg_err)) {
        log_error("Failed to apply client config: " + cfg_err);
    }

    auto arg_it = client->args.find(mode);
    if (arg_it == client->args.end() && mode == "edit" && uri.place_id.empty()) {
        arg_it = client->args.find("ide");
    }
    if (arg_it == client->args.end() && mode == "ide" && !uri.game_info.empty()) {
        arg_it = client->args.find("login");
    }
    if (arg_it == client->args.end() && !client->args.empty()) {
        arg_it = client->args.begin();
    }

    std::map<std::string, std::string> vars = {
        {"baseUrl", manifest.base_url},
        {"authUrl", manifest.auth_url},
        {"redeemUrl", manifest.redeem_url},
        {"ticket", uri.game_info},
        {"joinUrl", uri.place_launcher_url},
        {"placeId", uri.place_id},
        {"universeId", uri.universe_id.empty() ? uri.place_id : uri.universe_id},
        {"browserTrackerId", uri.browser_tracker_id},
    };

    std::vector<std::string> launch_args;
    if (arg_it != client->args.end()) {
        launch_args = expand_arg_template(arg_it->second, vars);
    }

    ui.set_title("Starting " + client->name + "...");
    ui.set_subtitle("");
    ui.set_progress(100);
    ui.set_cancel_enabled(false);

    if (!launch_client_process(launch_pkg, ver_dir, launch_args, settings_, err, client->id, is_studio)) {
        ui.show_message("ROBLOX Launcher", "Could not start " + client->name + ".\n\n" + err, true);
        return 1;
    }
    return 0;
}

int LauncherCore::handle_direct_launch(const std::string& client_id,
                                       const std::string& mode,
                                       IProgressUi& ui) {
    std::string err;
    ensure_self_installed(err);

    ui.set_title("Connecting to ROBLOX...");
    ui.set_subtitle("Checking manifest");
    ui.set_progress(-1);

    Manifest manifest;
    bool from_cache = false;
    if (!load_manifest(manifest, from_cache, err)) {
        ui.show_message("ROBLOX Launcher", "Could not fetch launcher manifest.\n\n" + err, true);
        return 1;
    }

    const ClientEntry* client = manifest.find_client(client_id);
    if (!client) {
        ui.show_message("ROBLOX Launcher", "Client '" + client_id + "' was not found in the manifest.", true);
        return 1;
    }
    const PackageEntry* pkg = client->package_for(current_os());
    if (!pkg) {
        ui.show_message("ROBLOX Launcher", client->name + " is not available for " + current_os() + ".", true);
        return 1;
    }

    bool is_studio = (client->kind == "studio") || (mode == "edit") || (mode == "ide");
    PackageEntry launch_pkg = effective_package_for_mode(*pkg, is_studio);

    std::string ver_dir = path_join(path_join(data_root_, "versions"), client->id);
    if (from_cache && !is_regular_file(path_join(ver_dir, launch_pkg.exe))) {
        ui.show_message("ROBLOX Launcher", client->name + " is not installed yet and cannot be downloaded offline.", true);
        return 1;
    }

    bool did_install = false;
    if (!from_cache) {
        if (!ensure_client_installed(*client, *pkg, false, ui, did_install, err)) {
            if (ui.cancel_token().load()) return 0;
            ui.show_message("ROBLOX Launcher", "Could not install " + client->name + ".\n\n" + err, true);
            return 1;
        }
    }

    std::string cfg_err;
    apply_client_config(*client, ver_dir, settings_, cfg_err);

    std::vector<std::string> launch_args;
    auto arg_it = client->args.find(mode);
    if (arg_it != client->args.end()) {
        std::map<std::string, std::string> vars = {
            {"baseUrl", manifest.base_url},
            {"authUrl", manifest.auth_url},
            {"redeemUrl", manifest.redeem_url},
        };
        launch_args = expand_arg_template(arg_it->second, vars);
    }

    ui.set_title("Starting " + client->name + "...");
    ui.set_subtitle("");
    ui.set_progress(100);
    ui.set_cancel_enabled(false);

    if (!launch_client_process(launch_pkg, ver_dir, launch_args, settings_, err, client->id, is_studio)) {
        ui.show_message("ROBLOX Launcher", "Could not start " + client->name + ".\n\n" + err, true);
        return 1;
    }
    return 0;
}

bool LauncherCore::remove_client(const std::string& client_id, std::string& out_error) {
    std::string ver_dir = path_join(path_join(data_root_, "versions"), client_id);
    if (path_exists(ver_dir)) {
        if (!remove_all(ver_dir, out_error)) return false;
    }
    state_.installed.erase(client_id);
    return save_state(data_root_, state_, out_error);
}

bool LauncherCore::clear_download_cache(std::string& out_error) {
    std::string dl_dir = path_join(data_root_, "downloads");
    if (path_exists(dl_dir)) {
        if (!remove_all(dl_dir, out_error)) return false;
    }
    return create_directories(dl_dir, out_error);
}

} // namespace mbx
