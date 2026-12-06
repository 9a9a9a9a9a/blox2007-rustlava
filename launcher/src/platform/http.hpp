#pragma once

#include "core/archive.hpp"

#include <atomic>
#include <cstdint>
#include <string>

namespace mbx {

// Fetches a URL into memory (UTF-8 string). Timeout in milliseconds.
bool http_get_string(const std::string& url,
                     std::string& out_body,
                     std::string& out_error,
                     int timeout_ms = 15000);

// Downloads a URL to `dest_path` (writing to `dest_path.part` first and renaming on HTTP 200).
bool http_download_file(const std::string& url,
                        const std::string& dest_path,
                        const ProgressFn& progress,
                        const std::atomic<bool>& cancel,
                        std::string& out_error);

} // namespace mbx
