#include "core/client_config.hpp"

#include "core/json.hpp"
#include "platform/fs.hpp"

#include <algorithm>
#include <cctype>

namespace mbx {

namespace {

std::string to_lower(std::string s) {
    for (char& c : s) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    return s;
}

// Updates <int name="MaxFrameRate">...</int> or <float name="MaxFrameRate">...</float>
// in 2009E's GlobalSettings.xml if the file and element exist.
bool update_2009_global_settings(const std::string& version_dir, int fps_cap, std::string& out_error) {
    if (fps_cap <= 0) return true;
    std::string xml_path = path_join(version_dir, "GlobalSettings.xml");
    if (!is_regular_file(xml_path)) return true;

    std::string xml;
    if (!read_file_to_string(xml_path, xml, out_error)) return false;

    const std::string needle = "name=\"MaxFrameRate\"";
    size_t pos = xml.find(needle);
    if (pos == std::string::npos) return true;

    size_t gt = xml.find('>', pos + needle.size());
    size_t lt = (gt != std::string::npos) ? xml.find('<', gt + 1) : std::string::npos;
    if (gt == std::string::npos || lt == std::string::npos) return true;

    std::string updated = xml.substr(0, gt + 1) + std::to_string(fps_cap) + xml.substr(lt);
    return write_file_atomic(xml_path, updated, out_error);
}

} // namespace

bool apply_client_config(const ClientEntry& client,
                         const std::string& version_dir,
                         const Settings& settings,
                         std::string& out_error) {
    if (client.id == "2009") {
        return update_2009_global_settings(version_dir, settings.fps_cap, out_error);
    }

    if (!client.fflags || client.fflag_keys.empty()) {
        return true;
    }

    // Load existing ClientAppSettings.json (if any) so we preserve any user-added custom flags.
    std::string cs_dir = path_join(version_dir, "ClientSettings");
    std::string cs_path = path_join(cs_dir, "ClientAppSettings.json");
    JsonValue obj = JsonValue::object();
    std::string existing_raw, read_err;
    if (read_file_to_string(cs_path, existing_raw, read_err)) {
        JsonValue parsed;
        std::string parse_err;
        if (JsonValue::parse(existing_raw, parsed, parse_err) && parsed.is_object()) {
            obj = std::move(parsed);
        }
    }

    auto& map = obj.as_object();
    // Clear previously managed keys declared by the manifest before applying current settings.
    for (const auto& kv : client.fflag_keys) {
        map.erase(kv.second);
    }

    // FPS cap (only written if the manifest defines the "fps" flag key for this client).
    if (settings.fps_cap > 0) {
        auto it = client.fflag_keys.find("fps");
        if (it != client.fflag_keys.end() && !it->second.empty()) {
            map[it->second] = JsonValue(settings.fps_cap);
        }
    }

    // Renderer preference (only written if the manifest defines the flag key for the selected renderer).
    std::string r = to_lower(settings.renderer);
    if (r == "d3d11" || r == "vulkan" || r == "opengl") {
        auto it = client.fflag_keys.find(r);
        if (it != client.fflag_keys.end() && !it->second.empty()) {
            map[it->second] = JsonValue(true);
        }
    }

    if (map.empty()) {
        // Avoid leaving an empty ClientAppSettings.json around if nothing is configured.
        if (is_regular_file(cs_path)) remove_file(cs_path);
        return true;
    }

    if (!create_directories(cs_dir, out_error)) return false;
    return write_file_atomic(cs_path, obj.dump(2), out_error);
}

} // namespace mbx
