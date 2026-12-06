#include "platform/http.hpp"
#include "platform/fs.hpp"

#include <windows.h>
#include <winhttp.h>

#include <cstdio>
#include <vector>

#ifndef WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2
#define WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 0x00000800
#endif
#ifndef WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3
#define WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3 0x00002000
#endif

namespace mbx {

namespace {

bool is_windows_7_or_older() {
    OSVERSIONINFOW osvi {};
    osvi.dwOSVersionInfoSize = sizeof(osvi);
#if defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wdeprecated-declarations"
#endif
    if (GetVersionExW(&osvi)) {
        return osvi.dwMajorVersion < 6 || (osvi.dwMajorVersion == 6 && osvi.dwMinorVersion <= 1);
    }
#if defined(__GNUC__)
#pragma GCC diagnostic pop
#endif
    return false;
}

std::string format_winhttp_error(const std::string& prefix, DWORD err) {
    if (err == ERROR_WINHTTP_SECURE_FAILURE || err == ERROR_WINHTTP_SECURE_CHANNEL_ERROR) {
        if (is_windows_7_or_older()) {
            return prefix + ": secure TLS 1.2 connection failed. On Windows 7, install Service Pack 1 and update KB3140245 to enable TLS 1.2.";
        }
        return prefix + ": secure TLS connection failed (error " + std::to_string(err) + "). Check your system clock and Windows root certificates.";
    }
    if (err == ERROR_WINHTTP_CANNOT_CONNECT || err == ERROR_WINHTTP_NAME_NOT_RESOLVED) {
        return prefix + ": could not reach the server. Check your internet connection.";
    }
    if (err == ERROR_WINHTTP_TIMEOUT) {
        return prefix + ": connection timed out.";
    }
    return prefix + " (WinHTTP error " + std::to_string(err) + ")";
}

bool winhttp_request(const std::string& url,
                     int timeout_ms,
                     const std::function<bool(const uint8_t*, size_t, uint64_t, uint64_t)>& on_chunk,
                     const std::atomic<bool>* cancel,
                     std::string& out_error) {
    std::wstring wurl = utf8_to_wide(url);
    URL_COMPONENTS uc {};
    uc.dwStructSize = sizeof(uc);
    wchar_t host[256] = {};
    wchar_t path[4096] = {};
    uc.lpszHostName = host;
    uc.dwHostNameLength = 256;
    uc.lpszUrlPath = path;
    uc.dwUrlPathLength = 4096;

    if (!WinHttpCrackUrl(wurl.c_str(), static_cast<DWORD>(wurl.size()), 0, &uc)) {
        out_error = "Invalid URL: " + url;
        return false;
    }

    HINTERNET session = WinHttpOpen(L"Blox2007Launcher/1.0 (Windows)",
                                    WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                                    WINHTTP_NO_PROXY_NAME,
                                    WINHTTP_NO_PROXY_BYPASS, 0);
    if (!session) {
        out_error = format_winhttp_error("Could not open HTTP session", GetLastError());
        return false;
    }

    WinHttpSetTimeouts(session, timeout_ms, timeout_ms, timeout_ms, timeout_ms);

    // Enable TLS 1.2 (+ TLS 1.3 if supported by this Windows version; fall back to TLS 1.2 on Win7/8).
    DWORD protos = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3;
    if (!WinHttpSetOption(session, WINHTTP_OPTION_SECURE_PROTOCOLS, &protos, sizeof(protos))) {
        protos = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2;
        WinHttpSetOption(session, WINHTTP_OPTION_SECURE_PROTOCOLS, &protos, sizeof(protos));
    }

    HINTERNET connect = WinHttpConnect(session, host, uc.nPort, 0);
    if (!connect) {
        DWORD err = GetLastError();
        WinHttpCloseHandle(session);
        out_error = format_winhttp_error("Could not connect", err);
        return false;
    }

    DWORD flags = (uc.nScheme == INTERNET_SCHEME_HTTPS) ? WINHTTP_FLAG_SECURE : 0;
    HINTERNET request = WinHttpOpenRequest(connect, L"GET", path, nullptr,
                                           WINHTTP_NO_REFERER, WINHTTP_DEFAULT_ACCEPT_TYPES, flags);
    if (!request) {
        DWORD err = GetLastError();
        WinHttpCloseHandle(connect);
        WinHttpCloseHandle(session);
        out_error = format_winhttp_error("Could not create HTTP request", err);
        return false;
    }

    DWORD redirect_policy = WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS;
    WinHttpSetOption(request, WINHTTP_OPTION_REDIRECT_POLICY, &redirect_policy, sizeof(redirect_policy));

    if (!WinHttpSendRequest(request, WINHTTP_NO_ADDITIONAL_HEADERS, 0, WINHTTP_NO_REQUEST_DATA, 0, 0, 0) ||
        !WinHttpReceiveResponse(request, nullptr)) {
        DWORD err = GetLastError();
        WinHttpCloseHandle(request);
        WinHttpCloseHandle(connect);
        WinHttpCloseHandle(session);
        out_error = format_winhttp_error("Request failed", err);
        return false;
    }

    DWORD status = 0;
    DWORD status_sz = sizeof(status);
    WinHttpQueryHeaders(request, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                        WINHTTP_HEADER_NAME_BY_INDEX, &status, &status_sz, WINHTTP_NO_HEADER_INDEX);
    if (status < 200 || status >= 300) {
        WinHttpCloseHandle(request);
        WinHttpCloseHandle(connect);
        WinHttpCloseHandle(session);
        out_error = "Server returned HTTP " + std::to_string(status) + " for " + url;
        return false;
    }

    uint64_t total_len = 0;
    wchar_t clen_buf[64] = {};
    DWORD clen_sz = sizeof(clen_buf);
    if (WinHttpQueryHeaders(request, WINHTTP_QUERY_CONTENT_LENGTH,
                            WINHTTP_HEADER_NAME_BY_INDEX, clen_buf, &clen_sz, WINHTTP_NO_HEADER_INDEX)) {
        total_len = _wcstoui64(clen_buf, nullptr, 10);
    }

    uint64_t done = 0;
    std::vector<uint8_t> buf(65536);
    while (true) {
        if (cancel && cancel->load()) {
            WinHttpCloseHandle(request);
            WinHttpCloseHandle(connect);
            WinHttpCloseHandle(session);
            out_error = "Cancelled by user";
            return false;
        }
        DWORD avail = 0;
        if (!WinHttpQueryDataAvailable(request, &avail)) {
            DWORD err = GetLastError();
            WinHttpCloseHandle(request);
            WinHttpCloseHandle(connect);
            WinHttpCloseHandle(session);
            out_error = format_winhttp_error("Network read failed", err);
            return false;
        }
        if (avail == 0) break;
        if (avail > buf.size()) avail = static_cast<DWORD>(buf.size());
        DWORD read_n = 0;
        if (!WinHttpReadData(request, buf.data(), avail, &read_n)) {
            DWORD err = GetLastError();
            WinHttpCloseHandle(request);
            WinHttpCloseHandle(connect);
            WinHttpCloseHandle(session);
            out_error = format_winhttp_error("Network read failed", err);
            return false;
        }
        if (read_n == 0) break;
        done += read_n;
        if (!on_chunk(buf.data(), read_n, done, total_len)) {
            WinHttpCloseHandle(request);
            WinHttpCloseHandle(connect);
            WinHttpCloseHandle(session);
            return false;
        }
    }

    WinHttpCloseHandle(request);
    WinHttpCloseHandle(connect);
    WinHttpCloseHandle(session);
    return true;
}

} // namespace

bool http_get_string(const std::string& url,
                     std::string& out_body,
                     std::string& out_error,
                     int timeout_ms) {
    out_body.clear();
    return winhttp_request(
        url,
        timeout_ms,
        [&](const uint8_t* data, size_t n, uint64_t, uint64_t) {
            out_body.append(reinterpret_cast<const char*>(data), n);
            return true;
        },
        nullptr,
        out_error);
}

bool http_download_file(const std::string& url,
                        const std::string& dest_path,
                        const ProgressFn& progress,
                        const std::atomic<bool>& cancel,
                        std::string& out_error) {
    if (!create_directories(path_dirname(dest_path), out_error)) return false;
    std::string part_path = dest_path + ".part";
    FILE* fp = _wfopen(utf8_to_wide(part_path).c_str(), L"wb");
    if (!fp) {
        out_error = "Could not create download file: " + part_path;
        return false;
    }

    bool ok = winhttp_request(
        url,
        30000,
        [&](const uint8_t* data, size_t n, uint64_t done, uint64_t total) {
            if (std::fwrite(data, 1, n, fp) != n) {
                out_error = "Failed writing to " + part_path;
                return false;
            }
            if (progress) progress(done, total);
            return true;
        },
        &cancel,
        out_error);

    std::fclose(fp);
    if (!ok) {
        remove_file(part_path);
        return false;
    }
    if (!rename_replace(part_path, dest_path, out_error)) {
        remove_file(part_path);
        return false;
    }
    return true;
}

} // namespace mbx
