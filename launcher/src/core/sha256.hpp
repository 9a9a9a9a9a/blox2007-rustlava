#pragma once

#include <cstdint>
#include <string>
#include <vector>

namespace mbx {

class Sha256 {
public:
    Sha256();
    void update(const uint8_t* data, size_t len);
    void update(const std::string& data);
    std::string final_hex();

private:
    void transform(const uint8_t block[64]);

    uint32_t state_[8];
    uint64_t bit_count_;
    uint8_t buffer_[64];
    size_t buffer_len_;
};

// Computes lowercase hex SHA-256 of a string.
std::string sha256_string(const std::string& data);

// Computes lowercase hex SHA-256 of a file on disk. Uses CryptoAPI on Windows (with fallback)
// and streaming Sha256 on Linux.
bool sha256_file(const std::string& path, std::string& out_hex, std::string& out_error);

// Case-insensitive constant-time-ish hex comparison.
bool sha256_equals(const std::string& a, const std::string& b);

} // namespace mbx
