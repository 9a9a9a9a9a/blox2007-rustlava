#include "core/uri.hpp"

#include <cctype>
#include <cstdlib>

namespace mbx {

namespace {

std::string to_lower(std::string s) {
    for (char& c : s) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    return s;
}

int hex_val(char c) {
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return 10 + (c - 'a');
    if (c >= 'A' && c <= 'F') return 10 + (c - 'A');
    return -1;
}

} // namespace

std::string url_decode(const std::string& s) {
    std::string out;
    out.reserve(s.size());
    for (size_t i = 0; i < s.size(); ++i) {
        if (s[i] == '%' && i + 2 < s.size()) {
            int hi = hex_val(s[i + 1]);
            int lo = hex_val(s[i + 2]);
            if (hi >= 0 && lo >= 0) {
                out.push_back(static_cast<char>((hi << 4) | lo));
                i += 2;
                continue;
            }
        }
        out.push_back(s[i]);
    }
    return out;
}

bool parse_launch_uri(const std::string& input, LaunchUri& out, std::string& out_error) {
    std::string raw = input;
    // Strip surrounding quotes or trailing whitespace/slashes some browsers/shells add
    while (!raw.empty() && (raw.front() == '"' || raw.front() == '\'' || std::isspace(static_cast<unsigned char>(raw.front())))) {
        raw.erase(raw.begin());
    }
    while (!raw.empty() && (raw.back() == '"' || raw.back() == '\'' || std::isspace(static_cast<unsigned char>(raw.back())))) {
        raw.pop_back();
    }

    size_t colon = raw.find(':');
    if (colon == std::string::npos || colon == 0) {
        out_error = "Not a valid launch URI (missing scheme)";
        return false;
    }

    std::string scheme = to_lower(raw.substr(0, colon));
    for (char c : scheme) {
        if (!(std::isalnum(static_cast<unsigned char>(c)) || c == '-' || c == '.' || c == '_')) {
            out_error = "Invalid characters in URI scheme";
            return false;
        }
    }

    out = LaunchUri{};
    out.raw = raw;
    out.scheme = scheme;

    std::string body = raw.substr(colon + 1);
    // Some browsers append a trailing '/' to custom protocol URIs
    while (!body.empty() && body.front() == '/') body.erase(body.begin());
    while (!body.empty() && body.back() == '/') body.pop_back();

    // Split on '+'
    size_t start = 0;
    bool first = true;
    while (start <= body.size()) {
        size_t plus = body.find('+', start);
        std::string part = (plus == std::string::npos) ? body.substr(start) : body.substr(start, plus - start);
        if (!part.empty()) {
            size_t kv_sep = part.find(':');
            if (kv_sep == std::string::npos) {
                // Version marker like "1"
                if (!first) {
                    out.params[to_lower(part)] = "";
                }
            } else {
                std::string key = to_lower(part.substr(0, kv_sep));
                std::string val = part.substr(kv_sep + 1);
                if (key == "placelauncherurl") {
                    val = url_decode(val);
                    out.place_launcher_url = val;
                } else if (key == "launchmode") {
                    out.launch_mode = to_lower(val);
                } else if (key == "clientversion") {
                    out.client_version = val;
                } else if (key == "gameinfo") {
                    out.game_info = url_decode(val);
                } else if (key == "launchtime") {
                    out.launch_time_ms = std::strtoll(val.c_str(), nullptr, 10);
                } else if (key == "placeid") {
                    out.place_id = val;
                } else if (key == "universeid") {
                    out.universe_id = val;
                } else if (key == "browsertrackerid") {
                    out.browser_tracker_id = val;
                } else if (key == "robloxlocale") {
                    out.roblox_locale = val;
                } else if (key == "gamelocale") {
                    out.game_locale = val;
                } else if (key == "channel") {
                    out.channel = val;
                }
                out.params[key] = val;
            }
        }
        first = false;
        if (plus == std::string::npos) break;
        start = plus + 1;
    }

    if (out.launch_mode.empty()) {
        out.launch_mode = (scheme.find("studio") != std::string::npos) ? "ide" : "play";
    }
    return true;
}

const ClientEntry* resolve_client_for_uri(const Manifest& manifest, const LaunchUri& uri) {
    // 1. Explicit clientversion in the URI wins if present in the manifest.
    if (!uri.client_version.empty()) {
        if (const ClientEntry* c = manifest.find_client(uri.client_version)) {
            return c;
        }
    }
    if (const SchemeEntry* sc = manifest.find_scheme(uri.scheme)) {
        if (!sc->default_client.empty()) {
            if (const ClientEntry* c = manifest.find_client(sc->default_client)) {
                return c;
            }
        }
    }
    return nullptr;
}

bool is_ticket_likely_expired(int64_t launch_time_ms, int64_t now_ms, int64_t max_age_ms) {
    if (launch_time_ms <= 0) return false;
    int64_t age = now_ms - launch_time_ms;
    return age >= max_age_ms;
}

std::vector<std::string> expand_arg_template(const std::string& tmpl,
                                             const std::map<std::string, std::string>& vars) {
    // First tokenize template respecting double quotes, then substitute placeholders inside each token
    // so values containing spaces or quotes stay intact as a single argument!
    std::vector<std::string> tokens;
    std::string current;
    bool in_quotes = false;
    bool token_started = false;

    for (size_t i = 0; i < tmpl.size(); ++i) {
        char c = tmpl[i];
        if (c == '"') {
            in_quotes = !in_quotes;
            token_started = true;
            continue;
        }
        if (!in_quotes && std::isspace(static_cast<unsigned char>(c))) {
            if (token_started) {
                tokens.push_back(current);
                current.clear();
                token_started = false;
            }
            continue;
        }
        current.push_back(c);
        token_started = true;
    }
    if (token_started) {
        tokens.push_back(current);
    }

    for (auto& tok : tokens) {
        std::string expanded;
        size_t pos = 0;
        while (pos < tok.size()) {
            size_t open = tok.find('{', pos);
            if (open == std::string::npos) {
                expanded += tok.substr(pos);
                break;
            }
            expanded += tok.substr(pos, open - pos);
            size_t close = tok.find('}', open + 1);
            if (close == std::string::npos) {
                expanded += tok.substr(open);
                break;
            }
            std::string key = tok.substr(open + 1, close - open - 1);
            auto it = vars.find(key);
            if (it != vars.end()) {
                expanded += it->second;
            }
            pos = close + 1;
        }
        tok = std::move(expanded);
    }

    return tokens;
}

} // namespace mbx
