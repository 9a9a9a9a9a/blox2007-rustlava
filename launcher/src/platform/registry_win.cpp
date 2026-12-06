#include "platform/registry.hpp"
#include "core/state.hpp"
#include "platform/fs.hpp"

#include <windows.h>
#include <objbase.h>
#include <shlobj.h>
#include <shobjidl.h>

#include <algorithm>
#include <cctype>

namespace mbx {

namespace {

std::string to_lower(std::string s) {
    for (char& c : s) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    return s;
}

bool valid_scheme_chars(const std::string& s) {
    if (s.empty()) return false;
    for (char c : s) {
        if (!(std::isalnum(static_cast<unsigned char>(c)) || c == '-' || c == '.' || c == '_')) return false;
    }
    return true;
}

bool reg_set_sz(HKEY root, const std::wstring& subkey, const std::wstring& name, const std::wstring& value) {
    HKEY hk = nullptr;
    if (RegCreateKeyExW(root, subkey.c_str(), 0, nullptr, 0, KEY_WRITE, nullptr, &hk, nullptr) != ERROR_SUCCESS) {
        return false;
    }
    DWORD bytes = static_cast<DWORD>((value.size() + 1) * sizeof(wchar_t));
    LONG res = RegSetValueExW(hk, name.empty() ? nullptr : name.c_str(), 0, REG_SZ,
                              reinterpret_cast<const BYTE*>(value.c_str()), bytes);
    RegCloseKey(hk);
    return res == ERROR_SUCCESS;
}

bool reg_set_dword(HKEY root, const std::wstring& subkey, const std::wstring& name, DWORD value) {
    HKEY hk = nullptr;
    if (RegCreateKeyExW(root, subkey.c_str(), 0, nullptr, 0, KEY_WRITE, nullptr, &hk, nullptr) != ERROR_SUCCESS) {
        return false;
    }
    LONG res = RegSetValueExW(hk, name.c_str(), 0, REG_DWORD, reinterpret_cast<const BYTE*>(&value), sizeof(value));
    RegCloseKey(hk);
    return res == ERROR_SUCCESS;
}

bool create_lnk_shortcut(const std::string& lnk_path, const std::string& target_exe, const std::string& description) {
    HRESULT hr_init = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
    IShellLinkW* psl = nullptr;
    HRESULT hr = CoCreateInstance(CLSID_ShellLink, nullptr, CLSCTX_INPROC_SERVER, IID_IShellLinkW, reinterpret_cast<void**>(&psl));
    bool ok = false;
    if (SUCCEEDED(hr) && psl) {
        psl->SetPath(utf8_to_wide(target_exe).c_str());
        psl->SetWorkingDirectory(utf8_to_wide(path_dirname(target_exe)).c_str());
        psl->SetDescription(utf8_to_wide(description).c_str());
        psl->SetIconLocation(utf8_to_wide(target_exe).c_str(), 0);

        IPersistFile* ppf = nullptr;
        if (SUCCEEDED(psl->QueryInterface(IID_IPersistFile, reinterpret_cast<void**>(&ppf))) && ppf) {
            ok = SUCCEEDED(ppf->Save(utf8_to_wide(lnk_path).c_str(), TRUE));
            ppf->Release();
        }
        psl->Release();
    }
    if (SUCCEEDED(hr_init)) CoUninitialize();
    return ok;
}

} // namespace

bool is_forbidden_scheme(const std::string& scheme) {
    std::string s = to_lower(scheme);
    return s == "roblox" || s == "roblox-player" || s == "roblox-studio";
}

bool register_uri_schemes(const std::vector<SchemeEntry>& schemes,
                          const std::string& launcher_exe_path,
                          std::string& out_error) {
    std::wstring wexe = utf8_to_wide(launcher_exe_path);
    std::wstring wicon = wexe + L",0";
    std::wstring wcmd = L"\"" + wexe + L"\" \"%1\"";

    for (const auto& sc : schemes) {
        std::string name = to_lower(sc.name);
        if (!valid_scheme_chars(name) || is_forbidden_scheme(name)) continue;

        std::wstring base = L"Software\\Classes\\" + utf8_to_wide(name);
        std::wstring friendly = L"URL:" + utf8_to_wide(sc.friendly_name.empty() ? "Blox2007" : sc.friendly_name);
        if (!reg_set_sz(HKEY_CURRENT_USER, base, L"", friendly) ||
            !reg_set_sz(HKEY_CURRENT_USER, base, L"URL Protocol", L"") ||
            !reg_set_sz(HKEY_CURRENT_USER, base + L"\\DefaultIcon", L"", wicon) ||
            !reg_set_sz(HKEY_CURRENT_USER, base + L"\\shell\\open\\command", L"", wcmd)) {
            out_error = "Could not write HKCU registry keys for scheme: " + name;
            return false;
        }
    }

    std::wstring uninst = L"Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Blox2007Launcher";
    reg_set_sz(HKEY_CURRENT_USER, uninst, L"DisplayName", L"Blox2007 Launcher");
    reg_set_sz(HKEY_CURRENT_USER, uninst, L"DisplayIcon", wicon);
    reg_set_sz(HKEY_CURRENT_USER, uninst, L"DisplayVersion", utf8_to_wide(kLauncherVersion));
    reg_set_sz(HKEY_CURRENT_USER, uninst, L"Publisher", L"Blox2007");
    reg_set_sz(HKEY_CURRENT_USER, uninst, L"UninstallString", L"\"" + wexe + L"\" --uninstall");
    reg_set_dword(HKEY_CURRENT_USER, uninst, L"NoModify", 1);
    reg_set_dword(HKEY_CURRENT_USER, uninst, L"NoRepair", 1);

    return true;
}

bool unregister_uri_schemes(const std::vector<SchemeEntry>& schemes, std::string& out_error) {
    for (const auto& sc : schemes) {
        std::string name = to_lower(sc.name);
        if (!valid_scheme_chars(name) || is_forbidden_scheme(name)) continue;
        std::wstring base = L"Software\\Classes\\" + utf8_to_wide(name);
        RegDeleteTreeW(HKEY_CURRENT_USER, base.c_str());
    }
    RegDeleteTreeW(HKEY_CURRENT_USER, L"Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Blox2007Launcher");
    sync_shortcuts("", false, false, out_error);
    return true;
}

bool is_scheme_registered(const std::string& scheme, const std::string& expected_exe_path) {
    std::string name = to_lower(scheme);
    if (is_forbidden_scheme(name)) return false;
    std::wstring key = L"Software\\Classes\\" + utf8_to_wide(name) + L"\\shell\\open\\command";
    HKEY hk = nullptr;
    if (RegOpenKeyExW(HKEY_CURRENT_USER, key.c_str(), 0, KEY_READ, &hk) != ERROR_SUCCESS) return false;
    wchar_t buf[2048] = {};
    DWORD sz = sizeof(buf);
    DWORD type = 0;
    LONG res = RegQueryValueExW(hk, nullptr, nullptr, &type, reinterpret_cast<BYTE*>(buf), &sz);
    RegCloseKey(hk);
    if (res != ERROR_SUCCESS || (type != REG_SZ && type != REG_EXPAND_SZ)) return false;
    std::string val = to_lower(wide_to_utf8(buf));
    if (expected_exe_path.empty()) return !val.empty();
    return val.find(to_lower(expected_exe_path)) != std::string::npos;
}

bool sync_shortcuts(const std::string& launcher_exe_path,
                    bool desktop_shortcut,
                    bool start_menu_shortcut,
                    std::string& out_error) {
    wchar_t dir[MAX_PATH];
    if (SUCCEEDED(SHGetFolderPathW(nullptr, CSIDL_DESKTOPDIRECTORY, nullptr, SHGFP_TYPE_CURRENT, dir))) {
        std::string lnk = path_join(wide_to_utf8(dir), "Blox2007 Launcher.lnk");
        if (desktop_shortcut && !launcher_exe_path.empty()) {
            create_lnk_shortcut(lnk, launcher_exe_path, "Launch Blox2007 games and Studio");
        } else {
            remove_file(lnk);
        }
    }
    if (SUCCEEDED(SHGetFolderPathW(nullptr, CSIDL_PROGRAMS, nullptr, SHGFP_TYPE_CURRENT, dir))) {
        std::string folder = path_join(wide_to_utf8(dir), "Blox2007");
        std::string lnk = path_join(folder, "Blox2007 Launcher.lnk");
        if (start_menu_shortcut && !launcher_exe_path.empty()) {
            create_directories(folder, out_error);
            create_lnk_shortcut(lnk, launcher_exe_path, "Launch Blox2007 games and Studio");
        } else {
            remove_file(lnk);
        }
    }
    return true;
}

} // namespace mbx
