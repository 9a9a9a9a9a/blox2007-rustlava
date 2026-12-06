#include "ui/common_window_model.hpp"
#include "ui/common_theme.hpp"
#include "ui/app_icon_data.hpp"
#include "ui/progress_dialog.hpp"
#include "platform/fs.hpp"
#include "platform/registry.hpp"
#include "platform/runner.hpp"

#include <windows.h>
#include <gdiplus.h>

#include <algorithm>
#include <functional>
#include <string>
#include <vector>

namespace mbx {

namespace {

constexpr int kWinW = 920;
constexpr int kWinH = 620;
constexpr int kRailW = 196;

struct HitButton {
    RECT rc;
    std::string id;
    std::function<void()> on_click;
};

inline Gdiplus::Color gcol(Rgb c, BYTE a = 255) {
    return Gdiplus::Color(a, c.r, c.g, c.b);
}

Rgb shade(Rgb c, int delta) {
    return Rgb{
        static_cast<uint8_t>(std::clamp(static_cast<int>(c.r) + delta, 0, 255)),
        static_cast<uint8_t>(std::clamp(static_cast<int>(c.g) + delta, 0, 255)),
        static_cast<uint8_t>(std::clamp(static_cast<int>(c.b) + delta, 0, 255))
    };
}

void add_rr(Gdiplus::GraphicsPath& p, float x, float y, float w, float h, float r) {
    float d = std::min(r * 2.0f, std::min(w, h));
    p.AddArc(x, y, d, d, 180.0f, 90.0f);
    p.AddArc(x + w - d, y, d, d, 270.0f, 90.0f);
    p.AddArc(x + w - d, y + h - d, d, d, 0.0f, 90.0f);
    p.AddArc(x, y + h - d, d, d, 90.0f, 90.0f);
    p.CloseFigure();
}

void fill_rr(Gdiplus::Graphics& g, float x, float y, float w, float h, float r, Rgb col) {
    Gdiplus::GraphicsPath p;
    add_rr(p, x, y, w, h, r);
    Gdiplus::SolidBrush b(gcol(col));
    g.FillPath(&b, &p);
}

void stroke_rr(Gdiplus::Graphics& g, float x, float y, float w, float h, float r, Rgb col, float pw = 1.0f) {
    Gdiplus::GraphicsPath p;
    add_rr(p, x, y, w, h, r);
    Gdiplus::Pen pen(gcol(col), pw);
    g.DrawPath(&pen, &p);
}

void draw_miku_icon(Gdiplus::Graphics& g, float x, float y, float dst_size) {
    constexpr int kSz = kAppIcon64Size;
    std::vector<BYTE> bgra(static_cast<size_t>(kSz * kSz * 4));
    for (int i = 0; i < kSz * kSz; ++i) {
        bgra[i * 4 + 0] = kAppIcon64Rgba[i * 4 + 2];
        bgra[i * 4 + 1] = kAppIcon64Rgba[i * 4 + 1];
        bgra[i * 4 + 2] = kAppIcon64Rgba[i * 4 + 0];
        bgra[i * 4 + 3] = kAppIcon64Rgba[i * 4 + 3];
    }
    Gdiplus::Bitmap bmp(kSz, kSz, kSz * 4, PixelFormat32bppARGB, bgra.data());
    auto old_mode = g.GetInterpolationMode();
    g.SetInterpolationMode(Gdiplus::InterpolationModeHighQualityBicubic);
    g.DrawImage(&bmp, Gdiplus::RectF(x, y, dst_size, dst_size));
    g.SetInterpolationMode(old_mode);
}

std::string color_mode_label(const std::string& m) {
    if (m == "light") return "Light";
    if (m == "dark") return "Dark";
    return "System";
}

std::string renderer_label(const std::string& r) {
    if (r == "d3d11") return "Direct3D 11";
    if (r == "vulkan") return "Vulkan";
    if (r == "opengl") return "OpenGL";
    return "Default";
}

class WinMainWindow {
public:
    explicit WinMainWindow(LauncherCore& core) : core_(core) {}

    int run() {
        std::string err;
        core_.ensure_self_installed(err);
        snap_ = build_window_snapshot(core_, true);
        last_online_ = snap_.manifest_loaded && !snap_.manifest_from_cache;
        if (snap_.manifest_loaded) {
            std::string rerr;
            core_.register_all_schemes(snap_.manifest, rerr);
            refresh_local_snap();
        }

        Gdiplus::GdiplusStartupInput gsi;
        ULONG_PTR token = 0;
        Gdiplus::GdiplusStartup(&token, &gsi, nullptr);

        HINSTANCE hInst = GetModuleHandleW(nullptr);
        const wchar_t* cls = L"Blox2007LauncherMainWnd";
        WNDCLASSEXW wc {};
        wc.cbSize = sizeof(wc);
        wc.lpfnWndProc = &WinMainWindow::wnd_proc;
        wc.hInstance = hInst;
        wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
        wc.hIcon = LoadIconW(hInst, MAKEINTRESOURCEW(1));
        wc.lpszClassName = cls;
        wc.style = CS_HREDRAW | CS_VREDRAW;
        RegisterClassExW(&wc);

        DWORD style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_VISIBLE;
        RECT wr{0, 0, kWinW, kWinH};
        AdjustWindowRectEx(&wr, style, FALSE, 0);
        int ww = wr.right - wr.left;
        int wh = wr.bottom - wr.top;
        int px = (GetSystemMetrics(SM_CXSCREEN) - ww) / 2;
        int py = (GetSystemMetrics(SM_CYSCREEN) - wh) / 2;

        hwnd_ = CreateWindowExW(0, cls, L"ROBLOX Launcher", style, px, py, ww, wh,
                                nullptr, nullptr, hInst, this);
        if (hwnd_) {
            ShowWindow(hwnd_, SW_SHOWNORMAL);
            UpdateWindow(hwnd_);
        }

        MSG msg {};
        while (hwnd_ && GetMessageW(&msg, nullptr, 0, 0) > 0) {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        Gdiplus::GdiplusShutdown(token);
        return 0;
    }

private:
    void refresh_local_snap() {
        snap_ = build_window_snapshot(core_, false);
        if (last_online_) snap_.manifest_from_cache = false;
    }

    void persist(const std::string& msg) {
        std::string err;
        save_settings(core_.data_root(), core_.settings(), err);
        status_banner_ = err.empty() ? msg : err;
    }

    void draw_pill(Gdiplus::Graphics& g, const Gdiplus::Font& fb, const Gdiplus::Font& fr,
                   const M3Palette& pal, RECT r, const std::string& id, const std::string& label,
                   int variant, std::function<void()> cb) {
        bool hov = (hover_id_ == id);
        int d = pal.is_dark ? 14 : -10;
        float x = static_cast<float>(r.left), y = static_cast<float>(r.top);
        float w = static_cast<float>(r.right - r.left), h = static_cast<float>(r.bottom - r.top);
        float rad = h * 0.5f;

        Gdiplus::StringFormat csf;
        csf.SetAlignment(Gdiplus::StringAlignmentCenter);
        csf.SetLineAlignment(Gdiplus::StringAlignmentCenter);
        csf.SetFormatFlags(Gdiplus::StringFormatFlagsNoWrap);
        std::wstring wl = utf8_to_wide(label);
        Gdiplus::RectF rf(x, y, w, h);

        if (variant == 0) {
            fill_rr(g, x, y, w, h, rad, hov ? shade(pal.primary, d) : pal.primary);
            Gdiplus::SolidBrush b(gcol(pal.on_primary));
            g.DrawString(wl.c_str(), -1, &fb, rf, &csf, &b);
        } else if (variant == 1) {
            fill_rr(g, x, y, w, h, rad, hov ? shade(pal.secondary_container, d) : pal.secondary_container);
            Gdiplus::SolidBrush b(gcol(pal.on_secondary_container));
            g.DrawString(wl.c_str(), -1, &fb, rf, &csf, &b);
        } else if (variant == 2) {
            if (hov) fill_rr(g, x, y, w, h, rad, pal.surface_container_high);
            stroke_rr(g, x + 0.5f, y + 0.5f, w - 1.0f, h - 1.0f, rad, pal.outline_variant);
            Gdiplus::SolidBrush b(gcol(pal.on_surface));
            g.DrawString(wl.c_str(), -1, &fr, rf, &csf, &b);
        } else {
            if (hov) fill_rr(g, x, y, w, h, rad, pal.surface_container_high);
            stroke_rr(g, x + 0.5f, y + 0.5f, w - 1.0f, h - 1.0f, rad, pal.error);
            Gdiplus::SolidBrush b(gcol(pal.error));
            g.DrawString(wl.c_str(), -1, &fr, rf, &csf, &b);
        }
        buttons_.push_back({r, id, std::move(cb)});
    }

    int measure_width(Gdiplus::Graphics& g, const Gdiplus::Font& f, const std::wstring& s) {
        Gdiplus::RectF bounds;
        g.MeasureString(s.c_str(), -1, &f, Gdiplus::PointF(0, 0), &bounds);
        return static_cast<int>(bounds.Width + 0.5f);
    }

    void paint(HDC hdc) {
        HDC mem = CreateCompatibleDC(hdc);
        HBITMAP bmp = CreateCompatibleBitmap(hdc, kWinW, kWinH);
        HGDIOBJ old = SelectObject(mem, bmp);

        buttons_.clear();
        M3Palette pal = get_m3_palette(core_.settings().accent, resolve_dark_mode(core_.settings().color_mode));

        {
            Gdiplus::Graphics g(mem);
            g.SetSmoothingMode(Gdiplus::SmoothingModeAntiAlias);
            g.SetTextRenderingHint(Gdiplus::TextRenderingHintClearTypeGridFit);

            Gdiplus::FontFamily ff(L"Segoe UI");
            Gdiplus::Font f_h1(&ff, 20.0f, Gdiplus::FontStyleBold, Gdiplus::UnitPixel);
            Gdiplus::Font f_h2(&ff, 14.0f, Gdiplus::FontStyleBold, Gdiplus::UnitPixel);
            Gdiplus::Font f_bold(&ff, 13.0f, Gdiplus::FontStyleBold, Gdiplus::UnitPixel);
            Gdiplus::Font f_body(&ff, 13.0f, Gdiplus::FontStyleRegular, Gdiplus::UnitPixel);
            Gdiplus::Font f_sm(&ff, 11.5f, Gdiplus::FontStyleRegular, Gdiplus::UnitPixel);

            Gdiplus::SolidBrush b_surf(gcol(pal.surface));
            Gdiplus::SolidBrush b_rail(gcol(pal.surface_container));
            Gdiplus::SolidBrush b_txt(gcol(pal.on_surface));
            Gdiplus::SolidBrush b_sub(gcol(pal.on_surface_variant));
            Gdiplus::SolidBrush b_pri(gcol(pal.primary));
            Gdiplus::Pen p_div(gcol(pal.outline_variant), 1.0f);

            Gdiplus::StringFormat sf;
            sf.SetTrimming(Gdiplus::StringTrimmingEllipsisCharacter);
            sf.SetFormatFlags(Gdiplus::StringFormatFlagsNoWrap);
            Gdiplus::StringFormat csf;
            csf.SetAlignment(Gdiplus::StringAlignmentCenter);
            csf.SetLineAlignment(Gdiplus::StringAlignmentCenter);

            g.FillRectangle(&b_surf, 0, 0, kWinW, kWinH);
            g.FillRectangle(&b_rail, 0, 0, kRailW, kWinH);
            g.DrawLine(&p_div, kRailW, 0, kRailW, kWinH);

            // Brand icon
            draw_miku_icon(g, 18.0f, 20.0f, 40.0f);

            g.DrawString(L"ROBLOX", -1, &f_h2, Gdiplus::RectF(70.0f, 20.0f, 116.0f, 20.0f), &sf, &b_txt);
            std::wstring wver = utf8_to_wide(std::string("v") + kLauncherVersion);
            g.DrawString(wver.c_str(), -1, &f_sm, Gdiplus::RectF(70.0f, 40.0f, 116.0f, 16.0f), &sf, &b_sub);

            const wchar_t* nav_labels[3] = {L"Launch", L"Versions", L"Settings"};
            for (int i = 0; i < 3; ++i) {
                RECT nr{14, 86 + i * 48, kRailW - 14, 86 + i * 48 + 40};
                std::string nid = "nav_" + std::to_string(i);
                bool active = (active_tab_ == i);
                bool hov = (hover_id_ == nid);
                if (active) {
                    fill_rr(g, static_cast<float>(nr.left), static_cast<float>(nr.top),
                            static_cast<float>(nr.right - nr.left), 40.0f, 20.0f, pal.primary_container);
                } else if (hov) {
                    fill_rr(g, static_cast<float>(nr.left), static_cast<float>(nr.top),
                            static_cast<float>(nr.right - nr.left), 40.0f, 20.0f, pal.surface_container_high);
                }
                Gdiplus::SolidBrush nb(gcol(active ? pal.on_primary_container : pal.on_surface));
                g.DrawString(nav_labels[i], -1, active ? &f_bold : &f_body,
                             Gdiplus::RectF(static_cast<float>(nr.left + 18), static_cast<float>(nr.top + 11), 132.0f, 20.0f),
                             &sf, &nb);
                buttons_.push_back({nr, nid, [this, i]() {
                    if (active_tab_ != i) status_banner_.clear();
                    active_tab_ = i;
                }});
            }

            std::wstring mstat = utf8_to_wide(snap_.manifest_loaded
                ? (snap_.manifest_from_cache ? "Manifest: cached" : "Manifest: online")
                : "Manifest: offline");
            g.DrawString(mstat.c_str(), -1, &f_sm, Gdiplus::RectF(18.0f, kWinH - 32.0f, 160.0f, 18.0f), &sf, &b_sub);

            const int cx = kRailW + 26;
            const int cw = kWinW - kRailW - 52;

            if (active_tab_ == 0) {
                g.DrawString(L"Launch", -1, &f_h1, Gdiplus::RectF(static_cast<float>(cx), 18.0f, 220.0f, 28.0f), &sf, &b_txt);

                // Card 1: URI Handlers
                fill_rr(g, static_cast<float>(cx), 60.0f, static_cast<float>(cw), 196.0f, 14.0f, pal.surface_container);
                g.DrawString(L"URI Handlers", -1, &f_h2, Gdiplus::RectF(static_cast<float>(cx + 20), 74.0f, 220.0f, 22.0f), &sf, &b_txt);
                draw_pill(g, f_bold, f_body, pal, RECT{cx + cw - 196, 72, cx + cw - 20, 104}, "btn_repair",
                          "Refresh / Repair", 1, [this]() {
                    std::string err;
                    core_.ensure_self_installed(err);
                    snap_ = build_window_snapshot(core_, true);
                    last_online_ = snap_.manifest_loaded && !snap_.manifest_from_cache;
                    if (snap_.manifest_loaded) {
                        if (core_.register_all_schemes(snap_.manifest, err)) {
                            status_banner_ = "Refreshed manifest and repaired URI handlers.";
                        } else {
                            status_banner_ = "Repair failed: " + err;
                        }
                        refresh_local_snap();
                    } else {
                        status_banner_ = "Could not fetch uri.xml: " + snap_.manifest_error;
                    }
                });

                int sy = 122;
                for (const auto& sc : snap_.schemes) {
                    if (sy > 234) break;
                    std::wstring lbl = utf8_to_wide(sc.name + ":" + (sc.legacy ? "  (legacy)" : ""));
                    g.DrawString(lbl.c_str(), -1, &f_body, Gdiplus::RectF(static_cast<float>(cx + 20), static_cast<float>(sy), 400.0f, 20.0f), &sf, &b_txt);
                    fill_rr(g, static_cast<float>(cx + cw - 122), static_cast<float>(sy - 2), 102.0f, 24.0f, 12.0f,
                            sc.registered ? pal.primary_container : pal.surface_container_high);
                    Gdiplus::SolidBrush bt(gcol(sc.registered ? pal.on_primary_container : pal.error));
                    g.DrawString(sc.registered ? L"Registered" : L"Missing", -1, &f_sm,
                                 Gdiplus::RectF(static_cast<float>(cx + cw - 122), static_cast<float>(sy - 2), 102.0f, 24.0f), &csf, &bt);
                    sy += 30;
                }

                fill_rr(g, static_cast<float>(cx), 272.0f, static_cast<float>(cw), 210.0f, 14.0f, pal.surface_container);
                g.DrawString(L"Quick Launch", -1, &f_h2, Gdiplus::RectF(static_cast<float>(cx + 20), 286.0f, 220.0f, 22.0f), &sf, &b_txt);
                g.DrawString(L"Open June 2007 ROBLOX Studio or browse places on the website.", -1, &f_body, Gdiplus::RectF(static_cast<float>(cx + 20), 316.0f, 480.0f, 20.0f), &sf, &b_sub);
                draw_pill(g, f_bold, f_body, pal, RECT{cx + 20, 348, cx + 196, 384}, "ql_studio", "Open Studio", 0, [this]() {
                    run_with_progress_dialog(core_.settings(), "Starting ROBLOX Studio...", [this](IProgressUi& ui) {
                        return core_.handle_direct_launch("2007", "ide", ui);
                    });
                    refresh_local_snap();
                });
                draw_pill(g, f_bold, f_body, pal, RECT{cx + 208, 348, cx + 360, 384}, "ql_games", "Browse Games", 2, [this]() {
                    std::string base = snap_.manifest.base_url.empty() ? std::string(kDefaultBaseUrl) : snap_.manifest.base_url;
                    open_external(base + "/Games.aspx");
                });
                draw_pill(g, f_bold, f_body, pal, RECT{cx + 20, 404, cx + 184, 438}, "ql_data", "Open Data Folder", 2, [this]() {
                    open_external(core_.data_root());
                });
            } else if (active_tab_ == 1) {
                g.DrawString(L"Versions", -1, &f_h1, Gdiplus::RectF(static_cast<float>(cx), 18.0f, 200.0f, 28.0f), &sf, &b_txt);
                std::string cache_lbl = "Clear cache (" + format_bytes(snap_.cache_bytes) + ")";
                int cache_w = std::max(176, measure_width(g, f_bold, utf8_to_wide(cache_lbl)) + 32);
                draw_pill(g, f_bold, f_body, pal, RECT{cx + cw - cache_w - 104, 18, cx + cw - 104, 50}, "ver_clear",
                          cache_lbl, 1, [this]() {
                    std::string err;
                    if (core_.clear_download_cache(err)) status_banner_ = "Download cache cleared.";
                    else status_banner_ = err;
                    refresh_local_snap();
                });
                draw_pill(g, f_bold, f_body, pal, RECT{cx + cw - 92, 18, cx + cw, 50}, "ver_ref", "Refresh", 2, [this]() {
                    snap_ = build_window_snapshot(core_, true);
                    last_online_ = snap_.manifest_loaded && !snap_.manifest_from_cache;
                    status_banner_ = snap_.manifest_loaded ? "Refreshed from uri.xml." : snap_.manifest_error;
                });

                int max_vis = 6;
                int max_scroll = std::max(0, static_cast<int>(snap_.versions.size()) - max_vis);
                version_scroll_ = std::clamp(version_scroll_, 0, max_scroll);
                int ry = 66;
                for (int idx = version_scroll_; idx < static_cast<int>(snap_.versions.size()) && idx < version_scroll_ + max_vis; ++idx) {
                    const auto& vr = snap_.versions[static_cast<size_t>(idx)];
                    fill_rr(g, static_cast<float>(cx), static_cast<float>(ry), static_cast<float>(cw), 74.0f, 12.0f, pal.surface_container);
                    std::wstring wn = utf8_to_wide(vr.name);
                    g.DrawString(wn.c_str(), -1, &f_bold, Gdiplus::RectF(static_cast<float>(cx + 18), static_cast<float>(ry + 14), 240.0f, 20.0f), &sf, &b_txt);

                    std::wstring st_txt = (vr.state == VersionInstallState::Installed) ? L"Installed"
                        : (vr.state == VersionInstallState::UpdateAvailable ? L"Update" : L"Not installed");
                    int name_w = measure_width(g, f_bold, wn);
                    int badge_w = std::max(84, measure_width(g, f_sm, st_txt) + 22);
                    int badge_x = std::min(cx + 18 + name_w + 12, cx + cw - 296 - badge_w);
                    fill_rr(g, static_cast<float>(badge_x), static_cast<float>(ry + 12), static_cast<float>(badge_w), 22.0f, 11.0f,
                            vr.state == VersionInstallState::Installed ? pal.primary_container : pal.surface_container_high);
                    Gdiplus::SolidBrush bt(gcol(vr.state == VersionInstallState::Installed ? pal.on_primary_container : pal.on_surface_variant));
                    g.DrawString(st_txt.c_str(), -1, &f_sm, Gdiplus::RectF(static_cast<float>(badge_x), static_cast<float>(ry + 12), static_cast<float>(badge_w), 22.0f), &csf, &bt);

                    std::string sub = "v" + vr.version + " · " +
                        (vr.state == VersionInstallState::NotInstalled
                            ? format_bytes(vr.remote_bytes) + " download"
                            : format_bytes(vr.disk_bytes) + " on disk");
                    std::wstring ws = utf8_to_wide(sub);
                    g.DrawString(ws.c_str(), -1, &f_sm, Gdiplus::RectF(static_cast<float>(cx + 18), static_cast<float>(ry + 40), 340.0f, 18.0f), &sf, &b_sub);

                    std::string cid = vr.id, cname = vr.name, cdir = vr.install_dir;
                    bool is_inst = (vr.state != VersionInstallState::NotInstalled);
                    std::string act_lbl = (vr.state == VersionInstallState::NotInstalled) ? "Install"
                        : (vr.state == VersionInstallState::UpdateAvailable ? "Update" : "Reinstall");
                    int bx = cx + cw - 16;
                    if (is_inst) {
                        bx -= 82;
                        draw_pill(g, f_bold, f_body, pal, RECT{bx, ry + 21, bx + 82, ry + 53}, "v_rm_" + cid, "Remove", 3,
                                  [this, cid, cname]() {
                            std::string err;
                            if (core_.remove_client(cid, err)) status_banner_ = "Removed " + cname + ".";
                            else status_banner_ = err;
                            refresh_local_snap();
                        });
                        bx -= (10 + 76);
                        draw_pill(g, f_bold, f_body, pal, RECT{bx, ry + 21, bx + 76, ry + 53}, "v_dir_" + cid, "Folder", 2,
                                  [cdir]() { open_external(cdir); });
                        bx -= (10 + 92);
                        draw_pill(g, f_bold, f_body, pal, RECT{bx, ry + 21, bx + 92, ry + 53}, "v_in_" + cid, act_lbl, 1,
                                  [this, cid, cname]() {
                            const ClientEntry* ce = snap_.manifest.find_client(cid);
                            const PackageEntry* pe = ce ? ce->package_for(current_os()) : nullptr;
                            if (!ce || !pe) return;
                            run_with_progress_dialog(core_.settings(), "Installing " + cname + "...", [&](IProgressUi& ui) {
                                bool did = false;
                                std::string err;
                                if (!core_.ensure_client_installed(*ce, *pe, true, ui, did, err)) {
                                    if (!ui.cancel_token().load()) ui.show_message("ROBLOX Launcher", err, true);
                                    return 1;
                                }
                                return 0;
                            });
                            refresh_local_snap();
                            status_banner_ = "Updated " + cname + ".";
                        });
                    } else {
                        bx -= 96;
                        draw_pill(g, f_bold, f_body, pal, RECT{bx, ry + 21, bx + 96, ry + 53}, "v_in_" + cid, act_lbl, 0,
                                  [this, cid, cname]() {
                            const ClientEntry* ce = snap_.manifest.find_client(cid);
                            const PackageEntry* pe = ce ? ce->package_for(current_os()) : nullptr;
                            if (!ce || !pe) return;
                            run_with_progress_dialog(core_.settings(), "Installing " + cname + "...", [&](IProgressUi& ui) {
                                bool did = false;
                                std::string err;
                                if (!core_.ensure_client_installed(*ce, *pe, false, ui, did, err)) {
                                    if (!ui.cancel_token().load()) ui.show_message("ROBLOX Launcher", err, true);
                                    return 1;
                                }
                                return 0;
                            });
                            refresh_local_snap();
                            status_banner_ = "Installed " + cname + ".";
                        });
                    }
                    ry += 84;
                }
            } else {
                g.DrawString(L"Settings", -1, &f_h1, Gdiplus::RectF(static_cast<float>(cx), 18.0f, 220.0f, 28.0f), &sf, &b_txt);
                Settings& s = core_.settings();

                // Card 1: Appearance
                fill_rr(g, static_cast<float>(cx), 60.0f, static_cast<float>(cw), 168.0f, 14.0f, pal.surface_container);
                g.DrawString(L"Appearance", -1, &f_h2, Gdiplus::RectF(static_cast<float>(cx + 20), 74.0f, 200.0f, 22.0f), &sf, &b_txt);
                g.DrawString(L"Bootstrapper theme", -1, &f_body, Gdiplus::RectF(static_cast<float>(cx + 20), 108.0f, 166.0f, 20.0f), &sf, &b_sub);
                g.DrawString(L"Classic 2008/2011", -1, &f_bold, Gdiplus::RectF(static_cast<float>(cx + 196), 108.0f, 156.0f, 20.0f), &sf, &b_txt);
                draw_pill(g, f_bold, f_body, pal, RECT{cx + 360, 102, cx + 458, 134}, "s_prev", "Preview", 0, [this]() {
                    preview_progress_dialog(core_.settings());
                });

                g.DrawString(L"Color mode", -1, &f_body, Gdiplus::RectF(static_cast<float>(cx + 20), 148.0f, 166.0f, 20.0f), &sf, &b_sub);
                draw_pill(g, f_bold, f_body, pal, RECT{cx + 196, 142, cx + 322, 174}, "s_cmode", color_mode_label(s.color_mode), 1, [this]() {
                    auto& m = core_.settings().color_mode;
                    m = (m == "system") ? "light" : (m == "light" ? "dark" : "system");
                    persist("Color mode saved.");
                });

                g.DrawString(L"Accent color", -1, &f_body, Gdiplus::RectF(static_cast<float>(cx + 20), 190.0f, 166.0f, 20.0f), &sf, &b_sub);
                const char* accents[8] = {"teal", "blue", "purple", "pink", "red", "orange", "green", "gray"};
                for (int i = 0; i < 8; ++i) {
                    RECT sw{cx + 196 + i * 38, 184, cx + 196 + i * 38 + 28, 212};
                    M3Palette ap = get_m3_palette(accents[i], false);
                    fill_rr(g, static_cast<float>(sw.left), static_cast<float>(sw.top), 28.0f, 28.0f, 14.0f, ap.primary);
                    if (s.accent == accents[i]) {
                        stroke_rr(g, static_cast<float>(sw.left - 3), static_cast<float>(sw.top - 3), 34.0f, 34.0f, 17.0f, pal.on_surface, 2.0f);
                    }
                    std::string aname = accents[i];
                    buttons_.push_back({sw, "acc_" + aname, [this, aname]() {
                        core_.settings().accent = aname;
                        persist("Accent set to " + aname + ".");
                    }});
                }

                // Card 2: Client & Shortcuts
                fill_rr(g, static_cast<float>(cx), 242.0f, static_cast<float>(cw), 196.0f, 14.0f, pal.surface_container);
                g.DrawString(L"Client & Shortcuts", -1, &f_h2, Gdiplus::RectF(static_cast<float>(cx + 20), 256.0f, 240.0f, 22.0f), &sf, &b_txt);

                g.DrawString(L"FPS cap", -1, &f_body, Gdiplus::RectF(static_cast<float>(cx + 20), 290.0f, 166.0f, 20.0f), &sf, &b_sub);
                std::string fps_lbl = s.fps_cap > 0 ? std::to_string(s.fps_cap) + " FPS" : "Default";
                draw_pill(g, f_bold, f_body, pal, RECT{cx + 196, 284, cx + 314, 314}, "s_fps", fps_lbl, 1, [this]() {
                    static const int opts[] = {0, 60, 120, 144, 240, 360};
                    int next = 0;
                    for (int i = 0; i < 6; ++i) if (opts[i] == core_.settings().fps_cap) { next = (i + 1) % 6; break; }
                    core_.settings().fps_cap = opts[next];
                    persist("FPS cap saved.");
                });

                if (snap_.any_renderer_fflag) {
                    g.DrawString(L"Renderer", -1, &f_body, Gdiplus::RectF(static_cast<float>(cx + 344), 290.0f, 76.0f, 20.0f), &sf, &b_sub);
                    draw_pill(g, f_bold, f_body, pal, RECT{cx + 426, 284, cx + 552, 314}, "s_rend", renderer_label(s.renderer), 1, [this]() {
                        auto& r = core_.settings().renderer;
                        r = (r == "default") ? "d3d11" : (r == "d3d11" ? "vulkan" : (r == "vulkan" ? "opengl" : "default"));
                        persist("Renderer saved.");
                    });
                }

                g.DrawString(L"Multi-instance", -1, &f_body, Gdiplus::RectF(static_cast<float>(cx + 20), 356.0f, 166.0f, 20.0f), &sf, &b_sub);
                draw_pill(g, f_bold, f_body, pal, RECT{cx + 196, 350, cx + 272, 380}, "s_multi", s.multi_instance ? "On" : "Off",
                          s.multi_instance ? 0 : 2, [this]() {
                    core_.settings().multi_instance = !core_.settings().multi_instance;
                    persist(core_.settings().multi_instance ? "Multi-instance enabled." : "Multi-instance disabled.");
                });

                g.DrawString(L"Desktop shortcut", -1, &f_body, Gdiplus::RectF(static_cast<float>(cx + 20), 396.0f, 166.0f, 20.0f), &sf, &b_sub);
                draw_pill(g, f_bold, f_body, pal, RECT{cx + 196, 390, cx + 272, 420}, "s_desk", s.desktop_shortcut ? "On" : "Off",
                          s.desktop_shortcut ? 0 : 2, [this]() {
                    core_.settings().desktop_shortcut = !core_.settings().desktop_shortcut;
                    std::string serr;
                    sync_shortcuts(core_.installed_launcher_path(), core_.settings().desktop_shortcut, core_.settings().start_menu_shortcut, serr);
                    persist("Shortcuts updated.");
                });

                g.DrawString(L"Start Menu", -1, &f_body, Gdiplus::RectF(static_cast<float>(cx + 344), 396.0f, 120.0f, 20.0f), &sf, &b_sub);
                draw_pill(g, f_bold, f_body, pal, RECT{cx + 468, 390, cx + 544, 420}, "s_start", s.start_menu_shortcut ? "On" : "Off",
                          s.start_menu_shortcut ? 0 : 2, [this]() {
                    core_.settings().start_menu_shortcut = !core_.settings().start_menu_shortcut;
                    std::string serr;
                    sync_shortcuts(core_.installed_launcher_path(), core_.settings().desktop_shortcut, core_.settings().start_menu_shortcut, serr);
                    persist("Shortcuts updated.");
                });
            }

            if (!status_banner_.empty()) {
                std::wstring wb = utf8_to_wide(status_banner_);
                g.DrawString(wb.c_str(), -1, &f_sm, Gdiplus::RectF(static_cast<float>(cx), kWinH - 30.0f, static_cast<float>(cw), 18.0f), &sf, &b_pri);
            }
        }

        BitBlt(hdc, 0, 0, kWinW, kWinH, mem, 0, 0, SRCCOPY);
        SelectObject(mem, old);
        DeleteObject(bmp);
        DeleteDC(mem);
    }

    static LRESULT CALLBACK wnd_proc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
        auto* self = reinterpret_cast<WinMainWindow*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
        if (msg == WM_CREATE) {
            auto* cs = reinterpret_cast<CREATESTRUCTW*>(lp);
            self = static_cast<WinMainWindow*>(cs->lpCreateParams);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(self));
            return 0;
        }
        if (!self) return DefWindowProcW(hwnd, msg, wp, lp);

        switch (msg) {
            case WM_ERASEBKGND:
                return 1;
            case WM_PAINT: {
                PAINTSTRUCT ps;
                HDC hdc = BeginPaint(hwnd, &ps);
                self->paint(hdc);
                EndPaint(hwnd, &ps);
                return 0;
            }
            case WM_MOUSEMOVE: {
                POINT pt{static_cast<short>(LOWORD(lp)), static_cast<short>(HIWORD(lp))};
                std::string nh;
                for (const auto& b : self->buttons_) {
                    if (PtInRect(&b.rc, pt)) { nh = b.id; break; }
                }
                if (nh != self->hover_id_) {
                    self->hover_id_ = nh;
                    InvalidateRect(hwnd, nullptr, FALSE);
                }
                return 0;
            }
            case WM_LBUTTONUP: {
                POINT pt{static_cast<short>(LOWORD(lp)), static_cast<short>(HIWORD(lp))};
                std::function<void()> act;
                for (const auto& b : self->buttons_) {
                    if (PtInRect(&b.rc, pt)) { act = b.on_click; break; }
                }
                if (act) {
                    act();
                    InvalidateRect(hwnd, nullptr, FALSE);
                }
                return 0;
            }
            case WM_MOUSEWHEEL: {
                if (self->active_tab_ == 1) {
                    int delta = GET_WHEEL_DELTA_WPARAM(wp);
                    self->version_scroll_ += (delta > 0) ? -1 : 1;
                    InvalidateRect(hwnd, nullptr, FALSE);
                }
                return 0;
            }
            case WM_DESTROY:
                PostQuitMessage(0);
                return 0;
        }
        return DefWindowProcW(hwnd, msg, wp, lp);
    }

    LauncherCore& core_;
    MainWindowSnapshot snap_;
    bool last_online_ = false;
    HWND hwnd_ = nullptr;
    int active_tab_ = 0;
    int version_scroll_ = 0;
    std::string status_banner_;
    std::string hover_id_;
    std::vector<HitButton> buttons_;
};

} // namespace

int run_main_window(LauncherCore& core) {
    WinMainWindow wnd(core);
    return wnd.run();
}

} // namespace mbx
