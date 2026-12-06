#include "ui/common_theme.hpp"

#include <algorithm>
#include <cctype>
#include <cstdlib>

#ifdef _WIN32
#include <windows.h>
#endif

namespace mbx {

namespace {

std::string to_lower(std::string s) {
    for (char& c : s) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    return s;
}

constexpr Rgb hex(uint32_t v) {
    return Rgb{
        static_cast<uint8_t>((v >> 16) & 0xFF),
        static_cast<uint8_t>((v >> 8) & 0xFF),
        static_cast<uint8_t>(v & 0xFF)
    };
}

bool detect_system_dark_mode() {
#ifdef _WIN32
    HKEY hk = nullptr;
    if (RegOpenKeyExW(HKEY_CURRENT_USER,
                      L"Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
                      0, KEY_READ, &hk) == ERROR_SUCCESS) {
        DWORD val = 1;
        DWORD sz = sizeof(val);
        DWORD type = 0;
        bool dark = false;
        if (RegQueryValueExW(hk, L"AppsUseLightTheme", nullptr, &type, reinterpret_cast<BYTE*>(&val), &sz) == ERROR_SUCCESS &&
            type == REG_DWORD) {
            dark = (val == 0);
        }
        RegCloseKey(hk);
        return dark;
    }
    return false;
#else
    if (const char* gtk = std::getenv("GTK_THEME"); gtk != nullptr) {
        std::string g = to_lower(gtk);
        if (g.find("dark") != std::string::npos) return true;
    }
    if (const char* scheme = std::getenv("COLORFGBG"); scheme != nullptr) {
        std::string s(scheme);
        size_t semi = s.find_last_of(';');
        if (semi != std::string::npos) {
            int bg = std::atoi(s.c_str() + semi + 1);
            if (bg >= 0 && bg <= 6) return true;
        }
    }
    return false;
#endif
}

} // namespace

bool resolve_dark_mode(const std::string& color_mode) {
    std::string m = to_lower(color_mode);
    if (m == "dark") return true;
    if (m == "light") return false;
    return detect_system_dark_mode();
}

M3Palette get_m3_palette(const std::string& accent, bool dark) {
    std::string a = to_lower(accent);
    if (!dark) {
        if (a == "blue") {
            return {hex(0xf9f9ff), hex(0xeeedf4), hex(0xe8e7ef), hex(0x1a1b20), hex(0x44474f),
                    hex(0x445e91), hex(0xffffff), hex(0xd8e2ff), hex(0x2b4678),
                    hex(0xdbe2f9), hex(0x3f4759), hex(0xc5c6d0), hex(0xba1a1a), false};
        }
        if (a == "purple") {
            return {hex(0xfef7ff), hex(0xf3ecf4), hex(0xede6ee), hex(0x1d1b20), hex(0x49454e),
                    hex(0x69548d), hex(0xffffff), hex(0xecdcff), hex(0x513c74),
                    hex(0xe9def8), hex(0x4a4458), hex(0xcac4cf), hex(0xba1a1a), false};
        }
        if (a == "pink") {
            return {hex(0xfff8f8), hex(0xfbeaec), hex(0xf5e4e6), hex(0x22191b), hex(0x524346),
                    hex(0x8c4a5f), hex(0xffffff), hex(0xffd9e2), hex(0x703348),
                    hex(0xffd9e2), hex(0x5b3f47), hex(0xd6c2c5), hex(0xba1a1a), false};
        }
        if (a == "red") {
            return {hex(0xfff8f7), hex(0xfceae8), hex(0xf6e4e2), hex(0x231918), hex(0x534341),
                    hex(0x904a44), hex(0xffffff), hex(0xffdad6), hex(0x73332e),
                    hex(0xffdad6), hex(0x5d3f3c), hex(0xd8c2bf), hex(0xba1a1a), false};
        }
        if (a == "orange") {
            return {hex(0xfff8f5), hex(0xfcebe2), hex(0xf6e5dc), hex(0x221a15), hex(0x52443c),
                    hex(0x8b4f25), hex(0xffffff), hex(0xffdbc6), hex(0x6e3910),
                    hex(0xffdbc6), hex(0x5c4132), hex(0xd7c2b8), hex(0xba1a1a), false};
        }
        if (a == "green") {
            return {hex(0xf7fbf1), hex(0xecefe6), hex(0xe6e9e0), hex(0x181d17), hex(0x424940),
                    hex(0x3c6939), hex(0xffffff), hex(0xbdf0b4), hex(0x245023),
                    hex(0xd6e8ce), hex(0x3c4b38), hex(0xc2c9bd), hex(0xba1a1a), false};
        }
        if (a == "gray") {
            return {hex(0xf9f9fa), hex(0xefedee), hex(0xe9e7e8), hex(0x1b1c1c), hex(0x454748),
                    hex(0x536068), hex(0xffffff), hex(0xd7e5ee), hex(0x3c4950),
                    hex(0xdce4e9), hex(0x41484d), hex(0xc5c6c8), hex(0xba1a1a), false};
        }
        // Default: Teal (#39C5BB seed from frontend/public/css/styles.css)
        return {hex(0xf4fbf9), hex(0xe9efed), hex(0xe3e9e8), hex(0x161d1c), hex(0x3f4947),
                hex(0x006a64), hex(0xffffff), hex(0x9df2e9), hex(0x00504b),
                hex(0xcce8e4), hex(0x324b49), hex(0xbec9c6), hex(0xba1a1a), false};
    }

    if (a == "blue") {
        return {hex(0x111318), hex(0x1e1f25), hex(0x282a2f), hex(0xe2e2e9), hex(0xc5c6d0),
                hex(0xaec6ff), hex(0x112f60), hex(0x2b4678), hex(0xd8e2ff),
                hex(0x3f4759), hex(0xdbe2f9), hex(0x44474f), hex(0xffb4ab), true};
    }
    if (a == "purple") {
        return {hex(0x151218), hex(0x211f24), hex(0x2c292f), hex(0xe7e0e8), hex(0xcac4cf),
                hex(0xd4bbfc), hex(0x39265c), hex(0x513c74), hex(0xecdcff),
                hex(0x4a4458), hex(0xe9def8), hex(0x49454e), hex(0xffb4ab), true};
    }
    if (a == "pink") {
        return {hex(0x191113), hex(0x261d1f), hex(0x31282a), hex(0xefdfe1), hex(0xd6c2c5),
                hex(0xffb0c8), hex(0x541d32), hex(0x703348), hex(0xffd9e2),
                hex(0x5b3f47), hex(0xffd9e2), hex(0x524346), hex(0xffb4ab), true};
    }
    if (a == "red") {
        return {hex(0x1a1110), hex(0x271d1c), hex(0x322826), hex(0xf1dfdd), hex(0xd8c2bf),
                hex(0xffb4ac), hex(0x561e1a), hex(0x73332e), hex(0xffdad6),
                hex(0x5d3f3c), hex(0xffdad6), hex(0x534341), hex(0xffb4ab), true};
    }
    if (a == "orange") {
        return {hex(0x19120d), hex(0x261e19), hex(0x312823), hex(0xf0dfd7), hex(0xd7c2b8),
                hex(0xffb687), hex(0x512400), hex(0x6e3910), hex(0xffdbc6),
                hex(0x5c4132), hex(0xffdbc6), hex(0x52443c), hex(0xffb4ab), true};
    }
    if (a == "green") {
        return {hex(0x10150f), hex(0x1d211b), hex(0x272c25), hex(0xe0e4db), hex(0xc2c9bd),
                hex(0xa1d39a), hex(0x0b390f), hex(0x245023), hex(0xbdf0b4),
                hex(0x3c4b38), hex(0xd6e8ce), hex(0x424940), hex(0xffb4ab), true};
    }
    if (a == "gray") {
        return {hex(0x121314), hex(0x1f2020), hex(0x292a2b), hex(0xe3e2e3), hex(0xc5c6c8),
                hex(0xbbc8d1), hex(0x263239), hex(0x3c4950), hex(0xd7e5ee),
                hex(0x41484d), hex(0xdce4e9), hex(0x454748), hex(0xffb4ab), true};
    }
    // Default Dark: Teal
    return {hex(0x0e1514), hex(0x1a2120), hex(0x252b2a), hex(0xdde4e2), hex(0xbec9c6),
            hex(0x81d5cd), hex(0x003734), hex(0x00504b), hex(0x9df2e9),
            hex(0x324b49), hex(0xcce8e4), hex(0x3f4947), hex(0xffb4ab), true};
}

} // namespace mbx
