#include "core/archive.hpp"

#include "platform/fs.hpp"

#include <algorithm>
#include <cctype>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <vector>

#include "unzip.h"
#include "zlib.h"

#ifdef _WIN32
#include <windows.h>
#else
#include <sys/stat.h>
#include <unistd.h>
#endif

namespace mbx {

namespace {

bool open_output_file(const std::string& path, FILE*& out_fp) {
#ifdef _WIN32
    out_fp = _wfopen(utf8_to_wide(path).c_str(), L"wb");
#else
    out_fp = std::fopen(path.c_str(), "wb");
#endif
    return out_fp != nullptr;
}

FILE* open_input_file(const std::string& path) {
#ifdef _WIN32
    return _wfopen(utf8_to_wide(path).c_str(), L"rb");
#else
    return std::fopen(path.c_str(), "rb");
#endif
}

// Validates that a relative symlink target from `entry_rel` stays inside the extraction root.
bool is_safe_symlink_target(const std::string& entry_rel, const std::string& target) {
    if (target.empty()) return false;
    if (target[0] == '/' || target[0] == '\\') return false;
    if (target.size() >= 2 && target[1] == ':') return false;
    if (target.find('\0') != std::string::npos) return false;

    // Resolve components starting from parent directory of entry_rel.
    std::vector<std::string> stack;
    size_t pos = 0;
    while (pos < entry_rel.size()) {
        size_t slash = entry_rel.find('/', pos);
        if (slash == std::string::npos) break; // exclude filename itself
        std::string seg = entry_rel.substr(pos, slash - pos);
        if (!seg.empty() && seg != ".") stack.push_back(seg);
        pos = slash + 1;
    }

    pos = 0;
    while (pos < target.size()) {
        size_t slash = target.find_first_of("/\\", pos);
        std::string seg = (slash == std::string::npos) ? target.substr(pos) : target.substr(pos, slash - pos);
        if (seg == "..") {
            if (stack.empty()) return false; // escapes root
            stack.pop_back();
        } else if (!seg.empty() && seg != ".") {
            stack.push_back(seg);
        }
        if (slash == std::string::npos) break;
        pos = slash + 1;
    }
    return true;
}

#ifdef _WIN32
// Custom wide-path ioapi callbacks for minizip on Windows so Unicode paths work cleanly.
voidpf ZCALLBACK win_fopen_utf8(voidpf, const char* filename, int mode) {
    const wchar_t* wmode = nullptr;
    if ((mode & ZLIB_FILEFUNC_MODE_READWRITEFILTER) == ZLIB_FILEFUNC_MODE_READ) wmode = L"rb";
    else if (mode & ZLIB_FILEFUNC_MODE_EXISTING) wmode = L"r+b";
    else if (mode & ZLIB_FILEFUNC_MODE_CREATE) wmode = L"wb";
    if (!filename || !wmode) return nullptr;
    return _wfopen(utf8_to_wide(filename).c_str(), wmode);
}

uLong ZCALLBACK win_fread(voidpf, voidpf stream, void* buf, uLong size) {
    return static_cast<uLong>(std::fread(buf, 1, size, static_cast<FILE*>(stream)));
}

uLong ZCALLBACK win_fwrite(voidpf, voidpf stream, const void* buf, uLong size) {
    return static_cast<uLong>(std::fwrite(buf, 1, size, static_cast<FILE*>(stream)));
}

long ZCALLBACK win_ftell(voidpf, voidpf stream) {
    return std::ftell(static_cast<FILE*>(stream));
}

long ZCALLBACK win_fseek(voidpf, voidpf stream, uLong offset, int origin) {
    int fseek_origin = SEEK_SET;
    if (origin == ZLIB_FILEFUNC_SEEK_CUR) fseek_origin = SEEK_CUR;
    else if (origin == ZLIB_FILEFUNC_SEEK_END) fseek_origin = SEEK_END;
    else if (origin != ZLIB_FILEFUNC_SEEK_SET) return -1;
    return std::fseek(static_cast<FILE*>(stream), static_cast<long>(offset), fseek_origin) == 0 ? 0 : -1;
}

int ZCALLBACK win_fclose(voidpf, voidpf stream) {
    return std::fclose(static_cast<FILE*>(stream));
}

int ZCALLBACK win_ferror(voidpf, voidpf stream) {
    return std::ferror(static_cast<FILE*>(stream));
}
#endif

// Streaming gunzip reader for tar.gz extraction.
class GzipReader {
public:
    GzipReader() { std::memset(&zs_, 0, sizeof(zs_)); }
    ~GzipReader() { close(); }

    bool open(const std::string& path, std::string& err) {
        fp_ = open_input_file(path);
        if (!fp_) {
            err = "Could not open archive: " + path;
            return false;
        }
        in_buf_.resize(65536);
        zs_.zalloc = Z_NULL;
        zs_.zfree = Z_NULL;
        zs_.opaque = Z_NULL;
        zs_.avail_in = 0;
        zs_.next_in = Z_NULL;
        if (inflateInit2(&zs_, 16 + MAX_WBITS) != Z_OK) {
            std::fclose(fp_);
            fp_ = nullptr;
            err = "Failed to initialize gzip decompressor";
            return false;
        }
        initialized_ = true;
        return true;
    }

    void close() {
        if (initialized_) {
            inflateEnd(&zs_);
            initialized_ = false;
        }
        if (fp_) {
            std::fclose(fp_);
            fp_ = nullptr;
        }
    }

    uint64_t compressed_read() const { return compressed_read_; }

    // Reads up to `len` decompressed bytes. Returns bytes read (0 on clean EOF, -1 on error).
    int64_t read(uint8_t* dst, size_t len, std::string& err) {
        if (eof_) return 0;
        zs_.next_out = dst;
        zs_.avail_out = static_cast<uInt>(len);

        while (zs_.avail_out > 0) {
            if (zs_.avail_in == 0) {
                size_t n = std::fread(in_buf_.data(), 1, in_buf_.size(), fp_);
                if (n == 0) {
                    if (std::ferror(fp_)) {
                        err = "Read error while decompressing tar.gz";
                        return -1;
                    }
                    // Truncated gzip stream if inflate hasn't reached Z_STREAM_END
                    err = "Unexpected end of gzip archive";
                    return -1;
                }
                compressed_read_ += n;
                zs_.next_in = in_buf_.data();
                zs_.avail_in = static_cast<uInt>(n);
            }

            int ret = inflate(&zs_, Z_NO_FLUSH);
            if (ret == Z_STREAM_END) {
                // Support concatenated gzip streams if more data follows
                if (zs_.avail_in > 0 || !std::feof(fp_)) {
                    if (zs_.avail_in == 0) {
                        int ch = std::fgetc(fp_);
                        if (ch == EOF) {
                            eof_ = true;
                            break;
                        }
                        std::ungetc(ch, fp_);
                    }
                    if (inflateReset(&zs_) != Z_OK) {
                        eof_ = true;
                        break;
                    }
                } else {
                    eof_ = true;
                    break;
                }
            } else if (ret != Z_OK) {
                err = "Corrupt gzip stream (zlib error " + std::to_string(ret) + ")";
                return -1;
            }
        }
        return static_cast<int64_t>(len - zs_.avail_out);
    }

    bool read_exact(uint8_t* dst, size_t len, bool& out_eof, std::string& err) {
        out_eof = false;
        size_t got = 0;
        while (got < len) {
            int64_t n = read(dst + got, len - got, err);
            if (n < 0) return false;
            if (n == 0) {
                if (got == 0) {
                    out_eof = true;
                    return true;
                }
                err = "Truncated tar archive";
                return false;
            }
            got += static_cast<size_t>(n);
        }
        return true;
    }

    bool skip_exact(uint64_t len, std::string& err) {
        uint8_t discard[8192];
        while (len > 0) {
            size_t chunk = static_cast<size_t>(std::min<uint64_t>(len, sizeof(discard)));
            bool eof = false;
            if (!read_exact(discard, chunk, eof, err)) return false;
            if (eof) {
                err = "Unexpected EOF while skipping tar data";
                return false;
            }
            len -= chunk;
        }
        return true;
    }

private:
    FILE* fp_ = nullptr;
    z_stream zs_;
    bool initialized_ = false;
    bool eof_ = false;
    uint64_t compressed_read_ = 0;
    std::vector<uint8_t> in_buf_;
};

bool is_zero_block(const uint8_t block[512]) {
    for (int i = 0; i < 512; ++i) {
        if (block[i] != 0) return false;
    }
    return true;
}

uint64_t parse_tar_octal(const uint8_t* p, size_t len) {
    // Handle GNU base-256 binary encoding (high bit set)
    if (len > 0 && (p[0] & 0x80) != 0) {
        uint64_t val = p[0] & 0x7F;
        for (size_t i = 1; i < len; ++i) {
            val = (val << 8) | p[i];
        }
        return val;
    }
    uint64_t val = 0;
    size_t i = 0;
    while (i < len && (p[i] == ' ' || p[i] == '\0')) ++i;
    while (i < len && p[i] >= '0' && p[i] <= '7') {
        val = (val << 3) | static_cast<uint64_t>(p[i] - '0');
        ++i;
    }
    return val;
}

std::string parse_tar_string(const uint8_t* p, size_t max_len) {
    size_t n = 0;
    while (n < max_len && p[n] != '\0') ++n;
    return std::string(reinterpret_cast<const char*>(p), n);
}

bool verify_tar_checksum(const uint8_t hdr[512]) {
    uint64_t expected = parse_tar_octal(hdr + 148, 8);
    uint64_t unsigned_sum = 0;
    int64_t signed_sum = 0;
    for (int i = 0; i < 512; ++i) {
        uint8_t b = (i >= 148 && i < 156) ? static_cast<uint8_t>(' ') : hdr[i];
        unsigned_sum += b;
        signed_sum += static_cast<int8_t>(b);
    }
    return expected == unsigned_sum || static_cast<int64_t>(expected) == signed_sum;
}

void parse_pax_records(const std::string& data, std::string& out_path, std::string& out_linkpath, int64_t& out_size) {
    size_t pos = 0;
    while (pos < data.size()) {
        size_t sp = data.find(' ', pos);
        if (sp == std::string::npos) break;
        size_t rec_len = static_cast<size_t>(std::strtoull(data.substr(pos, sp - pos).c_str(), nullptr, 10));
        if (rec_len == 0 || pos + rec_len > data.size()) break;
        std::string rec = data.substr(sp + 1, (pos + rec_len) - (sp + 1));
        if (!rec.empty() && rec.back() == '\n') rec.pop_back();
        size_t eq = rec.find('=');
        if (eq != std::string::npos) {
            std::string key = rec.substr(0, eq);
            std::string val = rec.substr(eq + 1);
            if (key == "path") out_path = val;
            else if (key == "linkpath") out_linkpath = val;
            else if (key == "size") out_size = std::strtoll(val.c_str(), nullptr, 10);
        }
        pos += rec_len;
    }
}

} // namespace

bool sanitize_archive_path(const std::string& raw_name, int strip_components, std::string& out_rel) {
    out_rel.clear();
    if (raw_name.find('\0') != std::string::npos) return false;

    std::string norm = raw_name;
    for (char& c : norm) {
        if (c == '\\') c = '/';
    }

    if (norm.empty()) return true;
    if (norm[0] == '/') return false;
    if (norm.size() >= 2 && std::isalpha(static_cast<unsigned char>(norm[0])) && norm[1] == ':') return false;

    std::vector<std::string> parts;
    size_t start = 0;
    while (start <= norm.size()) {
        size_t slash = norm.find('/', start);
        std::string seg = (slash == std::string::npos) ? norm.substr(start) : norm.substr(start, slash - start);
        if (seg == "..") {
            return false; // Reject traversal before or after stripping
        }
        if (!seg.empty() && seg != ".") {
            if (seg.find(':') != std::string::npos) return false;
            parts.push_back(std::move(seg));
        }
        if (slash == std::string::npos) break;
        start = slash + 1;
    }

    if (static_cast<int>(parts.size()) <= strip_components) {
        return true; // Stripped to empty (e.g. root folder entry)
    }

    for (size_t i = static_cast<size_t>(strip_components); i < parts.size(); ++i) {
        if (!out_rel.empty()) out_rel.push_back('/');
        out_rel += parts[i];
    }
    return true;
}

bool extract_zip(const std::string& archive_path,
                 const std::string& dest_dir,
                 int strip_components,
                 const ProgressFn& progress,
                 const std::atomic<bool>& cancel,
                 std::string& out_error) {
    if (!create_directories(dest_dir, out_error)) return false;

#ifdef _WIN32
    zlib_filefunc_def ffunc {};
    ffunc.zopen_file = win_fopen_utf8;
    ffunc.zread_file = win_fread;
    ffunc.zwrite_file = win_fwrite;
    ffunc.ztell_file = win_ftell;
    ffunc.zseek_file = win_fseek;
    ffunc.zclose_file = win_fclose;
    ffunc.zerror_file = win_ferror;
    ffunc.opaque = nullptr;
    unzFile uf = unzOpen2(archive_path.c_str(), &ffunc);
#else
    unzFile uf = unzOpen(archive_path.c_str());
#endif
    if (!uf) {
        out_error = "Could not open ZIP archive: " + archive_path;
        return false;
    }

    // Pass 1: compute total uncompressed size for progress reporting
    uint64_t total_bytes = 0;
    if (unzGoToFirstFile(uf) == UNZ_OK) {
        do {
            unz_file_info info {};
            if (unzGetCurrentFileInfo(uf, &info, nullptr, 0, nullptr, 0, nullptr, 0) == UNZ_OK) {
                total_bytes += info.uncompressed_size;
            }
        } while (unzGoToNextFile(uf) == UNZ_OK);
    }

    // Pass 2: extract entries
    uint64_t done_bytes = 0;
    std::vector<uint8_t> buf(65536);

    if (unzGoToFirstFile(uf) == UNZ_OK) {
        do {
            if (cancel.load()) {
                unzClose(uf);
                out_error = "Cancelled by user";
                return false;
            }

            unz_file_info info {};
            if (unzGetCurrentFileInfo(uf, &info, nullptr, 0, nullptr, 0, nullptr, 0) != UNZ_OK) {
                unzClose(uf);
                out_error = "Failed reading ZIP entry header";
                return false;
            }

            std::string entry_name(info.size_filename, '\0');
            if (unzGetCurrentFileInfo(uf, &info, &entry_name[0], info.size_filename, nullptr, 0, nullptr, 0) != UNZ_OK) {
                unzClose(uf);
                out_error = "Failed reading ZIP entry name";
                return false;
            }

            bool is_dir = !entry_name.empty() && (entry_name.back() == '/' || entry_name.back() == '\\');
            std::string rel;
            if (!sanitize_archive_path(entry_name, strip_components, rel)) {
                unzClose(uf);
                out_error = "Unsafe path in ZIP archive: " + entry_name;
                return false;
            }
            if (rel.empty()) {
                done_bytes += info.uncompressed_size;
                continue;
            }

            std::string full_path = dest_dir;
            size_t seg_start = 0;
            while (seg_start <= rel.size()) {
                size_t sl = rel.find('/', seg_start);
                std::string seg = (sl == std::string::npos) ? rel.substr(seg_start) : rel.substr(seg_start, sl - seg_start);
                if (!seg.empty()) full_path = path_join(full_path, seg);
                if (sl == std::string::npos) break;
                seg_start = sl + 1;
            }

            if (is_dir) {
                if (!create_directories(full_path, out_error)) {
                    unzClose(uf);
                    return false;
                }
                continue;
            }

            if (!create_directories(path_dirname(full_path), out_error)) {
                unzClose(uf);
                return false;
            }

            if (unzOpenCurrentFile(uf) != UNZ_OK) {
                unzClose(uf);
                out_error = "Failed to open ZIP entry: " + entry_name;
                return false;
            }

            FILE* out_fp = nullptr;
            if (!open_output_file(full_path, out_fp)) {
                unzCloseCurrentFile(uf);
                unzClose(uf);
                out_error = "Could not create extracted file: " + full_path;
                return false;
            }

            int n = 0;
            bool write_ok = true;
            while ((n = unzReadCurrentFile(uf, buf.data(), static_cast<unsigned>(buf.size()))) > 0) {
                if (cancel.load()) {
                    write_ok = false;
                    out_error = "Cancelled by user";
                    break;
                }
                if (std::fwrite(buf.data(), 1, static_cast<size_t>(n), out_fp) != static_cast<size_t>(n)) {
                    write_ok = false;
                    out_error = "Failed writing extracted file: " + full_path;
                    break;
                }
                done_bytes += static_cast<uint64_t>(n);
                if (progress) progress(done_bytes, total_bytes);
            }
            std::fclose(out_fp);
            int close_res = unzCloseCurrentFile(uf);
            if (!write_ok) {
                unzClose(uf);
                return false;
            }
            if (n < 0 || close_res != UNZ_OK) {
                unzClose(uf);
                out_error = "Corrupt ZIP entry (CRC or inflate failure): " + entry_name;
                return false;
            }

#ifndef _WIN32
            // Preserve Unix executable permissions if stored in ZIP external attributes
            uint32_t unix_mode = (info.external_fa >> 16) & 0777;
            if (unix_mode != 0) {
                chmod(full_path.c_str(), unix_mode | 0600);
            }
#endif
        } while (unzGoToNextFile(uf) == UNZ_OK);
    }

    unzClose(uf);
    if (progress) progress(total_bytes, total_bytes);
    return true;
}

bool extract_tar_gz(const std::string& archive_path,
                    const std::string& dest_dir,
                    int strip_components,
                    const ProgressFn& progress,
                    const std::atomic<bool>& cancel,
                    std::string& out_error) {
    if (!create_directories(dest_dir, out_error)) return false;

    uint64_t compressed_total = file_size(archive_path);
    GzipReader gz;
    if (!gz.open(archive_path, out_error)) return false;

    std::string next_long_name;
    std::string next_long_link;
    std::string pax_path;
    std::string pax_linkpath;
    int64_t pax_size = -1;
    std::string global_pax_path;
    std::string global_pax_linkpath;
    int64_t global_pax_size = -1;

    std::vector<uint8_t> buf(65536);

    while (true) {
        if (cancel.load()) {
            out_error = "Cancelled by user";
            return false;
        }

        uint8_t hdr[512];
        bool eof = false;
        if (!gz.read_exact(hdr, 512, eof, out_error)) return false;
        if (eof || is_zero_block(hdr)) break;

        if (!verify_tar_checksum(hdr)) {
            out_error = "Invalid TAR header checksum";
            return false;
        }

        char typeflag = static_cast<char>(hdr[156]);
        if (typeflag == '\0') typeflag = '0';

        uint64_t entry_size = parse_tar_octal(hdr + 124, 12);
        uint32_t mode = static_cast<uint32_t>(parse_tar_octal(hdr + 100, 8));
        uint64_t padded_size = ((entry_size + 511ULL) / 512ULL) * 512ULL;
        uint64_t pad_bytes = padded_size - entry_size;

        // Handle GNU LongLink & PAX extended headers
        if (typeflag == 'L' || typeflag == 'K' || typeflag == 'x' || typeflag == 'g') {
            if (entry_size > 1024 * 1024) {
                out_error = "TAR metadata header too large";
                return false;
            }
            std::string meta(static_cast<size_t>(entry_size), '\0');
            if (entry_size > 0) {
                if (!gz.read_exact(reinterpret_cast<uint8_t*>(&meta[0]), static_cast<size_t>(entry_size), eof, out_error)) return false;
                if (eof) { out_error = "Truncated TAR metadata"; return false; }
            }
            if (pad_bytes > 0 && !gz.skip_exact(pad_bytes, out_error)) return false;

            if (typeflag == 'L') {
                while (!meta.empty() && meta.back() == '\0') meta.pop_back();
                next_long_name = std::move(meta);
            } else if (typeflag == 'K') {
                while (!meta.empty() && meta.back() == '\0') meta.pop_back();
                next_long_link = std::move(meta);
            } else if (typeflag == 'x') {
                parse_pax_records(meta, pax_path, pax_linkpath, pax_size);
            } else if (typeflag == 'g') {
                parse_pax_records(meta, global_pax_path, global_pax_linkpath, global_pax_size);
            }
            continue;
        }

        std::string name = parse_tar_string(hdr, 100);
        std::string prefix = parse_tar_string(hdr + 345, 155);
        if (!prefix.empty()) name = prefix + "/" + name;
        std::string linkname = parse_tar_string(hdr + 157, 100);

        if (!global_pax_path.empty()) name = global_pax_path;
        if (!global_pax_linkpath.empty()) linkname = global_pax_linkpath;
        if (global_pax_size >= 0) entry_size = static_cast<uint64_t>(global_pax_size);

        if (!next_long_name.empty()) { name = std::move(next_long_name); next_long_name.clear(); }
        if (!next_long_link.empty()) { linkname = std::move(next_long_link); next_long_link.clear(); }
        if (!pax_path.empty()) { name = std::move(pax_path); pax_path.clear(); }
        if (!pax_linkpath.empty()) { linkname = std::move(pax_linkpath); pax_linkpath.clear(); }
        if (pax_size >= 0) {
            entry_size = static_cast<uint64_t>(pax_size);
            padded_size = ((entry_size + 511ULL) / 512ULL) * 512ULL;
            pad_bytes = padded_size - entry_size;
            pax_size = -1;
        }

        std::string rel;
        if (!sanitize_archive_path(name, strip_components, rel)) {
            out_error = "Unsafe path in tar.gz archive: " + name;
            return false;
        }

        if (rel.empty()) {
            if (padded_size > 0 && !gz.skip_exact(padded_size, out_error)) return false;
            continue;
        }

        std::string full_path = dest_dir;
        size_t seg_start = 0;
        while (seg_start <= rel.size()) {
            size_t sl = rel.find('/', seg_start);
            std::string seg = (sl == std::string::npos) ? rel.substr(seg_start) : rel.substr(seg_start, sl - seg_start);
            if (!seg.empty()) full_path = path_join(full_path, seg);
            if (sl == std::string::npos) break;
            seg_start = sl + 1;
        }

        if (typeflag == '5') {
            if (!create_directories(full_path, out_error)) return false;
            if (padded_size > 0 && !gz.skip_exact(padded_size, out_error)) return false;
        } else if (typeflag == '2') {
            // Symlink (important on Linux for bundled shared libraries like Qt in 2009E Studio)
            if (padded_size > 0 && !gz.skip_exact(padded_size, out_error)) return false;
            if (!is_safe_symlink_target(rel, linkname)) {
                out_error = "Unsafe symlink target in tar.gz: " + name + " -> " + linkname;
                return false;
            }
#ifndef _WIN32
            if (!create_directories(path_dirname(full_path), out_error)) return false;
            unlink(full_path.c_str());
            if (symlink(linkname.c_str(), full_path.c_str()) != 0) {
                out_error = "Could not create symlink: " + full_path;
                return false;
            }
#endif
        } else if (typeflag == '0') {
            if (!create_directories(path_dirname(full_path), out_error)) return false;
            FILE* out_fp = nullptr;
            if (!open_output_file(full_path, out_fp)) {
                out_error = "Could not create extracted file: " + full_path;
                return false;
            }
            uint64_t remaining = entry_size;
            while (remaining > 0) {
                if (cancel.load()) {
                    std::fclose(out_fp);
                    out_error = "Cancelled by user";
                    return false;
                }
                size_t chunk = static_cast<size_t>(std::min<uint64_t>(remaining, buf.size()));
                if (!gz.read_exact(buf.data(), chunk, eof, out_error)) {
                    std::fclose(out_fp);
                    return false;
                }
                if (eof) {
                    std::fclose(out_fp);
                    out_error = "Truncated file in tar.gz: " + name;
                    return false;
                }
                if (std::fwrite(buf.data(), 1, chunk, out_fp) != chunk) {
                    std::fclose(out_fp);
                    out_error = "Failed writing extracted file: " + full_path;
                    return false;
                }
                remaining -= chunk;
                if (progress) progress(gz.compressed_read(), compressed_total);
            }
            std::fclose(out_fp);
            if (pad_bytes > 0 && !gz.skip_exact(pad_bytes, out_error)) return false;
#ifndef _WIN32
            uint32_t perms = (mode & 0777) | 0600;
            chmod(full_path.c_str(), perms);
#endif
        } else {
            // Skip unsupported entry types (hardlinks, fifos, etc.) safely
            if (padded_size > 0 && !gz.skip_exact(padded_size, out_error)) return false;
        }

        if (progress) progress(gz.compressed_read(), compressed_total);
    }

    if (progress) progress(compressed_total, compressed_total);
    return true;
}

bool extract_archive(const std::string& archive_path,
                     const std::string& format,
                     const std::string& dest_dir,
                     int strip_components,
                     const ProgressFn& progress,
                     const std::atomic<bool>& cancel,
                     std::string& out_error) {
    if (format == "zip") {
        return extract_zip(archive_path, dest_dir, strip_components, progress, cancel, out_error);
    }
    if (format == "tar.gz" || format == "tgz") {
        return extract_tar_gz(archive_path, dest_dir, strip_components, progress, cancel, out_error);
    }
    out_error = "Unsupported archive format: " + format;
    return false;
}

} // namespace mbx
