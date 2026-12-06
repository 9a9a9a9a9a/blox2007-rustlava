#pragma once

#include <cstdint>
#include <string>
#include <vector>

namespace mbx {

#ifdef _WIN32
std::wstring utf8_to_wide(const std::string& s);
std::string wide_to_utf8(const std::wstring& w);
#endif

std::string get_data_root();

// Full path to the currently running launcher executable.
std::string get_self_exe_path();

// Path joining using platform separator.
std::string path_join(const std::string& a, const std::string& b);
std::string path_dirname(const std::string& p);
std::string path_basename(const std::string& p);

bool path_exists(const std::string& p);
bool is_directory(const std::string& p);
bool is_regular_file(const std::string& p);
uint64_t file_size(const std::string& p);
uint64_t directory_size(const std::string& dir);

bool create_directories(const std::string& dir, std::string& out_error);
bool remove_file(const std::string& path);
bool remove_all(const std::string& path, std::string& out_error);
bool rename_replace(const std::string& from, const std::string& to, std::string& out_error);
bool copy_file_replace(const std::string& from, const std::string& to, std::string& out_error);
bool set_executable(const std::string& path);

bool read_file_to_string(const std::string& path, std::string& out, std::string& out_error);
bool write_file_atomic(const std::string& path, const std::string& data, std::string& out_error);

int64_t now_epoch_ms();
int64_t now_epoch_sec();

// Simple append-only logger to <data_root>/logs/launcher.log.
void log_line(const std::string& level, const std::string& msg);
void log_info(const std::string& msg);
void log_error(const std::string& msg);

// Human-readable byte formatter (e.g., "42.3 MB").
std::string format_bytes(uint64_t bytes);

} // namespace mbx
