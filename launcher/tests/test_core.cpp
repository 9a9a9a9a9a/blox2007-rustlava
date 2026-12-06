#include "core/archive.hpp"
#include "core/client_config.hpp"
#include "core/json.hpp"
#include "core/launcher.hpp"
#include "core/manifest.hpp"
#include "core/sha256.hpp"
#include "core/state.hpp"
#include "core/uri.hpp"
#include "platform/fs.hpp"
#include "platform/registry.hpp"
#include "platform/runner.hpp"
#include "ui/common_theme.hpp"
#include "ui/common_window_model.hpp"

#include <atomic>
#include <cassert>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <iostream>
#include <sstream>
#include <string>
#include <sys/stat.h>
#include <unistd.h>
#include <vector>
#include <zlib.h>

using namespace mbx;

namespace {

int g_failures = 0;

#define CHECK(cond) do { \
    if (!(cond)) { \
        std::cerr << "FAIL [" << __FILE__ << ":" << __LINE__ << "]: " #cond << "\n"; \
        ++g_failures; \
    } \
} while (0)

class MockUi : public IProgressUi {
public:
    void set_title(const std::string& t) override { last_title = t; }
    void set_subtitle(const std::string& s) override { last_subtitle = s; }
    void set_progress(int p) override { last_progress = p; }
    void set_cancel_enabled(bool) override {}
    const std::atomic<bool>& cancel_token() const override { return cancel; }
    void show_message(const std::string& t, const std::string& b, bool err) override {
        messages.push_back({t, b, err});
    }

    std::string last_title;
    std::string last_subtitle;
    int last_progress = -1;
    std::atomic<bool> cancel{false};
    struct Msg { std::string title; std::string body; bool is_error; };
    std::vector<Msg> messages;
};

// Writes a minimal uncompressed (STORE) valid ZIP archive for testing minizip extraction.
struct ZipEntrySpec {
    std::string name;
    std::string content;
    uint32_t unix_mode = 0100644;
};

void push_u16(std::string& s, uint16_t v) {
    s.push_back(static_cast<char>(v & 0xFF));
    s.push_back(static_cast<char>((v >> 8) & 0xFF));
}
void push_u32(std::string& s, uint32_t v) {
    s.push_back(static_cast<char>(v & 0xFF));
    s.push_back(static_cast<char>((v >> 8) & 0xFF));
    s.push_back(static_cast<char>((v >> 16) & 0xFF));
    s.push_back(static_cast<char>((v >> 24) & 0xFF));
}

bool make_test_zip(const std::string& path, const std::vector<ZipEntrySpec>& entries) {
    std::string out;
    std::string central;
    for (const auto& e : entries) {
        uint32_t local_off = static_cast<uint32_t>(out.size());
        uint32_t crc = static_cast<uint32_t>(crc32(0L, reinterpret_cast<const Bytef*>(e.content.data()),
                                                   static_cast<uInt>(e.content.size())));
        uint32_t sz = static_cast<uint32_t>(e.content.size());
        // Local file header
        push_u32(out, 0x04034b50);
        push_u16(out, 20); // version
        push_u16(out, 0);  // flags
        push_u16(out, 0);  // method = STORE
        push_u16(out, 0);  // time
        push_u16(out, 0);  // date
        push_u32(out, crc);
        push_u32(out, sz);
        push_u32(out, sz);
        push_u16(out, static_cast<uint16_t>(e.name.size()));
        push_u16(out, 0);  // extra
        out += e.name;
        out += e.content;

        // Central directory entry
        push_u32(central, 0x02014b50);
        push_u16(central, (3 << 8) | 20); // made by Unix
        push_u16(central, 20);
        push_u16(central, 0);
        push_u16(central, 0);
        push_u16(central, 0);
        push_u16(central, 0);
        push_u32(central, crc);
        push_u32(central, sz);
        push_u32(central, sz);
        push_u16(central, static_cast<uint16_t>(e.name.size()));
        push_u16(central, 0);
        push_u16(central, 0);
        push_u16(central, 0);
        push_u16(central, 0);
        push_u32(central, e.unix_mode << 16);
        push_u32(central, local_off);
        central += e.name;
    }
    uint32_t cd_off = static_cast<uint32_t>(out.size());
    out += central;
    // End of central directory
    push_u32(out, 0x06054b50);
    push_u16(out, 0);
    push_u16(out, 0);
    push_u16(out, static_cast<uint16_t>(entries.size()));
    push_u16(out, static_cast<uint16_t>(entries.size()));
    push_u32(out, static_cast<uint32_t>(central.size()));
    push_u32(out, cd_off);
    push_u16(out, 0);

    std::string err;
    return write_file_atomic(path, out, err);
}

// Writes a tar block with valid USTAR header checksum
void append_tar_entry(std::string& tar, const std::string& name, char typeflag,
                      const std::string& content, uint32_t mode = 0644, const std::string& linkname = "") {
    if (name.size() > 99 && typeflag != 'L') {
        append_tar_entry(tar, "././@LongLink", 'L', name + '\0', 0644);
    }
    uint8_t hdr[512];
    std::memset(hdr, 0, sizeof(hdr));
    std::memcpy(hdr, name.c_str(), std::min<size_t>(name.size(), 99));
    std::snprintf(reinterpret_cast<char*>(hdr + 100), 8, "%07o", mode);
    std::snprintf(reinterpret_cast<char*>(hdr + 108), 8, "%07o", 0);
    std::snprintf(reinterpret_cast<char*>(hdr + 116), 8, "%07o", 0);
    std::snprintf(reinterpret_cast<char*>(hdr + 124), 12, "%011llo", static_cast<unsigned long long>(content.size()));
    std::snprintf(reinterpret_cast<char*>(hdr + 136), 12, "%011o", 0);
    std::memset(hdr + 148, ' ', 8);
    hdr[156] = static_cast<uint8_t>(typeflag);
    std::memcpy(hdr + 157, linkname.c_str(), std::min<size_t>(linkname.size(), 99));
    std::memcpy(hdr + 257, "ustar", 6);
    hdr[263] = '0';
    hdr[264] = '0';

    unsigned int sum = 0;
    for (int i = 0; i < 512; ++i) sum += hdr[i];
    std::snprintf(reinterpret_cast<char*>(hdr + 148), 7, "%06o", sum);
    hdr[155] = ' ';

    tar.append(reinterpret_cast<const char*>(hdr), 512);
    tar += content;
    size_t rem = content.size() % 512;
    if (rem != 0) tar.append(512 - rem, '\0');
}

bool make_test_targz(const std::string& path, const std::string& tar_bytes) {
    std::string full_tar = tar_bytes;
    full_tar.append(1024, '\0'); // two EOF blocks

    z_stream zs {};
    if (deflateInit2(&zs, Z_DEFAULT_COMPRESSION, Z_DEFLATED, 16 + MAX_WBITS, 8, Z_DEFAULT_STRATEGY) != Z_OK) {
        return false;
    }
    zs.next_in = reinterpret_cast<Bytef*>(const_cast<char*>(full_tar.data()));
    zs.avail_in = static_cast<uInt>(full_tar.size());

    std::string gz_out;
    uint8_t buf[16384];
    int ret = Z_OK;
    while (ret != Z_STREAM_END) {
        zs.next_out = buf;
        zs.avail_out = sizeof(buf);
        ret = deflate(&zs, Z_FINISH);
        if (ret != Z_OK && ret != Z_STREAM_END) {
            deflateEnd(&zs);
            return false;
        }
        gz_out.append(reinterpret_cast<const char*>(buf), sizeof(buf) - zs.avail_out);
    }
    deflateEnd(&zs);
    std::string err;
    return write_file_atomic(path, gz_out, err);
}

void test_sha256() {
    CHECK(sha256_string("") == "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    CHECK(sha256_string("abc") == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    CHECK(sha256_string("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq") ==
          "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1");
    CHECK(sha256_equals("BA7816BF", "ba7816bf"));
    CHECK(!sha256_equals("ba7816bf", "ba7816be"));
    CHECK(!sha256_equals("", ""));
}

void test_json_and_state(const std::string& tmp) {
    JsonValue j = JsonValue::object();
    j["str"] = JsonValue("hello \"world\"\nline2");
    j["num"] = JsonValue(144);
    j["ok"] = JsonValue(true);
    JsonValue arr = JsonValue::array();
    arr.push_back(JsonValue(1));
    arr.push_back(JsonValue("two"));
    j["arr"] = std::move(arr);

    std::string dumped = j.dump(2);
    JsonValue parsed;
    std::string err;
    CHECK(JsonValue::parse(dumped, parsed, err));
    CHECK(parsed.get("str").as_string() == "hello \"world\"\nline2");
    CHECK(parsed.get("num").as_int() == 144);
    CHECK(parsed.get("ok").as_bool() == true);
    CHECK(parsed.get("arr").as_array().size() == 2);

    Settings s;
    s.theme = "classic2016";
    s.fps_cap = 144;
    s.renderer = "vulkan";
    s.multi_instance = true;
    s.wine_binary = "/opt/proton/wine";
    s.linux_display = "wayland";
    CHECK(save_settings(tmp, s, err));

    Settings s2 = load_settings(tmp);
    CHECK(s2.theme == "classic2008");
    CHECK(s2.fps_cap == 144);
    CHECK(s2.renderer == "vulkan");
    CHECK(s2.multi_instance == true);
    CHECK(s2.wine_binary == "/opt/proton/wine");
    CHECK(s2.linux_display == "wayland");

    // Legacy force_x11 migration fallback
    std::string legacy_dir = path_join(tmp, "legacy_settings");
    CHECK(create_directories(legacy_dir, err));
    CHECK(write_file_atomic(path_join(legacy_dir, "settings.json"), "{\"force_x11\":true}", err));
    CHECK(load_settings(legacy_dir).linux_display == "x11");

    State st;
    st.cached_manifest_xml = "<blox2007Manifest version=\"1\"/>";
    st.cached_manifest_at = 1700000000;
    st.installed["2007"] = {"deadbeef", "0.3.676.0", 1700000001, "Roblox.exe", "https://example.invalid/Blox2007Client-windows.zip"};
    CHECK(save_state(tmp, st, err));

    State st2 = load_state(tmp);
    CHECK(st2.cached_manifest_xml == st.cached_manifest_xml);
    CHECK(st2.installed.count("2007") == 1);
    CHECK(st2.installed["2007"].sha256 == "deadbeef");
}

void test_manifest_and_uri() {
    const std::string xml = R"XML(<?xml version="1.0" encoding="UTF-8"?>
<blox2007Manifest version="1" baseUrl="https://example.invalid"
                 authUrl="https://example.invalid/Login/Negotiate.ashx"
                 redeemUrl="https://auth.example.invalid/v1/authentication-ticket/redeem">
  <!-- comment &amp; test -->
  <launcher version="1.0.0">
    <binary os="linux" arch="x86_64" filename="blox2007-launcher"
            url="https://example.invalid/Install/blox2007-launcher?v=1&amp;x=2"
            sha256="AABBCC" size="12345" />
  </launcher>
  <schemes>
    <scheme name="roblox-june2007" friendlyName="ROBLOX (June 2007)" defaultClient="2007" />
    <scheme name="roblox-june2007-studio" friendlyName="ROBLOX Studio (June 2007)" defaultClient="2007" />
    <scheme name="roblox-june2007-legacy" friendlyName="ROBLOX Legacy" defaultClient="2007" legacy="true" />
  </schemes>
  <clients>
    <client id="2007" name="ROBLOX" version="0.3.676.0" kind="player" scheme="roblox-june2007">
      <args mode="play">-BaseUrl "{baseUrl}" -Script "{joinUrl}"</args>
      <package os="linux" format="tar.gz" stripComponents="1"
               url="https://example.invalid/Install/Blox2007Client-linux.tar.gz" sha256="1111" size="100"
               exe="Roblox" wine="false" processName="Roblox" />
    </client>
    <client id="2020" name="Test Client" version="0.479.0.422568" kind="player" scheme="roblox-june2007" supportsApp="true" fflags="true">
      <args mode="play">-c "content" -a "{authUrl}" -t "{ticket}" -j "{joinUrl}"</args>
      <args mode="app">--app -a "{authUrl}" -t "{ticket}"</args>
      <fflags fps="DFIntTestFps" vulkan="FFlagTestVulkan" />
      <package os="linux" format="zip" stripComponents="1"
               url="https://example.invalid/client/test.zip" sha256="2222" size="200"
               exe="RobloxPlayerBeta.exe" wine="true" wineDllOverrides="version=n,b" processName="RobloxPlayerBeta.exe" />
    </client>
  </clients>
</blox2007Manifest>)XML";

    Manifest m;
    std::string err;
    CHECK(parse_manifest_xml(xml, m, err));
    CHECK(m.base_url == "https://example.invalid");
    CHECK(m.auth_url == "https://example.invalid/Login/Negotiate.ashx");
    CHECK(m.launcher_for("linux") != nullptr);
    CHECK(m.launcher_for("linux")->url == "https://example.invalid/Install/blox2007-launcher?v=1&x=2");
    CHECK(m.launcher_for("linux")->sha256 == "aabbcc");
    CHECK(m.schemes.size() == 3);
    CHECK(m.find_scheme("roblox-june2007-legacy")->legacy == true);

    const ClientEntry* c2020 = m.find_client("2020");
    CHECK(c2020 != nullptr);
    CHECK(c2020->supports_app == true);
    CHECK(c2020->fflags == true);
    CHECK(c2020->fflag_keys.at("fps") == "DFIntTestFps");
    CHECK(c2020->package_for("linux")->wine == true);
    CHECK(c2020->package_for("linux")->wine_dll_overrides == "version=n,b");

    LaunchUri u;
    CHECK(parse_launch_uri(
        "roblox-june2007:1+launchmode:play+clientversion:2020+gameinfo:TICKET123+launchtime:1700000000000"
        "+placelauncherurl:https%3A%2F%2Fexample.invalid%2FGame%2FPlaceLauncher.ashx%3FplaceId%3D42%26ticket%3DTICKET123"
        "+browsertrackerid:999888",
        u, err));
    CHECK(u.scheme == "roblox-june2007");
    CHECK(u.launch_mode == "play");
    CHECK(u.client_version == "2020");
    CHECK(u.game_info == "TICKET123");
    CHECK(u.launch_time_ms == 1700000000000LL);
    CHECK(u.place_launcher_url == "https://example.invalid/Game/PlaceLauncher.ashx?placeId=42&ticket=TICKET123");
    CHECK(resolve_client_for_uri(m, u) == c2020);

    LaunchUri u_leg;
    CHECK(parse_launch_uri("roblox-june2007-legacy:1+launchmode:play+gameinfo:ABC", u_leg, err));
    CHECK(resolve_client_for_uri(m, u_leg) == m.find_client("2007"));

    auto argv = expand_arg_template("-c \"content\" -a \"{authUrl}\" -t \"{ticket}\" -j \"{joinUrl}\"", {
        {"authUrl", "https://example.invalid/Login/Negotiate.ashx"},
        {"ticket", "TK"},
        {"joinUrl", "https://example.invalid/a b?x=1"}
    });
    CHECK(argv.size() == 8);
    CHECK(argv[0] == "-c" && argv[1] == "content");
    CHECK(argv[6] == "-j" && argv[7] == "https://example.invalid/a b?x=1");

    // 5-minute ticket expiry helper
    CHECK(!is_ticket_likely_expired(1000000, 1000000 + 60000));   // 60s old -> fresh
    CHECK(is_ticket_likely_expired(1000000, 1000000 + 280000));   // 280s old -> expired
    CHECK(!is_ticket_likely_expired(0, 1000000));                 // missing launchtime -> not expired
}

void test_archive_extraction(const std::string& tmp) {
    // Path traversal tests
    std::string rel;
    CHECK(sanitize_archive_path("Player/RobloxPlayerBeta.exe", 1, rel) && rel == "RobloxPlayerBeta.exe");
    CHECK(sanitize_archive_path("Player/sub/file.txt", 1, rel) && rel == "sub/file.txt");
    CHECK(sanitize_archive_path("Player/", 1, rel) && rel.empty());
    CHECK(!sanitize_archive_path("../evil.txt", 0, rel));
    CHECK(!sanitize_archive_path("Player/../../evil.txt", 1, rel));
    CHECK(!sanitize_archive_path("/etc/passwd", 0, rel));
    CHECK(!sanitize_archive_path("C:\\Windows\\evil.dll", 0, rel));

    // Real ZIP test with stripComponents=1 + executable bit preservation
    std::string zip_path = path_join(tmp, "sample.zip");
    std::string zip_out = path_join(tmp, "zip_out");
    CHECK(make_test_zip(zip_path, {
        {"Player/", "", 0040755},
        {"Player/bin/run", "#!/bin/sh\necho hi\n", 0100755},
        {"Player/AppSettings.xml", "<Settings/>", 0100644},
    }));
    std::atomic<bool> cancel{false};
    std::string err;
    CHECK(extract_zip(zip_path, zip_out, 1, nullptr, cancel, err));
    std::string content;
    CHECK(read_file_to_string(path_join(zip_out, "AppSettings.xml"), content, err) && content == "<Settings/>");
    struct stat st {};
    CHECK(stat(path_join(zip_out, "bin/run").c_str(), &st) == 0 && (st.st_mode & 0100) != 0);

    // Malicious ZIP rejected
    std::string bad_zip = path_join(tmp, "bad.zip");
    CHECK(make_test_zip(bad_zip, {{"Player/../../escape.txt", "boom", 0100644}}));
    CHECK(!extract_zip(bad_zip, path_join(tmp, "bad_out"), 1, nullptr, cancel, err));

    // Real tar.gz test with stripComponents=1 + GNU LongLink + relative symlink + executable mode
    std::string tar;
    std::string long_path = "2009E-studio/" + std::string(110, 'a') + "/deep.txt";
    append_tar_entry(tar, "2009E-studio/studio.sh", '0', "#!/bin/sh\n", 0755);
    append_tar_entry(tar, long_path, '0', "long-ok", 0644);
    append_tar_entry(tar, "2009E-studio/lib/libfoo.so.1", '0', "ELF", 0644);
    append_tar_entry(tar, "2009E-studio/lib/libfoo.so", '2', "", 0777, "libfoo.so.1");

    std::string tgz_path = path_join(tmp, "sample.tar.gz");
    std::string tgz_out = path_join(tmp, "tgz_out");
    CHECK(make_test_targz(tgz_path, tar));
    CHECK(extract_tar_gz(tgz_path, tgz_out, 1, nullptr, cancel, err));
    CHECK(read_file_to_string(path_join(tgz_out, std::string(110, 'a') + "/deep.txt"), content, err) && content == "long-ok");
    CHECK(stat(path_join(tgz_out, "studio.sh").c_str(), &st) == 0 && (st.st_mode & 0100) != 0);
    struct stat lst {};
    CHECK(lstat(path_join(tgz_out, "lib/libfoo.so").c_str(), &lst) == 0 && S_ISLNK(lst.st_mode));

    // Unsafe symlink escaping root rejected
    std::string bad_tar;
    append_tar_entry(bad_tar, "root/escape", '2', "", 0777, "../../etc/passwd");
    std::string bad_tgz = path_join(tmp, "bad.tar.gz");
    CHECK(make_test_targz(bad_tgz, bad_tar));
    CHECK(!extract_tar_gz(bad_tgz, path_join(tmp, "bad_tgz_out"), 1, nullptr, cancel, err));
}

void test_registry_and_config_and_runner(const std::string& tmp) {
    CHECK(is_forbidden_scheme("roblox"));
    CHECK(is_forbidden_scheme("ROBLOX-PLAYER"));
    CHECK(is_forbidden_scheme("roblox-studio"));
    CHECK(!is_forbidden_scheme("roblox-june2007"));
    CHECK(!is_forbidden_scheme("roblox-june2007-studio"));

    std::string apps_dir = path_join(tmp, "apps");
    setenv("BLOX2007_APPS_DIR", apps_dir.c_str(), 1);
    setenv("BLOX2007_SKIP_XDG_EXEC", "1", 1);

    std::vector<SchemeEntry> schemes = {
        {"roblox-june2007", "ROBLOX (June 2007)", "2007", false},
        {"roblox-june2007-studio", "ROBLOX Studio (June 2007)", "2007", false},
        {"roblox-player", "Stock Roblox", "2007", false},
    };
    std::string err;
    CHECK(register_uri_schemes(schemes, "/tmp/fake/blox2007-launcher", err));
    CHECK(is_scheme_registered("roblox-june2007", "/tmp/fake/blox2007-launcher"));
    CHECK(is_scheme_registered("roblox-june2007-studio", "/tmp/fake/blox2007-launcher"));
    CHECK(!is_scheme_registered("roblox-player", "/tmp/fake/blox2007-launcher"));

    std::string desktop;
    CHECK(read_file_to_string(path_join(apps_dir, "blox2007-launcher.desktop"), desktop, err));
    CHECK(desktop.find("roblox-player") == std::string::npos);

    // Client config: manifest-driven FFlags + 2009E GlobalSettings.xml
    std::string ver2020 = path_join(tmp, "ver2020");
    CHECK(create_directories(ver2020, err));
    ClientEntry c2020;
    c2020.id = "2020";
    c2020.fflags = true;
    c2020.fflag_keys["fps"] = "ManifestFpsKey";
    c2020.fflag_keys["vulkan"] = "ManifestVulkanKey";
    Settings s;
    s.fps_cap = 120;
    s.renderer = "vulkan";
    CHECK(apply_client_config(c2020, ver2020, s, err));

    std::string cs_raw;
    CHECK(read_file_to_string(path_join(ver2020, "ClientSettings/ClientAppSettings.json"), cs_raw, err));
    JsonValue cs;
    CHECK(JsonValue::parse(cs_raw, cs, err));
    CHECK(cs.get("ManifestFpsKey").as_int() == 120);
    CHECK(cs.get("ManifestVulkanKey").as_bool() == true);

    std::string ver2009 = path_join(tmp, "ver2009");
    CHECK(create_directories(ver2009, err));
    CHECK(write_file_atomic(path_join(ver2009, "GlobalSettings.xml"),
                            "<roblox><int name=\"MaxFrameRate\">60</int></roblox>", err));
    ClientEntry c2009;
    c2009.id = "2009";
    CHECK(apply_client_config(c2009, ver2009, s, err));
    std::string gs_raw;
    CHECK(read_file_to_string(path_join(ver2009, "GlobalSettings.xml"), gs_raw, err));
    CHECK(gs_raw.find("<int name=\"MaxFrameRate\">120</int>") != std::string::npos);

    // Runner helpers
    CHECK(merge_wine_dll_overrides("", "version=n,b") == "version=n,b");
    CHECK(merge_wine_dll_overrides("d3d11=n", "version=n,b") == "d3d11=n;version=n,b");
    CHECK(merge_wine_dll_overrides("version=n,b;d3d11=n", "version=n,b") == "version=n,b;d3d11=n");
    CHECK(build_windows_cmdline({"C:\\Program Files\\app.exe", "-j", "https://a/b?x=1"}) ==
          "\"C:\\Program Files\\app.exe\" -j https://a/b?x=1");

    // Theme palettes
    M3Palette light = get_m3_palette("teal", false);
    M3Palette dark = get_m3_palette("teal", true);
    CHECK(light.primary.r == 0x00 && light.primary.g == 0x6a && light.primary.b == 0x64);
    CHECK(dark.primary.r == 0x81 && dark.primary.g == 0xd5 && dark.primary.b == 0xcd);
}

void test_offline_manifest_cache(const std::string& tmp) {
    std::string root = path_join(tmp, "offline_root");
    std::string err;
    CHECK(create_directories(root, err));

    State st;
    st.cached_manifest_xml =
        "<?xml version=\"1.0\"?><blox2007Manifest version=\"1\" baseUrl=\"https://example.invalid\">"
        "<schemes><scheme name=\"roblox-june2007\" defaultClient=\"2007\"/></schemes>"
        "<clients><client id=\"2007\" name=\"ROBLOX\"><args mode=\"play\">-BaseUrl \"{baseUrl}\" -Script \"{joinUrl}\"</args>"
        "<package os=\"linux\" format=\"tar.gz\" url=\"http://127.0.0.1:1/x.tar.gz\" exe=\"Roblox\"/>"
        "</client></clients></blox2007Manifest>";
    st.cached_manifest_at = now_epoch_sec();
    CHECK(save_state(root, st, err));

    Settings s;
    s.manifest_url = "http://127.0.0.1:1/unreachable.xml";
    CHECK(save_settings(root, s, err));

    LauncherCore core(root);
    Manifest m;
    bool from_cache = false;
    CHECK(core.load_manifest(m, from_cache, err));
    CHECK(from_cache == true);
    CHECK(m.find_client("2007") != nullptr);

    MainWindowSnapshot snap = build_window_snapshot(core, false);
    CHECK(snap.manifest_loaded == true);
    CHECK(snap.schemes.size() == 1 && snap.schemes[0].name == "roblox-june2007");
    CHECK(snap.versions.size() == 1 && snap.versions[0].id == "2007");
    CHECK(snap.versions[0].state == VersionInstallState::NotInstalled);
}

} // namespace

int main() {
    std::string tmp = "/tmp/blox2007-test-" + std::to_string(getpid());
    std::string err;
    create_directories(tmp, err);

    test_sha256();
    test_json_and_state(tmp);
    test_manifest_and_uri();
    test_archive_extraction(tmp);
    test_registry_and_config_and_runner(tmp);
    test_offline_manifest_cache(tmp);

    remove_all(tmp, err);

    if (g_failures > 0) {
        std::cerr << g_failures << " test(s) FAILED.\n";
        return 1;
    }
    std::cout << "All Blox2007 Launcher core unit tests PASSED!\n";
    return 0;
}
