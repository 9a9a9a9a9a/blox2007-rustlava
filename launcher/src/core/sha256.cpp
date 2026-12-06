#include "core/sha256.hpp"

#include <algorithm>
#include <cctype>
#include <cstdio>
#include <cstring>
#include <fstream>

#ifdef _WIN32
#include <windows.h>
#include <wincrypt.h>
#include "platform/fs.hpp"
#endif

namespace mbx {

namespace {

constexpr uint32_t K[64] = {
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2
};

inline uint32_t rotr(uint32_t x, uint32_t n) {
    return (x >> n) | (x << (32 - n));
}

std::string bytes_to_hex(const uint8_t* bytes, size_t len) {
    static const char* hex = "0123456789abcdef";
    std::string out;
    out.reserve(len * 2);
    for (size_t i = 0; i < len; ++i) {
        out.push_back(hex[(bytes[i] >> 4) & 0xF]);
        out.push_back(hex[bytes[i] & 0xF]);
    }
    return out;
}

} // namespace

Sha256::Sha256() : bit_count_(0), buffer_len_(0) {
    state_[0] = 0x6a09e667;
    state_[1] = 0xbb67ae85;
    state_[2] = 0x3c6ef372;
    state_[3] = 0xa54ff53a;
    state_[4] = 0x510e527f;
    state_[5] = 0x9b05688c;
    state_[6] = 0x1f83d9ab;
    state_[7] = 0x5be0cd19;
}

void Sha256::transform(const uint8_t block[64]) {
    uint32_t w[64];
    for (int i = 0; i < 16; ++i) {
        w[i] = (static_cast<uint32_t>(block[i * 4]) << 24) |
               (static_cast<uint32_t>(block[i * 4 + 1]) << 16) |
               (static_cast<uint32_t>(block[i * 4 + 2]) << 8) |
               (static_cast<uint32_t>(block[i * 4 + 3]));
    }
    for (int i = 16; i < 64; ++i) {
        uint32_t s0 = rotr(w[i - 15], 7) ^ rotr(w[i - 15], 18) ^ (w[i - 15] >> 3);
        uint32_t s1 = rotr(w[i - 2], 17) ^ rotr(w[i - 2], 19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16] + s0 + w[i - 7] + s1;
    }

    uint32_t a = state_[0];
    uint32_t b = state_[1];
    uint32_t c = state_[2];
    uint32_t d = state_[3];
    uint32_t e = state_[4];
    uint32_t f = state_[5];
    uint32_t g = state_[6];
    uint32_t h = state_[7];

    for (int i = 0; i < 64; ++i) {
        uint32_t s1 = rotr(e, 6) ^ rotr(e, 11) ^ rotr(e, 25);
        uint32_t ch = (e & f) ^ ((~e) & g);
        uint32_t temp1 = h + s1 + ch + K[i] + w[i];
        uint32_t s0 = rotr(a, 2) ^ rotr(a, 13) ^ rotr(a, 22);
        uint32_t maj = (a & b) ^ (a & c) ^ (b & c);
        uint32_t temp2 = s0 + maj;

        h = g;
        g = f;
        f = e;
        e = d + temp1;
        d = c;
        c = b;
        b = a;
        a = temp1 + temp2;
    }

    state_[0] += a;
    state_[1] += b;
    state_[2] += c;
    state_[3] += d;
    state_[4] += e;
    state_[5] += f;
    state_[6] += g;
    state_[7] += h;
}

void Sha256::update(const uint8_t* data, size_t len) {
    bit_count_ += static_cast<uint64_t>(len) * 8;
    size_t offset = 0;
    if (buffer_len_ > 0) {
        size_t take = std::min(len, 64 - buffer_len_);
        std::memcpy(buffer_ + buffer_len_, data, take);
        buffer_len_ += take;
        offset += take;
        if (buffer_len_ == 64) {
            transform(buffer_);
            buffer_len_ = 0;
        }
    }
    while (offset + 64 <= len) {
        transform(data + offset);
        offset += 64;
    }
    if (offset < len) {
        buffer_len_ = len - offset;
        std::memcpy(buffer_, data + offset, buffer_len_);
    }
}

void Sha256::update(const std::string& data) {
    update(reinterpret_cast<const uint8_t*>(data.data()), data.size());
}

std::string Sha256::final_hex() {
    uint8_t pad[64];
    std::memset(pad, 0, sizeof(pad));
    pad[0] = 0x80;

    size_t pad_len = (buffer_len_ < 56) ? (56 - buffer_len_) : (120 - buffer_len_);
    uint64_t total_bits = bit_count_;

    // Append padding without altering bit_count_
    size_t offset = 0;
    if (buffer_len_ > 0) {
        size_t take = std::min(pad_len, 64 - buffer_len_);
        std::memcpy(buffer_ + buffer_len_, pad, take);
        buffer_len_ += take;
        offset += take;
        if (buffer_len_ == 64) {
            transform(buffer_);
            buffer_len_ = 0;
        }
    }
    if (offset < pad_len) {
        size_t rem = pad_len - offset;
        std::memcpy(buffer_ + buffer_len_, pad + offset, rem);
        buffer_len_ += rem;
    }

    for (int i = 0; i < 8; ++i) {
        buffer_[56 + i] = static_cast<uint8_t>((total_bits >> (56 - i * 8)) & 0xFF);
    }
    transform(buffer_);
    buffer_len_ = 0;

    uint8_t digest[32];
    for (int i = 0; i < 8; ++i) {
        digest[i * 4]     = static_cast<uint8_t>((state_[i] >> 24) & 0xFF);
        digest[i * 4 + 1] = static_cast<uint8_t>((state_[i] >> 16) & 0xFF);
        digest[i * 4 + 2] = static_cast<uint8_t>((state_[i] >> 8) & 0xFF);
        digest[i * 4 + 3] = static_cast<uint8_t>(state_[i] & 0xFF);
    }
    return bytes_to_hex(digest, 32);
}

std::string sha256_string(const std::string& data) {
    Sha256 h;
    h.update(data);
    return h.final_hex();
}

bool sha256_file(const std::string& path, std::string& out_hex, std::string& out_error) {
#ifdef _WIN32
    std::wstring wpath = utf8_to_wide(path);
    HANDLE hf = CreateFileW(wpath.c_str(), GENERIC_READ, FILE_SHARE_READ, nullptr,
                            OPEN_EXISTING, FILE_FLAG_SEQUENTIAL_SCAN, nullptr);
    if (hf == INVALID_HANDLE_VALUE) {
        out_error = "Could not open file for hashing: " + path;
        return false;
    }

    HCRYPTPROV prov = 0;
    HCRYPTHASH hash = 0;
    bool use_crypto = CryptAcquireContextW(&prov, nullptr, nullptr, PROV_RSA_AES, CRYPT_VERIFYCONTEXT) != FALSE
                   && CryptCreateHash(prov, CALG_SHA_256, 0, 0, &hash) != FALSE;

    Sha256 fallback;
    uint8_t buf[65536];
    DWORD bytes_read = 0;
    bool ok = true;
    while (ReadFile(hf, buf, sizeof(buf), &bytes_read, nullptr)) {
        if (bytes_read == 0) break;
        if (use_crypto) {
            if (!CryptHashData(hash, buf, bytes_read, 0)) {
                ok = false;
                break;
            }
        } else {
            fallback.update(buf, bytes_read);
        }
    }
    if (ok && GetLastError() != ERROR_SUCCESS && bytes_read != 0) {
        ok = false;
    }
    CloseHandle(hf);

    if (use_crypto) {
        uint8_t digest[32];
        DWORD digest_len = sizeof(digest);
        if (ok && CryptGetHashParam(hash, HP_HASHVAL, digest, &digest_len, 0) && digest_len == 32) {
            out_hex = bytes_to_hex(digest, 32);
        } else {
            ok = false;
        }
        CryptDestroyHash(hash);
        CryptReleaseContext(prov, 0);
        if (!ok) {
            out_error = "SHA-256 hash failed for: " + path;
            return false;
        }
        return true;
    }
    if (prov) CryptReleaseContext(prov, 0);
    if (!ok) {
        out_error = "Failed reading file for hashing: " + path;
        return false;
    }
    out_hex = fallback.final_hex();
    return true;
#else
    std::ifstream in(path, std::ios::binary);
    if (!in) {
        out_error = "Could not open file for hashing: " + path;
        return false;
    }
    Sha256 h;
    char buf[65536];
    while (in.read(buf, sizeof(buf)) || in.gcount() > 0) {
        h.update(reinterpret_cast<const uint8_t*>(buf), static_cast<size_t>(in.gcount()));
        if (!in) break;
    }
    if (in.bad()) {
        out_error = "Failed reading file for hashing: " + path;
        return false;
    }
    out_hex = h.final_hex();
    return true;
#endif
}

bool sha256_equals(const std::string& a, const std::string& b) {
    if (a.size() != b.size() || a.empty()) return false;
    unsigned char diff = 0;
    for (size_t i = 0; i < a.size(); ++i) {
        unsigned char ca = static_cast<unsigned char>(std::tolower(static_cast<unsigned char>(a[i])));
        unsigned char cb = static_cast<unsigned char>(std::tolower(static_cast<unsigned char>(b[i])));
        diff |= (ca ^ cb);
    }
    return diff == 0;
}

} // namespace mbx
