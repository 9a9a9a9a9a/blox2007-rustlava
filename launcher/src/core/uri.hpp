#pragma once

#include "core/manifest.hpp"

#include <cstdint>
#include <map>
#include <string>
#include <vector>

namespace mbx {

struct LaunchUri {
    std::string raw;
    std::string scheme;
    std::string launch_mode;      // "play", "app", "ide", "edit", "login", etc.
    std::string client_version;   // "2009", "2019", "2020", "studio-2021", ...
    std::string game_info;        // authentication / play ticket
    int64_t launch_time_ms = 0;   // epoch ms from launchtime:<ms>
    std::string place_launcher_url; // URL-decoded placelauncherurl
    std::string place_id;
    std::string universe_id;
    std::string browser_tracker_id;
    std::string roblox_locale;
    std::string game_locale;
    std::string channel;
    std::map<std::string, std::string> params;
};

// Decodes %XX sequences in a URI component.
std::string url_decode(const std::string& s);

bool parse_launch_uri(const std::string& input, LaunchUri& out, std::string& out_error);

// Resolves which ClientEntry in the manifest should handle this URI.
// Returns nullptr if no matching client exists.
const ClientEntry* resolve_client_for_uri(const Manifest& manifest, const LaunchUri& uri);

// Checks if a ticket from `launch_time_ms` is likely expired relative to `now_ms`
// (5-minute TTL on the server, using a conservative margin of 270s by default).
bool is_ticket_likely_expired(int64_t launch_time_ms, int64_t now_ms, int64_t max_age_ms = 270000);

// Expands an <args> template string using placeholders {authUrl}, {redeemUrl}, {ticket},
// {joinUrl}, {placeId}, {universeId}, {browserTrackerId}, {baseUrl} and splits into argv tokens
// respecting double quotes.
std::vector<std::string> expand_arg_template(const std::string& tmpl,
                                             const std::map<std::string, std::string>& vars);

} // namespace mbx
