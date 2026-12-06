#include "ui/common_window_model.hpp"
#include "ui/common_theme.hpp"
#include "ui/app_icon_data.hpp"
#include "ui/progress_dialog.hpp"
#include "platform/fs.hpp"
#include "platform/registry.hpp"
#include "platform/runner.hpp"

#include <X11/Xatom.h>
#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <X11/keysym.h>
#include <X11/extensions/Xrender.h>
#include <X11/Xft/Xft.h>

#include <algorithm>
#include <cstdio>
#include <cstdlib>
#include <functional>
#include <string>
#include <vector>

namespace mbx {

namespace {

constexpr int kWinW = 920;
constexpr int kWinH = 620;
constexpr int kRailW = 196;

struct Rect {
    int x, y, w, h;
    bool contains(int px, int py) const {
        return px >= x && px < x + w && py >= y && py < y + h;
    }
};

struct HitButton {
    Rect rc;
    std::string id;
    std::function<void()> on_click;
};

unsigned long rgb_pixel(Rgb c) {
    return (static_cast<unsigned long>(c.r) << 16) |
           (static_cast<unsigned long>(c.g) << 8) |
           (static_cast<unsigned long>(c.b));
}

XRenderColor rgb_xrender(Rgb c) {
    XRenderColor rc {};
    rc.red   = static_cast<unsigned short>(c.r * 257);
    rc.green = static_cast<unsigned short>(c.g * 257);
    rc.blue  = static_cast<unsigned short>(c.b * 257);
    rc.alpha = 0xFFFF;
    return rc;
}

Rgb shade(Rgb c, int delta) {
    return Rgb{
        static_cast<uint8_t>(std::clamp(static_cast<int>(c.r) + delta, 0, 255)),
        static_cast<uint8_t>(std::clamp(static_cast<int>(c.g) + delta, 0, 255)),
        static_cast<uint8_t>(std::clamp(static_cast<int>(c.b) + delta, 0, 255))
    };
}

// Sets 32x32 + 48x48 ARGB Miku icons on _NET_WM_ICON for KDE/X11 titlebar & taskbar.
void set_window_icon(Display* dpy, Window win) {
    std::vector<unsigned long> data;
    auto append_icon = [&](const unsigned char* rgba, int sz) {
        data.push_back(static_cast<unsigned long>(sz));
        data.push_back(static_cast<unsigned long>(sz));
        for (int i = 0; i < sz * sz; ++i) {
            unsigned long r = rgba[i * 4 + 0];
            unsigned long g = rgba[i * 4 + 1];
            unsigned long b = rgba[i * 4 + 2];
            unsigned long a = rgba[i * 4 + 3];
            data.push_back((a << 24) | (r << 16) | (g << 8) | b);
        }
    };
    append_icon(kAppIcon32Rgba, kAppIcon32Size);
    append_icon(kAppIcon48Rgba, kAppIcon48Size);
    Atom icon_atom = XInternAtom(dpy, "_NET_WM_ICON", False);
    XChangeProperty(dpy, win, icon_atom, XA_CARDINAL, 32, PropModeReplace,
                    reinterpret_cast<const unsigned char*>(data.data()),
                    static_cast<int>(data.size()));
}

void draw_rgba_icon_x11(Display* dpy, Drawable drw, Visual* visual, int depth, GC gc,
                        int dst_x, int dst_y, const unsigned char* rgba, int sz, Rgb bg) {
    auto* buf = static_cast<unsigned char*>(std::malloc(static_cast<size_t>(sz * sz * 4)));
    if (!buf) return;
    for (int i = 0; i < sz * sz; ++i) {
        unsigned a = rgba[i * 4 + 3];
        unsigned inv = 255 - a;
        unsigned r = (rgba[i * 4 + 0] * a + bg.r * inv + 127) / 255;
        unsigned g = (rgba[i * 4 + 1] * a + bg.g * inv + 127) / 255;
        unsigned b = (rgba[i * 4 + 2] * a + bg.b * inv + 127) / 255;
        buf[i * 4 + 0] = static_cast<unsigned char>(b);
        buf[i * 4 + 1] = static_cast<unsigned char>(g);
        buf[i * 4 + 2] = static_cast<unsigned char>(r);
        buf[i * 4 + 3] = 0xff;
    }
    XImage* img = XCreateImage(dpy, visual, static_cast<unsigned>(depth), ZPixmap, 0,
                               reinterpret_cast<char*>(buf), static_cast<unsigned>(sz),
                               static_cast<unsigned>(sz), 32, 0);
    if (img) {
        XPutImage(dpy, drw, gc, img, 0, 0, dst_x, dst_y, static_cast<unsigned>(sz), static_cast<unsigned>(sz));
        XDestroyImage(img); // frees buf too
    } else {
        std::free(buf);
    }
}

void fill_rounded(Display* dpy, Drawable drw, GC gc, int x, int y, int w, int h, int r) {
    if (w <= 0 || h <= 0) return;
    r = std::min(r, std::min(w / 2, h / 2));
    if (r <= 0) {
        XFillRectangle(dpy, drw, gc, x, y, static_cast<unsigned>(w), static_cast<unsigned>(h));
        return;
    }
    int d = r * 2;
    XFillRectangle(dpy, drw, gc, x + r, y, static_cast<unsigned>(std::max(0, w - d)), static_cast<unsigned>(h));
    XFillRectangle(dpy, drw, gc, x, y + r, static_cast<unsigned>(w), static_cast<unsigned>(std::max(0, h - d)));
    // XFillArc covers [x, x+d], so subtract 1 from right/bottom diameter offset to stay flush.
    int ad = std::max(1, d - 1);
    XFillArc(dpy, drw, gc, x, y, static_cast<unsigned>(ad), static_cast<unsigned>(ad), 90 * 64, 90 * 64);
    XFillArc(dpy, drw, gc, x + w - ad - 1, y, static_cast<unsigned>(ad), static_cast<unsigned>(ad), 0, 90 * 64);
    XFillArc(dpy, drw, gc, x, y + h - ad - 1, static_cast<unsigned>(ad), static_cast<unsigned>(ad), 180 * 64, 90 * 64);
    XFillArc(dpy, drw, gc, x + w - ad - 1, y + h - ad - 1, static_cast<unsigned>(ad), static_cast<unsigned>(ad), 270 * 64, 90 * 64);
}

void stroke_rounded(Display* dpy, Drawable drw, GC gc, int x, int y, int w, int h, int r) {
    if (w <= 2 || h <= 2) return;
    r = std::min(r, std::min(w / 2, h / 2));
    int d = r * 2;
    int x2 = x + w - 1;
    int y2 = y + h - 1;
    XDrawLine(dpy, drw, gc, x + r, y, x2 - r, y);
    XDrawLine(dpy, drw, gc, x + r, y2, x2 - r, y2);
    if (y + r < y2 - r) {
        XDrawLine(dpy, drw, gc, x, y + r, x, y2 - r);
        XDrawLine(dpy, drw, gc, x2, y + r, x2, y2 - r);
    }
    int ad = std::max(1, d - 1);
    XDrawArc(dpy, drw, gc, x, y, static_cast<unsigned>(ad), static_cast<unsigned>(ad), 90 * 64, 90 * 64);
    XDrawArc(dpy, drw, gc, x2 - ad, y, static_cast<unsigned>(ad), static_cast<unsigned>(ad), 0, 90 * 64);
    XDrawArc(dpy, drw, gc, x, y2 - ad, static_cast<unsigned>(ad), static_cast<unsigned>(ad), 180 * 64, 90 * 64);
    XDrawArc(dpy, drw, gc, x2 - ad, y2 - ad, static_cast<unsigned>(ad), static_cast<unsigned>(ad), 270 * 64, 90 * 64);
}

std::string theme_label(const std::string&) {
    return "Classic 2008/2011";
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

std::string linux_display_label(const std::string& d) {
    if (d == "wayland") return "Wine Wayland";
    if (d == "x11") return "Force X11";
    return "Auto";
}

std::string linux_display_hint(const std::string& d) {
    if (d == "wayland") return "Unsets DISPLAY for Wine (fixes KDE/Wayland mouse)";
    if (d == "x11") return "Forces X11 for Studio only (players keep defaults)";
    return "Uses session defaults (XWayland for Wine)";
}

} // namespace

int run_main_window(LauncherCore& core) {
    static bool x_inited = false;
    if (!x_inited) {
        XInitThreads();
        x_inited = true;
    }

    // Ensure launcher is self-installed and fetch initial snapshot
    std::string init_err;
    core.ensure_self_installed(init_err);
    MainWindowSnapshot snap = build_window_snapshot(core, true);
    bool last_online = snap.manifest_loaded && !snap.manifest_from_cache;
    if (snap.manifest_loaded) {
        std::string rerr;
        core.register_all_schemes(snap.manifest, rerr);
        snap = build_window_snapshot(core, false);
        if (last_online) snap.manifest_from_cache = false;
    }

    auto refresh_local_snap = [&]() {
        snap = build_window_snapshot(core, false);
        if (last_online) snap.manifest_from_cache = false;
    };

    Display* dpy = XOpenDisplay(nullptr);
    if (!dpy) {
        std::fprintf(stderr, "[ROBLOX] Launcher ready (%s). Registered %zu scheme(s).\n",
                     core.data_root().c_str(), snap.schemes.size());
        return 0;
    }

    int screen = DefaultScreen(dpy);
    Window root = RootWindow(dpy, screen);
    Visual* visual = DefaultVisual(dpy, screen);
    Colormap cmap = DefaultColormap(dpy, screen);
    int depth = DefaultDepth(dpy, screen);

    int px = std::max(0, (DisplayWidth(dpy, screen) - kWinW) / 2);
    int py = std::max(0, (DisplayHeight(dpy, screen) - kWinH) / 2);

    M3Palette pal = get_m3_palette(core.settings().accent, resolve_dark_mode(core.settings().color_mode));

    XSetWindowAttributes swa {};
    swa.background_pixel = rgb_pixel(pal.surface);
    swa.event_mask = ExposureMask | ButtonPressMask | ButtonReleaseMask |
                     PointerMotionMask | KeyPressMask | StructureNotifyMask;

    Window win = XCreateWindow(dpy, root, px, py, kWinW, kWinH, 0, depth, InputOutput, visual,
                               CWBackPixel | CWEventMask, &swa);
    XStoreName(dpy, win, "ROBLOX Launcher");
    Atom net_wm_name = XInternAtom(dpy, "_NET_WM_NAME", False);
    Atom utf8_str = XInternAtom(dpy, "UTF8_STRING", False);
    XChangeProperty(dpy, win, net_wm_name, utf8_str, 8, PropModeReplace,
                    reinterpret_cast<const unsigned char*>("ROBLOX Launcher"), 15);
    set_window_icon(dpy, win);

    XSizeHints hints {};
    hints.flags = PMinSize | PMaxSize | PPosition;
    hints.min_width = hints.max_width = kWinW;
    hints.min_height = hints.max_height = kWinH;
    hints.x = px;
    hints.y = py;
    XSetWMNormalHints(dpy, win, &hints);

    Atom wm_delete = XInternAtom(dpy, "WM_DELETE_WINDOW", False);
    XSetWMProtocols(dpy, win, &wm_delete, 1);

    XMapRaised(dpy, win);
    XMoveWindow(dpy, win, px, py);

    Pixmap back = XCreatePixmap(dpy, win, kWinW, kWinH, static_cast<unsigned>(depth));
    GC gc = XCreateGC(dpy, back, 0, nullptr);
    XftDraw* draw = XftDrawCreate(dpy, back, visual, cmap);

    XftFont* f_h1   = XftFontOpenName(dpy, screen, "sans-serif:bold:pixelsize=20");
    XftFont* f_h2   = XftFontOpenName(dpy, screen, "sans-serif:bold:pixelsize=14");
    XftFont* f_body = XftFontOpenName(dpy, screen, "sans-serif:pixelsize=13");
    XftFont* f_bold = XftFontOpenName(dpy, screen, "sans-serif:bold:pixelsize=13");
    XftFont* f_sm   = XftFontOpenName(dpy, screen, "sans-serif:pixelsize=11.5");

    auto text_width = [&](XftFont* f, const std::string& text) -> int {
        if (!f || text.empty()) return 0;
        XGlyphInfo ext {};
        XftTextExtentsUtf8(dpy, f, reinterpret_cast<const FcChar8*>(text.c_str()),
                           static_cast<int>(text.size()), &ext);
        return ext.xOff;
    };

    auto draw_text = [&](XftFont* f, Rgb col, int x, int y, const std::string& text) {
        if (!f || text.empty()) return;
        XftColor xc {};
        XRenderColor xr = rgb_xrender(col);
        XftColorAllocValue(dpy, visual, cmap, &xr, &xc);
        XftDrawStringUtf8(draw, &xc, f, x, y,
                          reinterpret_cast<const FcChar8*>(text.c_str()), static_cast<int>(text.size()));
        XftColorFree(dpy, visual, cmap, &xc);
    };

    auto draw_centered = [&](XftFont* f, Rgb col, Rect r, const std::string& text) {
        if (!f || text.empty()) return;
        int w = text_width(f, text);
        int lx = r.x + (r.w - w) / 2;
        int ly = r.y + (r.h + f->ascent - f->descent) / 2;
        draw_text(f, col, lx, ly, text);
    };

    int active_tab = 0; // 0 = Launch, 1 = Versions, 2 = Settings
    int version_scroll = 0;
    int active_field = 0; // 0 = none, 1 = wine_binary, 2 = wine_prefix
    std::string status_banner;
    std::string hover_id;
    std::vector<HitButton> buttons;

    auto persist_settings = [&](const std::string& msg) {
        std::string err;
        save_settings(core.data_root(), core.settings(), err);
        status_banner = err.empty() ? msg : err;
    };

    auto draw_pill = [&](Rect r, const std::string& id, const std::string& label,
                         int variant, std::function<void()> cb) {
        // variant: 0=filled primary, 1=tonal secondary, 2=outlined, 3=danger outlined
        bool hov = (hover_id == id);
        int d = pal.is_dark ? 14 : -10;
        if (variant == 0) {
            XSetForeground(dpy, gc, rgb_pixel(hov ? shade(pal.primary, d) : pal.primary));
            fill_rounded(dpy, back, gc, r.x, r.y, r.w, r.h, r.h / 2);
            draw_centered(f_bold, pal.on_primary, r, label);
        } else if (variant == 1) {
            XSetForeground(dpy, gc, rgb_pixel(hov ? shade(pal.secondary_container, d) : pal.secondary_container));
            fill_rounded(dpy, back, gc, r.x, r.y, r.w, r.h, r.h / 2);
            draw_centered(f_bold, pal.on_secondary_container, r, label);
        } else if (variant == 2) {
            if (hov) {
                XSetForeground(dpy, gc, rgb_pixel(pal.surface_container_high));
                fill_rounded(dpy, back, gc, r.x, r.y, r.w, r.h, r.h / 2);
            }
            XSetForeground(dpy, gc, rgb_pixel(pal.outline_variant));
            stroke_rounded(dpy, back, gc, r.x, r.y, r.w, r.h, r.h / 2);
            draw_centered(f_body, pal.on_surface, r, label);
        } else {
            if (hov) {
                XSetForeground(dpy, gc, rgb_pixel(pal.surface_container_high));
                fill_rounded(dpy, back, gc, r.x, r.y, r.w, r.h, r.h / 2);
            }
            XSetForeground(dpy, gc, rgb_pixel(pal.error));
            stroke_rounded(dpy, back, gc, r.x, r.y, r.w, r.h, r.h / 2);
            draw_centered(f_body, pal.error, r, label);
        }
        buttons.push_back({r, id, std::move(cb)});
    };

    auto render = [&]() {
        pal = get_m3_palette(core.settings().accent, resolve_dark_mode(core.settings().color_mode));
        buttons.clear();

        // Full surface background
        XSetForeground(dpy, gc, rgb_pixel(pal.surface));
        XFillRectangle(dpy, back, gc, 0, 0, kWinW, kWinH);

        // Left navigation rail
        XSetForeground(dpy, gc, rgb_pixel(pal.surface_container));
        XFillRectangle(dpy, back, gc, 0, 0, kRailW, kWinH);
        XSetForeground(dpy, gc, rgb_pixel(pal.outline_variant));
        XDrawLine(dpy, back, gc, kRailW, 0, kRailW, kWinH);

        // Brand icon + title
        draw_rgba_icon_x11(dpy, back, visual, depth, gc, 18, 20, kAppIcon40Rgba, kAppIcon40Size, pal.surface_container);
        draw_text(f_h2, pal.on_surface, 70, 38, "ROBLOX");
        draw_text(f_sm, pal.on_surface_variant, 70, 55, std::string("v") + kLauncherVersion);

        const char* nav_names[3] = {"Launch", "Versions", "Settings"};
        for (int i = 0; i < 3; ++i) {
            Rect nr{14, 86 + i * 48, kRailW - 28, 40};
            std::string nid = "nav_" + std::to_string(i);
            bool active = (active_tab == i);
            bool hov = (hover_id == nid);
            if (active) {
                XSetForeground(dpy, gc, rgb_pixel(pal.primary_container));
                fill_rounded(dpy, back, gc, nr.x, nr.y, nr.w, nr.h, 20);
            } else if (hov) {
                XSetForeground(dpy, gc, rgb_pixel(pal.surface_container_high));
                fill_rounded(dpy, back, gc, nr.x, nr.y, nr.w, nr.h, 20);
            }
            draw_text(active ? f_bold : f_body, active ? pal.on_primary_container : pal.on_surface,
                      nr.x + 18, nr.y + 25, nav_names[i]);
            buttons.push_back({nr, nid, [&, i]() {
                if (active_tab != i) status_banner.clear();
                active_tab = i;
                active_field = 0;
            }});
        }

        // Bottom manifest status in rail
        std::string mstat = snap.manifest_loaded
            ? (snap.manifest_from_cache ? "Manifest: cached" : "Manifest: online")
            : "Manifest: offline";
        draw_text(f_sm, pal.on_surface_variant, 18, kWinH - 22, mstat);

        // Content area
        const int cx = kRailW + 26;
        const int cw = kWinW - kRailW - 52;

        if (active_tab == 0) {
            // === LAUNCH TAB ===
            draw_text(f_h1, pal.on_surface, cx, 40, "Launch");

            // Card 1: URI handler status
            Rect c1{cx, 60, cw, 196};
            XSetForeground(dpy, gc, rgb_pixel(pal.surface_container));
            fill_rounded(dpy, back, gc, c1.x, c1.y, c1.w, c1.h, 14);
            draw_text(f_h2, pal.on_surface, c1.x + 20, c1.y + 30, "URI Handlers");
            draw_pill(Rect{c1.x + c1.w - 196, c1.y + 12, 176, 32}, "btn_repair",
                      "Refresh / Repair", 1, [&]() {
                std::string err;
                core.ensure_self_installed(err);
                snap = build_window_snapshot(core, true);
                last_online = snap.manifest_loaded && !snap.manifest_from_cache;
                if (snap.manifest_loaded) {
                    if (core.register_all_schemes(snap.manifest, err)) {
                        status_banner = "Refreshed manifest and repaired URI handlers.";
                    } else {
                        status_banner = "Repair failed: " + err;
                    }
                    refresh_local_snap();
                } else {
                    status_banner = "Could not fetch uri.xml: " + snap.manifest_error;
                }
            });

            int sy = c1.y + 64;
            for (const auto& sc : snap.schemes) {
                if (sy > c1.y + c1.h - 18) break;
                std::string label = sc.name + ":" + (sc.legacy ? "  (legacy)" : "");
                draw_text(f_body, pal.on_surface, c1.x + 20, sy + 15, label);
                Rect badge{c1.x + c1.w - 122, sy - 2, 102, 24};
                XSetForeground(dpy, gc, rgb_pixel(sc.registered ? pal.primary_container : pal.surface_container_high));
                fill_rounded(dpy, back, gc, badge.x, badge.y, badge.w, badge.h, 12);
                draw_centered(f_sm, sc.registered ? pal.on_primary_container : pal.error,
                              badge, sc.registered ? "Registered" : "Missing");
                sy += 30;
            }
            if (snap.schemes.empty()) {
                draw_text(f_body, pal.on_surface_variant, c1.x + 20, sy + 15,
                          "No manifest loaded. Click Refresh / Repair.");
            }

            Rect c2{cx, 272, cw, 210};
            XSetForeground(dpy, gc, rgb_pixel(pal.surface_container));
            fill_rounded(dpy, back, gc, c2.x, c2.y, c2.w, c2.h, 14);
            draw_text(f_h2, pal.on_surface, c2.x + 20, c2.y + 30, "Quick Launch");

            draw_text(f_body, pal.on_surface_variant, c2.x + 20, c2.y + 60, "Open June 2007 ROBLOX Studio or browse places on the website.");
            draw_pill(Rect{c2.x + 20, c2.y + 76, 176, 36}, "ql_studio", "Open Studio", 0, [&]() {
                run_with_progress_dialog(core.settings(), "Starting ROBLOX Studio...", [&](IProgressUi& ui) {
                    return core.handle_direct_launch("2007", "ide", ui);
                });
                refresh_local_snap();
            });
            draw_pill(Rect{c2.x + 208, c2.y + 76, 152, 36}, "ql_games", "Browse Games", 2, [&]() {
                std::string base = snap.manifest.base_url.empty() ? std::string(kDefaultBaseUrl) : snap.manifest.base_url;
                open_external(base + "/Games.aspx");
            });
            draw_pill(Rect{c2.x + 20, c2.y + 132, 164, 34}, "ql_data", "Open Data Folder", 2, [&]() {
                open_external(core.data_root());
            });
        } else if (active_tab == 1) {
            // === VERSIONS TAB ===
            draw_text(f_h1, pal.on_surface, cx, 40, "Versions");
            std::string cache_lbl = "Clear cache (" + format_bytes(snap.cache_bytes) + ")";
            int cache_w = std::max(176, text_width(f_bold, cache_lbl) + 32);
            draw_pill(Rect{cx + cw - cache_w - 104, 18, cache_w, 32}, "ver_clear_cache",
                      cache_lbl, 1, [&]() {
                std::string err;
                if (core.clear_download_cache(err)) {
                    status_banner = "Download cache cleared.";
                } else {
                    status_banner = "Clear cache failed: " + err;
                }
                refresh_local_snap();
            });
            draw_pill(Rect{cx + cw - 92, 18, 92, 32}, "ver_refresh", "Refresh", 2, [&]() {
                snap = build_window_snapshot(core, true);
                last_online = snap.manifest_loaded && !snap.manifest_from_cache;
                status_banner = snap.manifest_loaded ? "Refreshed from uri.xml." : snap.manifest_error;
            });

            int max_vis = 6;
            int max_scroll = std::max(0, static_cast<int>(snap.versions.size()) - max_vis);
            version_scroll = std::clamp(version_scroll, 0, max_scroll);

            int ry = 66;
            for (int idx = version_scroll; idx < static_cast<int>(snap.versions.size()) && idx < version_scroll + max_vis; ++idx) {
                const auto& vr = snap.versions[static_cast<size_t>(idx)];
                Rect card{cx, ry, cw, 74};
                XSetForeground(dpy, gc, rgb_pixel(pal.surface_container));
                fill_rounded(dpy, back, gc, card.x, card.y, card.w, card.h, 12);

                draw_text(f_bold, pal.on_surface, card.x + 18, card.y + 28, vr.name);

                // Inline status badge right next to the client name — never overlaps right-aligned buttons.
                std::string st_txt = (vr.state == VersionInstallState::Installed) ? "Installed"
                    : (vr.state == VersionInstallState::UpdateAvailable ? "Update" : "Not installed");
                int name_w = text_width(f_bold, vr.name);
                int badge_w = std::max(84, text_width(f_sm, st_txt) + 22);
                int badge_x = std::min(card.x + 18 + name_w + 12, card.x + cw - 296 - badge_w);
                Rect badge{badge_x, card.y + 12, badge_w, 22};
                XSetForeground(dpy, gc, rgb_pixel(vr.state == VersionInstallState::Installed ? pal.primary_container : pal.surface_container_high));
                fill_rounded(dpy, back, gc, badge.x, badge.y, badge.w, badge.h, 11);
                draw_centered(f_sm, vr.state == VersionInstallState::Installed ? pal.on_primary_container : pal.on_surface_variant,
                              badge, st_txt);

                std::string sub = "v" + vr.version + (vr.wine ? " · Wine" : " · Native");
                if (vr.state == VersionInstallState::NotInstalled) {
                    sub += " · " + format_bytes(vr.remote_bytes) + " download";
                } else {
                    sub += " · " + format_bytes(vr.disk_bytes) + " on disk";
                }
                draw_text(f_sm, pal.on_surface_variant, card.x + 18, card.y + 52, sub);

                std::string cid = vr.id;
                std::string cname = vr.name;
                std::string cdir = vr.install_dir;
                bool is_inst = (vr.state != VersionInstallState::NotInstalled);
                std::string act_lbl = (vr.state == VersionInstallState::NotInstalled) ? "Install"
                    : (vr.state == VersionInstallState::UpdateAvailable ? "Update" : "Reinstall");

                int bx = card.x + card.w - 16;
                if (is_inst) {
                    bx -= 82;
                    draw_pill(Rect{bx, card.y + 21, 82, 32}, "v_rm_" + cid, "Remove", 3, [&, cid, cname]() {
                        std::string err;
                        if (core.remove_client(cid, err)) status_banner = "Removed " + cname + ".";
                        else status_banner = err;
                        refresh_local_snap();
                    });
                    bx -= (10 + 76);
                    draw_pill(Rect{bx, card.y + 21, 76, 32}, "v_dir_" + cid, "Folder", 2, [&, cdir]() {
                        open_external(cdir);
                    });
                    bx -= (10 + 92);
                    draw_pill(Rect{bx, card.y + 21, 92, 32}, "v_in_" + cid, act_lbl, 1, [&, cid, cname]() {
                        const ClientEntry* ce = snap.manifest.find_client(cid);
                        const PackageEntry* pe = ce ? ce->package_for(current_os()) : nullptr;
                        if (!ce || !pe) {
                            status_banner = "Package not in manifest.";
                            return;
                        }
                        run_with_progress_dialog(core.settings(), "Installing " + cname + "...", [&](IProgressUi& ui) {
                            bool did = false;
                            std::string err;
                            if (!core.ensure_client_installed(*ce, *pe, true, ui, did, err)) {
                                if (!ui.cancel_token().load()) ui.show_message("ROBLOX Launcher", err, true);
                                return 1;
                            }
                            return 0;
                        });
                        refresh_local_snap();
                        status_banner = "Updated " + cname + ".";
                    });
                } else {
                    bx -= 96;
                    draw_pill(Rect{bx, card.y + 21, 96, 32}, "v_in_" + cid, act_lbl, 0, [&, cid, cname]() {
                        const ClientEntry* ce = snap.manifest.find_client(cid);
                        const PackageEntry* pe = ce ? ce->package_for(current_os()) : nullptr;
                        if (!ce || !pe) {
                            status_banner = "Package not in manifest.";
                            return;
                        }
                        run_with_progress_dialog(core.settings(), "Installing " + cname + "...", [&](IProgressUi& ui) {
                            bool did = false;
                            std::string err;
                            if (!core.ensure_client_installed(*ce, *pe, false, ui, did, err)) {
                                if (!ui.cancel_token().load()) ui.show_message("ROBLOX Launcher", err, true);
                                return 1;
                            }
                            return 0;
                        });
                        refresh_local_snap();
                        status_banner = "Installed " + cname + ".";
                    });
                }

                ry += 84;
            }
        } else {
            // === SETTINGS TAB ===
            draw_text(f_h1, pal.on_surface, cx, 40, "Settings");
            Settings& s = core.settings();

            // Card 1: Theme & Appearance
            Rect c1{cx, 60, cw, 168};
            XSetForeground(dpy, gc, rgb_pixel(pal.surface_container));
            fill_rounded(dpy, back, gc, c1.x, c1.y, c1.w, c1.h, 14);
            draw_text(f_h2, pal.on_surface, c1.x + 20, c1.y + 28, "Appearance");

            draw_text(f_body, pal.on_surface_variant, c1.x + 20, c1.y + 62, "Bootstrapper theme");
            draw_text(f_bold, pal.on_surface, c1.x + 196, c1.y + 62, theme_label(s.theme));
            draw_pill(Rect{c1.x + 360, c1.y + 42, 98, 32}, "s_preview", "Preview", 0, [&]() {
                preview_progress_dialog(core.settings());
            });

            draw_text(f_body, pal.on_surface_variant, c1.x + 20, c1.y + 102, "Color mode");
            draw_pill(Rect{c1.x + 196, c1.y + 82, 126, 32}, "s_cmode", color_mode_label(s.color_mode), 1, [&]() {
                if (s.color_mode == "system") s.color_mode = "light";
                else if (s.color_mode == "light") s.color_mode = "dark";
                else s.color_mode = "system";
                persist_settings("Color mode saved.");
            });

            draw_text(f_body, pal.on_surface_variant, c1.x + 20, c1.y + 144, "Accent color");
            const char* accents[8] = {"teal", "blue", "purple", "pink", "red", "orange", "green", "gray"};
            for (int i = 0; i < 8; ++i) {
                Rect sw{c1.x + 196 + i * 38, c1.y + 124, 28, 28};
                M3Palette ap = get_m3_palette(accents[i], false);
                XSetForeground(dpy, gc, rgb_pixel(ap.primary));
                fill_rounded(dpy, back, gc, sw.x, sw.y, sw.w, sw.h, 14);
                if (s.accent == accents[i]) {
                    XSetForeground(dpy, gc, rgb_pixel(pal.on_surface));
                    stroke_rounded(dpy, back, gc, sw.x - 3, sw.y - 3, sw.w + 6, sw.h + 6, 17);
                }
                std::string aname = accents[i];
                buttons.push_back({sw, "acc_" + aname, [&, aname]() {
                    s.accent = aname;
                    persist_settings("Accent set to " + aname + ".");
                }});
            }

            // Card 2: Client & Shortcuts
            Rect c2{cx, 242, cw, 154};
            XSetForeground(dpy, gc, rgb_pixel(pal.surface_container));
            fill_rounded(dpy, back, gc, c2.x, c2.y, c2.w, c2.h, 14);
            draw_text(f_h2, pal.on_surface, c2.x + 20, c2.y + 28, "Client & Shortcuts");

            draw_text(f_body, pal.on_surface_variant, c2.x + 20, c2.y + 62, "FPS cap");
            std::string fps_lbl = s.fps_cap > 0 ? std::to_string(s.fps_cap) + " FPS" : "Default";
            draw_pill(Rect{c2.x + 196, c2.y + 42, 118, 30}, "s_fps", fps_lbl, 1, [&]() {
                static const int opts[] = {0, 60, 120, 144, 240, 360};
                int next = 0;
                for (int i = 0; i < 6; ++i) if (opts[i] == s.fps_cap) { next = (i + 1) % 6; break; }
                s.fps_cap = opts[next];
                persist_settings("FPS cap saved.");
            });

            if (snap.any_renderer_fflag) {
                draw_text(f_body, pal.on_surface_variant, c2.x + 344, c2.y + 62, "Renderer");
                draw_pill(Rect{c2.x + 426, c2.y + 42, 126, 30}, "s_rend", renderer_label(s.renderer), 1, [&]() {
                    if (s.renderer == "default") s.renderer = "d3d11";
                    else if (s.renderer == "d3d11") s.renderer = "vulkan";
                    else if (s.renderer == "vulkan") s.renderer = "opengl";
                    else s.renderer = "default";
                    persist_settings("Renderer saved.");
                });
            }

            draw_text(f_body, pal.on_surface_variant, c2.x + 20, c2.y + 130, "Multi-instance");
            draw_pill(Rect{c2.x + 196, c2.y + 110, 76, 30}, "s_multi", s.multi_instance ? "On" : "Off",
                      s.multi_instance ? 0 : 2, [&]() {
                s.multi_instance = !s.multi_instance;
                persist_settings(s.multi_instance ? "Multi-instance enabled." : "Multi-instance disabled.");
            });

            draw_text(f_body, pal.on_surface_variant, c2.x + 344, c2.y + 130, "Desktop shortcut");
            draw_pill(Rect{c2.x + 480, c2.y + 110, 76, 30}, "s_desk", s.desktop_shortcut ? "On" : "Off",
                      s.desktop_shortcut ? 0 : 2, [&]() {
                s.desktop_shortcut = !s.desktop_shortcut;
                std::string serr;
                sync_shortcuts(core.installed_launcher_path(), s.desktop_shortcut, s.start_menu_shortcut, serr);
                persist_settings("Desktop shortcut updated.");
            });

            // Card 3: Linux / Wine / Proton
            Rect c3{cx, 410, cw, 166};
            XSetForeground(dpy, gc, rgb_pixel(pal.surface_container));
            fill_rounded(dpy, back, gc, c3.x, c3.y, c3.w, c3.h, 14);
            draw_text(f_h2, pal.on_surface, c3.x + 20, c3.y + 28, "Linux & Wine / Proton");

            draw_text(f_body, pal.on_surface_variant, c3.x + 20, c3.y + 62, "Display backend");
            draw_pill(Rect{c3.x + 196, c3.y + 42, 134, 30}, "s_disp", linux_display_label(s.linux_display),
                      s.linux_display == "auto" ? 2 : 0, [&]() {
                if (s.linux_display == "auto") s.linux_display = "wayland";
                else if (s.linux_display == "wayland") s.linux_display = "x11";
                else s.linux_display = "auto";
                persist_settings("Display backend: " + linux_display_label(s.linux_display) + " (" + linux_display_hint(s.linux_display) + ").");
            });
            draw_text(f_sm, pal.on_surface_variant, c3.x + 344, c3.y + 61,
                      linux_display_hint(s.linux_display));

            auto draw_input = [&](Rect r, int field_id, const std::string& label, const std::string& val, const std::string& ph) {
                draw_text(f_body, pal.on_surface_variant, c3.x + 20, r.y + 20, label);
                bool focused = (active_field == field_id);
                XSetForeground(dpy, gc, rgb_pixel(pal.surface));
                fill_rounded(dpy, back, gc, r.x, r.y, r.w, r.h, 8);
                XSetForeground(dpy, gc, rgb_pixel(focused ? pal.primary : pal.outline_variant));
                stroke_rounded(dpy, back, gc, r.x, r.y, r.w, r.h, 8);
                std::string shown = val.empty() ? ph : val;
                if (focused) shown = val + "|";
                draw_text(f_body, (val.empty() && !focused) ? pal.on_surface_variant : pal.on_surface,
                          r.x + 12, r.y + 20, shown);
                buttons.push_back({r, "fld_" + std::to_string(field_id), [&, field_id]() {
                    active_field = field_id;
                }});
            };
            draw_input(Rect{c3.x + 196, c3.y + 82, cw - 216, 30}, 1, "Wine executable", s.wine_binary, "wine");
            draw_input(Rect{c3.x + 196, c3.y + 122, cw - 216, 30}, 2, "WINEPREFIX", s.wine_prefix, "(default ~/.wine)");
        }

        if (!status_banner.empty()) {
            draw_text(f_sm, pal.primary, cx, kWinH - 20, status_banner);
        }

        XCopyArea(dpy, back, win, gc, 0, 0, kWinW, kWinH, 0, 0);
        XFlush(dpy);
    };

    render();

    bool running = true;
    while (running) {
        XEvent ev;
        XNextEvent(dpy, &ev);
        if (ev.type == Expose) {
            render();
        } else if (ev.type == MotionNotify) {
            std::string nh;
            for (const auto& b : buttons) {
                if (b.rc.contains(ev.xmotion.x, ev.xmotion.y)) { nh = b.id; break; }
            }
            if (nh != hover_id) {
                hover_id = nh;
                render();
            }
        } else if (ev.type == ButtonPress) {
            if (ev.xbutton.button == 4 && active_tab == 1) {
                if (version_scroll > 0) { --version_scroll; render(); }
            } else if (ev.xbutton.button == 5 && active_tab == 1) {
                ++version_scroll;
                render();
            }
        } else if (ev.type == ButtonRelease && ev.xbutton.button == 1) {
            std::function<void()> action;
            for (const auto& b : buttons) {
                if (b.rc.contains(ev.xbutton.x, ev.xbutton.y)) {
                    action = b.on_click;
                    break;
                }
            }
            if (action) {
                action();
            } else if (active_field != 0) {
                active_field = 0;
                persist_settings("Wine settings saved.");
            }
            render();
        } else if (ev.type == KeyPress) {
            KeySym ks = 0;
            char ch[16] = {};
            int n = XLookupString(&ev.xkey, ch, sizeof(ch) - 1, &ks, nullptr);
            if (active_field == 1 || active_field == 2) {
                std::string& target = (active_field == 1) ? core.settings().wine_binary : core.settings().wine_prefix;
                if (ks == XK_Return || ks == XK_Escape) {
                    active_field = 0;
                    if (core.settings().wine_binary.empty()) core.settings().wine_binary = "wine";
                    persist_settings("Wine settings saved.");
                } else if (ks == XK_BackSpace) {
                    if (!target.empty()) target.pop_back();
                } else if (n > 0 && static_cast<unsigned char>(ch[0]) >= 0x20 && static_cast<unsigned char>(ch[0]) < 0x7f) {
                    target.append(ch, static_cast<size_t>(n));
                }
                render();
            } else if (ks == XK_Escape) {
                running = false;
            }
        } else if (ev.type == ClientMessage && static_cast<Atom>(ev.xclient.data.l[0]) == wm_delete) {
            running = false;
        }
    }

    if (f_h1) XftFontClose(dpy, f_h1);
    if (f_h2) XftFontClose(dpy, f_h2);
    if (f_body) XftFontClose(dpy, f_body);
    if (f_bold) XftFontClose(dpy, f_bold);
    if (f_sm) XftFontClose(dpy, f_sm);
    XftDrawDestroy(draw);
    XFreeGC(dpy, gc);
    XFreePixmap(dpy, back);
    XDestroyWindow(dpy, win);
    XSync(dpy, False);
    XCloseDisplay(dpy);
    return 0;
}

} // namespace mbx
