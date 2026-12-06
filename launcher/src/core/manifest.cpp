#include "core/manifest.hpp"

#include <algorithm>
#include <cctype>
#include <cstdlib>

namespace mbx {

namespace {

std::string to_lower(std::string s) {
    for (char& c : s) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    return s;
}

std::string trim(const std::string& s) {
    size_t start = 0;
    while (start < s.size() && std::isspace(static_cast<unsigned char>(s[start]))) ++start;
    size_t end = s.size();
    while (end > start && std::isspace(static_cast<unsigned char>(s[end - 1]))) --end;
    return s.substr(start, end - start);
}

bool parse_bool(const std::string& s) {
    std::string l = to_lower(trim(s));
    return l == "true" || l == "1" || l == "yes";
}

uint64_t parse_u64(const std::string& s) {
    if (s.empty()) return 0;
    char* end = nullptr;
    unsigned long long v = std::strtoull(s.c_str(), &end, 10);
    return static_cast<uint64_t>(v);
}

int parse_int(const std::string& s) {
    if (s.empty()) return 0;
    return std::atoi(s.c_str());
}

std::string decode_xml_entities(const std::string& in) {
    std::string out;
    out.reserve(in.size());
    for (size_t i = 0; i < in.size(); ++i) {
        if (in[i] == '&') {
            size_t semi = in.find(';', i + 1);
            if (semi != std::string::npos && semi - i <= 12) {
                std::string ent = in.substr(i + 1, semi - i - 1);
                if (ent == "amp") { out.push_back('&'); i = semi; continue; }
                if (ent == "lt") { out.push_back('<'); i = semi; continue; }
                if (ent == "gt") { out.push_back('>'); i = semi; continue; }
                if (ent == "quot") { out.push_back('"'); i = semi; continue; }
                if (ent == "apos") { out.push_back('\''); i = semi; continue; }
                if (!ent.empty() && ent[0] == '#') {
                    unsigned long code = 0;
                    if (ent.size() > 1 && (ent[1] == 'x' || ent[1] == 'X')) {
                        code = std::strtoul(ent.c_str() + 2, nullptr, 16);
                    } else {
                        code = std::strtoul(ent.c_str() + 1, nullptr, 10);
                    }
                    if (code > 0 && code < 128) {
                        out.push_back(static_cast<char>(code));
                        i = semi;
                        continue;
                    }
                }
            }
        }
        out.push_back(in[i]);
    }
    return out;
}

struct XmlNode {
    std::string tag;
    std::map<std::string, std::string> attrs;
    std::string text;
    std::vector<XmlNode> children;

    std::string attr(const std::string& name, const std::string& def = "") const {
        auto it = attrs.find(name);
        return it == attrs.end() ? def : it->second;
    }
};

class XmlParser {
public:
    explicit XmlParser(const std::string& s) : s_(s), pos_(0) {}

    bool parse_root(XmlNode& root, std::string& err) {
        // Strip UTF-8 BOM if present
        if (s_.size() >= 3 &&
            static_cast<unsigned char>(s_[0]) == 0xEF &&
            static_cast<unsigned char>(s_[1]) == 0xBB &&
            static_cast<unsigned char>(s_[2]) == 0xBF) {
            pos_ = 3;
        }
        skip_misc();
        if (pos_ >= s_.size() || s_[pos_] != '<') {
            err = "Expected XML root element";
            return false;
        }
        return parse_element(root, err, 0);
    }

private:
    void skip_ws() {
        while (pos_ < s_.size() && std::isspace(static_cast<unsigned char>(s_[pos_]))) ++pos_;
    }

    void skip_misc() {
        while (pos_ < s_.size()) {
            skip_ws();
            if (s_.compare(pos_, 4, "<!--") == 0) {
                size_t end = s_.find("-->", pos_ + 4);
                pos_ = (end == std::string::npos) ? s_.size() : end + 3;
            } else if (s_.compare(pos_, 2, "<?") == 0) {
                size_t end = s_.find("?>", pos_ + 2);
                pos_ = (end == std::string::npos) ? s_.size() : end + 2;
            } else if (s_.compare(pos_, 9, "<!DOCTYPE") == 0) {
                size_t end = s_.find('>', pos_ + 9);
                pos_ = (end == std::string::npos) ? s_.size() : end + 1;
            } else {
                break;
            }
        }
    }

    std::string read_name() {
        size_t start = pos_;
        while (pos_ < s_.size()) {
            unsigned char c = static_cast<unsigned char>(s_[pos_]);
            if (std::isalnum(c) || c == '_' || c == '-' || c == ':' || c == '.') {
                ++pos_;
            } else {
                break;
            }
        }
        return s_.substr(start, pos_ - start);
    }

    bool parse_element(XmlNode& node, std::string& err, int depth) {
        if (depth > 32) {
            err = "XML nesting too deep";
            return false;
        }
        if (pos_ >= s_.size() || s_[pos_] != '<') {
            err = "Expected '<'";
            return false;
        }
        ++pos_;
        node.tag = read_name();
        if (node.tag.empty()) {
            err = "Empty XML tag name";
            return false;
        }

        while (pos_ < s_.size()) {
            skip_ws();
            if (pos_ >= s_.size()) {
                err = "Unexpected end of XML inside tag <" + node.tag + ">";
                return false;
            }
            if (s_.compare(pos_, 2, "/>") == 0) {
                pos_ += 2;
                return true;
            }
            if (s_[pos_] == '>') {
                ++pos_;
                break;
            }
            std::string attr_name = read_name();
            if (attr_name.empty()) {
                err = "Invalid attribute name in <" + node.tag + ">";
                return false;
            }
            skip_ws();
            if (pos_ >= s_.size() || s_[pos_] != '=') {
                err = "Expected '=' after attribute '" + attr_name + "'";
                return false;
            }
            ++pos_;
            skip_ws();
            if (pos_ >= s_.size() || (s_[pos_] != '"' && s_[pos_] != '\'')) {
                err = "Expected quote for attribute '" + attr_name + "'";
                return false;
            }
            char quote = s_[pos_++];
            size_t val_start = pos_;
            size_t val_end = s_.find(quote, val_start);
            if (val_end == std::string::npos) {
                err = "Unterminated attribute value for '" + attr_name + "'";
                return false;
            }
            node.attrs[attr_name] = decode_xml_entities(s_.substr(val_start, val_end - val_start));
            pos_ = val_end + 1;
        }

        // Parse children & text until matching </tag>
        while (pos_ < s_.size()) {
            if (s_[pos_] == '<') {
                if (s_.compare(pos_, 4, "<!--") == 0) {
                    size_t end = s_.find("-->", pos_ + 4);
                    if (end == std::string::npos) {
                        err = "Unterminated XML comment";
                        return false;
                    }
                    pos_ = end + 3;
                    continue;
                }
                if (s_.compare(pos_, 9, "<![CDATA[") == 0) {
                    size_t end = s_.find("]]>", pos_ + 9);
                    if (end == std::string::npos) {
                        err = "Unterminated CDATA";
                        return false;
                    }
                    node.text += s_.substr(pos_ + 9, end - (pos_ + 9));
                    pos_ = end + 3;
                    continue;
                }
                if (s_.compare(pos_, 2, "</") == 0) {
                    pos_ += 2;
                    std::string close_tag = read_name();
                    skip_ws();
                    if (pos_ >= s_.size() || s_[pos_] != '>') {
                        err = "Expected '>' in closing tag </" + close_tag;
                        return false;
                    }
                    ++pos_;
                    if (close_tag != node.tag) {
                        err = "Mismatched closing tag: expected </" + node.tag + ">, got </" + close_tag + ">";
                        return false;
                    }
                    return true;
                }
                XmlNode child;
                if (!parse_element(child, err, depth + 1)) return false;
                node.children.push_back(std::move(child));
            } else {
                size_t next = s_.find('<', pos_);
                if (next == std::string::npos) {
                    err = "Unterminated element <" + node.tag + ">";
                    return false;
                }
                node.text += decode_xml_entities(s_.substr(pos_, next - pos_));
                pos_ = next;
            }
        }
        err = "Unexpected EOF before </" + node.tag + ">";
        return false;
    }

    const std::string& s_;
    size_t pos_;
};

} // namespace

const PackageEntry* ClientEntry::package_for(const std::string& os) const {
    for (const auto& pkg : packages) {
        if (to_lower(pkg.os) == to_lower(os)) return &pkg;
    }
    return nullptr;
}

const LauncherBinary* Manifest::launcher_for(const std::string& os, const std::string& arch) const {
    for (const auto& bin : launcher_binaries) {
        if (to_lower(bin.os) == to_lower(os) && (bin.arch.empty() || to_lower(bin.arch) == to_lower(arch))) {
            return &bin;
        }
    }
    return nullptr;
}

const SchemeEntry* Manifest::find_scheme(const std::string& name) const {
    std::string target = to_lower(name);
    for (const auto& sc : schemes) {
        if (to_lower(sc.name) == target) return &sc;
    }
    return nullptr;
}

const ClientEntry* Manifest::find_client(const std::string& id) const {
    for (const auto& c : clients) {
        if (c.id == id) return &c;
    }
    return nullptr;
}

bool parse_manifest_xml(const std::string& xml, Manifest& out, std::string& out_error) {
    XmlNode root;
    XmlParser parser(xml);
    if (!parser.parse_root(root, out_error)) {
        return false;
    }
    if (root.tag != "blox2007Manifest") {
        out_error = "Unexpected manifest root tag: <" + root.tag + ">";
        return false;
    }

    out = Manifest{};
    out.version = parse_int(root.attr("version", "1"));
    out.base_url = root.attr("baseUrl");
    out.auth_url = root.attr("authUrl");
    out.redeem_url = root.attr("redeemUrl");

    for (const auto& child : root.children) {
        if (child.tag == "launcher") {
            out.launcher_version = child.attr("version");
            for (const auto& bin_node : child.children) {
                if (bin_node.tag != "binary") continue;
                LauncherBinary b;
                b.os = to_lower(bin_node.attr("os"));
                b.arch = to_lower(bin_node.attr("arch", "x86_64"));
                b.filename = bin_node.attr("filename");
                b.url = bin_node.attr("url");
                b.sha256 = to_lower(bin_node.attr("sha256"));
                b.size = parse_u64(bin_node.attr("size"));
                if (!b.os.empty() && !b.url.empty()) {
                    out.launcher_binaries.push_back(std::move(b));
                }
            }
        } else if (child.tag == "schemes") {
            for (const auto& sc_node : child.children) {
                if (sc_node.tag != "scheme") continue;
                SchemeEntry sc;
                sc.name = to_lower(sc_node.attr("name"));
                sc.friendly_name = sc_node.attr("friendlyName", "ROBLOX");
                sc.default_client = sc_node.attr("defaultClient");
                sc.legacy = parse_bool(sc_node.attr("legacy"));
                if (!sc.name.empty()) {
                    out.schemes.push_back(std::move(sc));
                }
            }
        } else if (child.tag == "clients") {
            for (const auto& c_node : child.children) {
                if (c_node.tag != "client") continue;
                ClientEntry c;
                c.id = c_node.attr("id");
                c.name = c_node.attr("name", c.id);
                c.version = c_node.attr("version");
                c.kind = to_lower(c_node.attr("kind", "player"));
                c.scheme = to_lower(c_node.attr("scheme"));
                c.supports_app = parse_bool(c_node.attr("supportsApp"));
                c.fflags = parse_bool(c_node.attr("fflags"));

                for (const auto& sub : c_node.children) {
                    if (sub.tag == "args") {
                        std::string mode = to_lower(sub.attr("mode"));
                        if (!mode.empty()) {
                            c.args[mode] = trim(sub.text);
                        }
                    } else if (sub.tag == "fflags") {
                        for (const auto& kv : sub.attrs) {
                            if (!kv.second.empty()) {
                                c.fflag_keys[to_lower(kv.first)] = kv.second;
                            }
                        }
                        for (const auto& ff : sub.children) {
                            if (ff.tag == "fflag") {
                                std::string k = to_lower(ff.attr("name"));
                                std::string v = ff.attr("key");
                                if (!k.empty() && !v.empty()) {
                                    c.fflag_keys[k] = v;
                                }
                            }
                        }
                    } else if (sub.tag == "package") {
                        PackageEntry p;
                        p.os = to_lower(sub.attr("os"));
                        p.format = to_lower(sub.attr("format", "zip"));
                        p.strip_components = parse_int(sub.attr("stripComponents", "0"));
                        p.url = sub.attr("url");
                        p.sha256 = to_lower(sub.attr("sha256"));
                        p.size = parse_u64(sub.attr("size"));
                        p.exe = sub.attr("exe");
                        p.studio_exe = sub.attr("studioExe");
                        p.wine = parse_bool(sub.attr("wine"));
                        p.wine_dll_overrides = sub.attr("wineDllOverrides");
                        p.process_name = sub.attr("processName");
                        p.studio_process_name = sub.attr("studioProcessName");
                        if (!p.os.empty() && !p.url.empty() && !p.exe.empty()) {
                            c.packages.push_back(std::move(p));
                        }
                    }
                }
                if (!c.id.empty()) {
                    out.clients.push_back(std::move(c));
                }
            }
        }
    }

    return true;
}

std::string current_os() {
#ifdef _WIN32
    return "windows";
#else
    return "linux";
#endif
}

std::string current_arch() {
    return "x86_64";
}

} // namespace mbx
