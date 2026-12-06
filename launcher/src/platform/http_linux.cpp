#include "platform/http.hpp"
#include "platform/fs.hpp"

#include <curl/curl.h>

#include <cstdio>

namespace mbx {

namespace {

struct CurlInit {
    CurlInit() { curl_global_init(CURL_GLOBAL_DEFAULT); }
    ~CurlInit() { curl_global_cleanup(); }
};

void ensure_curl_init() {
    static CurlInit init;
    (void)init;
}

size_t write_string_cb(void* ptr, size_t size, size_t nmemb, void* userdata) {
    auto* out = static_cast<std::string*>(userdata);
    out->append(static_cast<const char*>(ptr), size * nmemb);
    return size * nmemb;
}

struct DownloadCtx {
    FILE* fp = nullptr;
    const ProgressFn* progress = nullptr;
    const std::atomic<bool>* cancel = nullptr;
};

size_t write_file_cb(void* ptr, size_t size, size_t nmemb, void* userdata) {
    auto* ctx = static_cast<DownloadCtx*>(userdata);
    if (ctx->cancel && ctx->cancel->load()) return 0;
    return std::fwrite(ptr, size, nmemb, ctx->fp);
}

int xfer_progress_cb(void* userdata, curl_off_t dltotal, curl_off_t dlnow, curl_off_t, curl_off_t) {
    auto* ctx = static_cast<DownloadCtx*>(userdata);
    if (ctx->cancel && ctx->cancel->load()) return 1; // abort transfer
    if (ctx->progress && *(ctx->progress)) {
        (*(ctx->progress))(dlnow > 0 ? static_cast<uint64_t>(dlnow) : 0,
                           dltotal > 0 ? static_cast<uint64_t>(dltotal) : 0);
    }
    return 0;
}

} // namespace

bool http_get_string(const std::string& url,
                     std::string& out_body,
                     std::string& out_error,
                     int timeout_ms) {
    ensure_curl_init();
    out_body.clear();
    CURL* curl = curl_easy_init();
    if (!curl) {
        out_error = "Could not initialize HTTP client (libcurl)";
        return false;
    }

    char errbuf[CURL_ERROR_SIZE] = {};
    curl_easy_setopt(curl, CURLOPT_URL, url.c_str());
    curl_easy_setopt(curl, CURLOPT_USERAGENT, "Blox2007Launcher/1.0 (Linux)");
    curl_easy_setopt(curl, CURLOPT_FOLLOWLOCATION, 1L);
    curl_easy_setopt(curl, CURLOPT_MAXREDIRS, 8L);
    curl_easy_setopt(curl, CURLOPT_SSLVERSION, CURL_SSLVERSION_TLSv1_2);
    curl_easy_setopt(curl, CURLOPT_TIMEOUT_MS, static_cast<long>(timeout_ms));
    curl_easy_setopt(curl, CURLOPT_CONNECTTIMEOUT_MS, static_cast<long>(timeout_ms));
    curl_easy_setopt(curl, CURLOPT_WRITEFUNCTION, write_string_cb);
    curl_easy_setopt(curl, CURLOPT_WRITEDATA, &out_body);
    curl_easy_setopt(curl, CURLOPT_ERRORBUFFER, errbuf);
    curl_easy_setopt(curl, CURLOPT_NOSIGNAL, 1L);

    CURLcode res = curl_easy_perform(curl);
    long status = 0;
    curl_easy_getinfo(curl, CURLINFO_RESPONSE_CODE, &status);
    curl_easy_cleanup(curl);

    if (res != CURLE_OK) {
        out_error = std::string("Network request failed: ") + (errbuf[0] ? errbuf : curl_easy_strerror(res));
        return false;
    }
    if (status < 200 || status >= 300) {
        out_error = "Server returned HTTP " + std::to_string(status) + " for " + url;
        return false;
    }
    return true;
}

bool http_download_file(const std::string& url,
                        const std::string& dest_path,
                        const ProgressFn& progress,
                        const std::atomic<bool>& cancel,
                        std::string& out_error) {
    ensure_curl_init();
    if (!create_directories(path_dirname(dest_path), out_error)) return false;

    std::string part_path = dest_path + ".part";
    FILE* fp = std::fopen(part_path.c_str(), "wb");
    if (!fp) {
        out_error = "Could not create download file: " + part_path;
        return false;
    }

    CURL* curl = curl_easy_init();
    if (!curl) {
        std::fclose(fp);
        remove_file(part_path);
        out_error = "Could not initialize HTTP client (libcurl)";
        return false;
    }

    DownloadCtx ctx;
    ctx.fp = fp;
    ctx.progress = &progress;
    ctx.cancel = &cancel;

    char errbuf[CURL_ERROR_SIZE] = {};
    curl_easy_setopt(curl, CURLOPT_URL, url.c_str());
    curl_easy_setopt(curl, CURLOPT_USERAGENT, "Blox2007Launcher/1.0 (Linux)");
    curl_easy_setopt(curl, CURLOPT_FOLLOWLOCATION, 1L);
    curl_easy_setopt(curl, CURLOPT_MAXREDIRS, 8L);
    curl_easy_setopt(curl, CURLOPT_SSLVERSION, CURL_SSLVERSION_TLSv1_2);
    curl_easy_setopt(curl, CURLOPT_CONNECTTIMEOUT, 20L);
    curl_easy_setopt(curl, CURLOPT_LOW_SPEED_LIMIT, 1024L);
    curl_easy_setopt(curl, CURLOPT_LOW_SPEED_TIME, 30L);
    curl_easy_setopt(curl, CURLOPT_WRITEFUNCTION, write_file_cb);
    curl_easy_setopt(curl, CURLOPT_WRITEDATA, &ctx);
    curl_easy_setopt(curl, CURLOPT_XFERINFOFUNCTION, xfer_progress_cb);
    curl_easy_setopt(curl, CURLOPT_XFERINFODATA, &ctx);
    curl_easy_setopt(curl, CURLOPT_NOPROGRESS, 0L);
    curl_easy_setopt(curl, CURLOPT_ERRORBUFFER, errbuf);
    curl_easy_setopt(curl, CURLOPT_NOSIGNAL, 1L);

    CURLcode res = curl_easy_perform(curl);
    long status = 0;
    curl_easy_getinfo(curl, CURLINFO_RESPONSE_CODE, &status);
    curl_easy_cleanup(curl);
    std::fclose(fp);

    if (cancel.load()) {
        remove_file(part_path);
        out_error = "Cancelled by user";
        return false;
    }
    if (res != CURLE_OK) {
        remove_file(part_path);
        out_error = std::string("Download failed: ") + (errbuf[0] ? errbuf : curl_easy_strerror(res));
        return false;
    }
    if (status < 200 || status >= 300) {
        remove_file(part_path);
        out_error = "Download failed with HTTP " + std::to_string(status);
        return false;
    }

    if (!rename_replace(part_path, dest_path, out_error)) {
        remove_file(part_path);
        return false;
    }
    return true;
}

} // namespace mbx
