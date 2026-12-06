#include "core/state.hpp"

#include "core/json.hpp"
#include "platform/fs.hpp"

#include <cstdlib>

namespace mbx {

Settings load_settings(const std::string& data_root) {
    Settings s;
    std::string path = path_join(data_root, "settings.json");
    std::string raw, err;
    if (!read_file_to_string(path, raw, err)) {
        return s;
    }
    JsonValue j;
    if (!JsonValue::parse(raw, j, err) || !j.is_object()) {
        return s;
    }
    s.theme = "classic2008";
    s.color_mode = j.get("color_mode").as_string_or(s.color_mode);
    s.accent = j.get("accent").as_string_or(s.accent);
    s.fps_cap = static_cast<int>(j.get("fps_cap").as_int(s.fps_cap));
    s.renderer = j.get("renderer").as_string_or(s.renderer);
    s.multi_instance = j.get("multi_instance").as_bool(s.multi_instance);
    s.desktop_shortcut = j.get("desktop_shortcut").as_bool(s.desktop_shortcut);
    s.start_menu_shortcut = j.get("start_menu_shortcut").as_bool(s.start_menu_shortcut);
    s.wine_binary = j.get("wine_binary").as_string_or(s.wine_binary);
    s.wine_prefix = j.get("wine_prefix").as_string_or(s.wine_prefix);
    std::string ld = j.get("linux_display").as_string_or("");
    if (ld == "auto" || ld == "wayland" || ld == "x11") {
        s.linux_display = ld;
    } else if (j.get("force_x11").as_bool(false)) {
        s.linux_display = "x11";
    }
    s.manifest_url = j.get("manifest_url").as_string_or(s.manifest_url);
    if (s.manifest_url.empty()) s.manifest_url = kDefaultManifestUrl;
    return s;
}

bool save_settings(const std::string& data_root, const Settings& s, std::string& out_error) {
    JsonValue j = JsonValue::object();
    j["theme"] = JsonValue("classic2008");
    j["color_mode"] = JsonValue(s.color_mode);
    j["accent"] = JsonValue(s.accent);
    j["fps_cap"] = JsonValue(s.fps_cap);
    j["renderer"] = JsonValue(s.renderer);
    j["multi_instance"] = JsonValue(s.multi_instance);
    j["desktop_shortcut"] = JsonValue(s.desktop_shortcut);
    j["start_menu_shortcut"] = JsonValue(s.start_menu_shortcut);
    j["wine_binary"] = JsonValue(s.wine_binary);
    j["wine_prefix"] = JsonValue(s.wine_prefix);
    j["linux_display"] = JsonValue(s.linux_display);
    j["manifest_url"] = JsonValue(s.manifest_url);
    return write_file_atomic(path_join(data_root, "settings.json"), j.dump(2), out_error);
}

State load_state(const std::string& data_root) {
    State st;
    std::string path = path_join(data_root, "state.json");
    std::string raw, err;
    if (!read_file_to_string(path, raw, err)) {
        return st;
    }
    JsonValue j;
    if (!JsonValue::parse(raw, j, err) || !j.is_object()) {
        return st;
    }
    st.cached_manifest_xml = j.get("cached_manifest_xml").as_string_or("");
    st.cached_manifest_at = j.get("cached_manifest_at").as_int(0);
    const JsonValue& inst = j.get("installed");
    if (inst.is_object()) {
        for (const auto& kv : inst.as_object()) {
            if (!kv.second.is_object()) continue;
            InstalledClient ic;
            ic.sha256 = kv.second.get("sha256").as_string_or("");
            ic.version = kv.second.get("version").as_string_or("");
            ic.installed_at = kv.second.get("installed_at").as_int(0);
            ic.exe = kv.second.get("exe").as_string_or("");
            ic.package_url = kv.second.get("package_url").as_string_or("");
            st.installed[kv.first] = std::move(ic);
        }
    }
    return st;
}

bool save_state(const std::string& data_root, const State& st, std::string& out_error) {
    JsonValue j = JsonValue::object();
    JsonValue inst = JsonValue::object();
    for (const auto& kv : st.installed) {
        JsonValue item = JsonValue::object();
        item["sha256"] = JsonValue(kv.second.sha256);
        item["version"] = JsonValue(kv.second.version);
        item["installed_at"] = JsonValue(kv.second.installed_at);
        item["exe"] = JsonValue(kv.second.exe);
        item["package_url"] = JsonValue(kv.second.package_url);
        inst[kv.first] = std::move(item);
    }
    j["installed"] = std::move(inst);
    j["cached_manifest_xml"] = JsonValue(st.cached_manifest_xml);
    j["cached_manifest_at"] = JsonValue(st.cached_manifest_at);
    return write_file_atomic(path_join(data_root, "state.json"), j.dump(2), out_error);
}

std::string effective_manifest_url(const Settings& s) {
    if (const char* env_url = std::getenv("BLOX2007_MANIFEST_URL"); env_url && env_url[0] != '\0') {
        return std::string(env_url);
    }
    return s.manifest_url.empty() ? std::string(kDefaultManifestUrl) : s.manifest_url;
}

} // namespace mbx
