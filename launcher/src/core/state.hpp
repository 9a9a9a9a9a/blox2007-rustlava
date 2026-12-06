#pragma once

#include <cstdint>
#include <map>
#include <string>

namespace mbx {

#ifndef BLOX2007_DEFAULT_BASE_URL
#define BLOX2007_DEFAULT_BASE_URL "http://127.0.0.1:8000"
#endif

constexpr const char* kDefaultBaseUrl = BLOX2007_DEFAULT_BASE_URL;
constexpr const char* kDefaultManifestUrl = BLOX2007_DEFAULT_BASE_URL "/uri/uri.xml";
constexpr const char* kLauncherVersion = "1.0.0";

struct Settings {
    std::string theme = "classic2008";
    std::string color_mode = "system";
    std::string accent = "red";
    int fps_cap = 0;
    std::string renderer = "default";
    bool multi_instance = false;
    bool desktop_shortcut = false;
    bool start_menu_shortcut = true;
    std::string wine_binary = "wine";
    std::string wine_prefix;
    std::string linux_display = "auto";
    std::string manifest_url = kDefaultManifestUrl;
};

struct InstalledClient {
    std::string sha256;
    std::string version;
    int64_t installed_at = 0;
    std::string exe;
    std::string package_url;
};

struct State {
    std::map<std::string, InstalledClient> installed;
    std::string cached_manifest_xml;
    int64_t cached_manifest_at = 0;
};

Settings load_settings(const std::string& data_root);
bool save_settings(const std::string& data_root, const Settings& s, std::string& out_error);

State load_state(const std::string& data_root);
bool save_state(const std::string& data_root, const State& st, std::string& out_error);

std::string effective_manifest_url(const Settings& s);

} // namespace mbx
