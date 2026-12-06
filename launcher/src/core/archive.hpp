#pragma once

#include <atomic>
#include <cstdint>
#include <functional>
#include <string>

namespace mbx {

using ProgressFn = std::function<void(uint64_t done, uint64_t total)>;

// Sanitizes a relative archive path after applying strip_components.
// Returns false if the path is unsafe (absolute, drive letter, '..' traversal, NUL).
// Returns true with out_rel empty if the entry was stripped away (e.g. top-level folder itself).
bool sanitize_archive_path(const std::string& raw_name, int strip_components, std::string& out_rel);

// Extracts a .zip archive into dest_dir using embedded minizip + zlib.
bool extract_zip(const std::string& archive_path,
                 const std::string& dest_dir,
                 int strip_components,
                 const ProgressFn& progress,
                 const std::atomic<bool>& cancel,
                 std::string& out_error);

// Extracts a .tar.gz archive into dest_dir using streaming zlib inflate + USTAR/GNU/PAX tar parser.
bool extract_tar_gz(const std::string& archive_path,
                    const std::string& dest_dir,
                    int strip_components,
                    const ProgressFn& progress,
                    const std::atomic<bool>& cancel,
                    std::string& out_error);

// Dispatches based on format ("zip" or "tar.gz").
bool extract_archive(const std::string& archive_path,
                     const std::string& format,
                     const std::string& dest_dir,
                     int strip_components,
                     const ProgressFn& progress,
                     const std::atomic<bool>& cancel,
                     std::string& out_error);

} // namespace mbx
