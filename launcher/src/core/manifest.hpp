#pragma once

#include <cstdint>
#include <map>
#include <string>
#include <vector>

namespace mbx {

struct LauncherBinary {
    std::string os;       // "windows" or "linux"
    std::string arch;     // "x86_64"
    std::string filename;
    std::string url;
    std::string sha256;
    uint64_t size = 0;
};

struct SchemeEntry {
    std::string name;
    std::string friendly_name;
    std::string default_client;
    bool legacy = false;
};

struct PackageEntry {
    std::string os;
    std::string format;
    int strip_components = 0;
    std::string url;
    std::string sha256;
    uint64_t size = 0;
    std::string exe;
    std::string studio_exe;
    bool wine = false;
    std::string wine_dll_overrides;
    std::string process_name;
    std::string studio_process_name;
};

struct ClientEntry {
    std::string id;
    std::string name;
    std::string version;
    std::string kind;      // "player" or "studio"
    std::string scheme;
    bool supports_app = false;
    bool fflags = false;
    // mode -> CLI template string (e.g., "play", "app", "app-standalone", "ide", "login", "edit")
    std::map<std::string, std::string> args;
    // Manifest-supplied flag names (e.g., "fps" -> "...", "d3d11" -> "...", "vulkan" -> "...", "opengl" -> "...").
    // Never hardcoded in the launcher binary.
    std::map<std::string, std::string> fflag_keys;
    std::vector<PackageEntry> packages;

    const PackageEntry* package_for(const std::string& os) const;
};

struct Manifest {
    int version = 1;
    std::string base_url;
    std::string auth_url;
    std::string redeem_url;
    std::string launcher_version;
    std::vector<LauncherBinary> launcher_binaries;
    std::vector<SchemeEntry> schemes;
    std::vector<ClientEntry> clients;

    const LauncherBinary* launcher_for(const std::string& os, const std::string& arch = "x86_64") const;
    const SchemeEntry* find_scheme(const std::string& name) const;
    const ClientEntry* find_client(const std::string& id) const;
};

// Parses uri.xml into Manifest. Returns false and sets out_error on malformed XML or missing root.
bool parse_manifest_xml(const std::string& xml, Manifest& out, std::string& out_error);

// Returns current build OS ("windows" or "linux") and arch ("x86_64").
std::string current_os();
std::string current_arch();

} // namespace mbx
