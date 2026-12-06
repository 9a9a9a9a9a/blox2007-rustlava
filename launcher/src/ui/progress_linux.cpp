#include "ui/progress_dialog.hpp"
#include "ui/common_theme.hpp"
#include "ui/app_icon_data.hpp"
#include "platform/fs.hpp"

#include <X11/Xatom.h>
#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <X11/keysym.h>
#include <X11/extensions/Xrender.h>
#include <X11/Xft/Xft.h>

#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <mutex>
#include <thread>
#include <vector>

namespace mbx {

namespace {

enum class DialogTheme { Material3, Classic2016, Classic2008 };

DialogTheme parse_theme(const std::string&) {
    return DialogTheme::Classic2008;
}

void ensure_x_threads() {
    static bool done = false;
    if (!done) {
        XInitThreads();
        done = true;
    }
}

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

void fill_rounded_rect(Display* dpy, Drawable drw, GC gc, int x, int y, int w, int h, int r) {
    if (w <= 0 || h <= 0) return;
    r = std::min(r, std::min(w / 2, h / 2));
    if (r <= 0) {
        XFillRectangle(dpy, drw, gc, x, y, static_cast<unsigned>(w), static_cast<unsigned>(h));
        return;
    }
    int d = r * 2;
    XFillRectangle(dpy, drw, gc, x + r, y, static_cast<unsigned>(w - d), static_cast<unsigned>(h));
    XFillRectangle(dpy, drw, gc, x, y + r, static_cast<unsigned>(w), static_cast<unsigned>(h - d));
    XFillArc(dpy, drw, gc, x, y, static_cast<unsigned>(d), static_cast<unsigned>(d), 90 * 64, 90 * 64);
    XFillArc(dpy, drw, gc, x + w - d, y, static_cast<unsigned>(d), static_cast<unsigned>(d), 0, 90 * 64);
    XFillArc(dpy, drw, gc, x, y + h - d, static_cast<unsigned>(d), static_cast<unsigned>(d), 180 * 64, 90 * 64);
    XFillArc(dpy, drw, gc, x + w - d, y + h - d, static_cast<unsigned>(d), static_cast<unsigned>(d), 270 * 64, 90 * 64);
}

void set_dialog_wm_icon(Display* dpy, Window win) {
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

void draw_rgba_rect_x11(Display* dpy, Drawable drw, Visual* visual, int depth, GC gc,
                        int dst_x, int dst_y, const unsigned char* rgba, int w, int h, Rgb bg) {
    auto* buf = static_cast<unsigned char*>(std::malloc(static_cast<size_t>(w * h * 4)));
    if (!buf) return;
    for (int i = 0; i < w * h; ++i) {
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
                               reinterpret_cast<char*>(buf), static_cast<unsigned>(w),
                               static_cast<unsigned>(h), 32, 0);
    if (img) {
        XPutImage(dpy, drw, gc, img, 0, 0, dst_x, dst_y, static_cast<unsigned>(w), static_cast<unsigned>(h));
        XDestroyImage(img);
    } else {
        std::free(buf);
    }
}

void draw_rgba_icon_x11(Display* dpy, Drawable drw, Visual* visual, int depth, GC gc,
                        int dst_x, int dst_y, const unsigned char* rgba, int sz, Rgb bg) {
    draw_rgba_rect_x11(dpy, drw, visual, depth, gc, dst_x, dst_y, rgba, sz, sz, bg);
}

void draw_centered_text(Display* dpy, XftDraw* draw, XftColor* col, XftFont* font,
                        int rx, int ry, int rw, int rh, const std::string& text) {
    if (!font || text.empty()) return;
    XGlyphInfo ext {};
    XftTextExtentsUtf8(dpy, font, reinterpret_cast<const FcChar8*>(text.c_str()),
                       static_cast<int>(text.size()), &ext);
    int lx = rx + (rw - ext.xOff) / 2;
    int ly = ry + (rh + font->ascent - font->descent) / 2;
    XftDrawStringUtf8(draw, col, font, lx, ly,
                      reinterpret_cast<const FcChar8*>(text.c_str()), static_cast<int>(text.size()));
}

class HeadlessProgressUi : public IProgressUi {
public:
    explicit HeadlessProgressUi(const std::string& initial_title) {
        std::fprintf(stderr, "[ROBLOX] %s\n", initial_title.c_str());
    }
    void set_title(const std::string& title) override {
        std::fprintf(stderr, "[ROBLOX] %s\n", title.c_str());
    }
    void set_subtitle(const std::string& subtitle) override {
        if (!subtitle.empty()) std::fprintf(stderr, "  %s\n", subtitle.c_str());
    }
    void set_progress(int) override {}
    void set_cancel_enabled(bool) override {}
    const std::atomic<bool>& cancel_token() const override { return cancel_; }
    void show_message(const std::string& title, const std::string& body, bool is_error) override {
        std::fprintf(stderr, "[%s] %s: %s\n", is_error ? "ERROR" : "INFO", title.c_str(), body.c_str());
    }
private:
    std::atomic<bool> cancel_{false};
};

constexpr Rgb kMikuBarClassic      {0x2e, 0xb8, 0x2e};
constexpr Rgb kMikuBarM3Light      {0x90, 0x4a, 0x44};
constexpr Rgb kMikuBarM3Dark       {0xff, 0xb4, 0xab};
constexpr Rgb kMikuTrackM3Light    {0xff, 0xda, 0xd6};
constexpr Rgb kMikuTrackM3Dark     {0x73, 0x33, 0x2e};
constexpr int kBannerCenterOffsetX     = 0;
constexpr int kBanner2016CenterOffsetX = 0;

class X11ProgressDialog : public IProgressUi {
public:
    X11ProgressDialog(const Settings& settings, const std::string& initial_title)
        : theme_(parse_theme(settings.theme)),
          palette_(get_m3_palette(settings.accent, resolve_dark_mode(settings.color_mode))),
          is_default_teal_(settings.accent.empty() || settings.accent == "teal"),
          title_(initial_title) {
        if (theme_ == DialogTheme::Classic2016) {
            width_ = 500;
            height_ = 320;
        } else if (theme_ == DialogTheme::Classic2008) {
            width_ = 362;
            height_ = 131;
        } else {
            width_ = 440;
            height_ = 364;
        }
    }

    void set_title(const std::string& title) override {
        std::lock_guard<std::mutex> lk(mu_);
        title_ = title;
    }

    void set_subtitle(const std::string& subtitle) override {
        std::lock_guard<std::mutex> lk(mu_);
        subtitle_ = subtitle;
    }

    void set_progress(int percent) override {
        std::lock_guard<std::mutex> lk(mu_);
        progress_ = std::max(-1, std::min(100, percent));
    }

    void set_cancel_enabled(bool enabled) override {
        std::lock_guard<std::mutex> lk(mu_);
        cancel_enabled_ = enabled;
    }

    const std::atomic<bool>& cancel_token() const override { return cancel_; }

    void show_message(const std::string& title, const std::string& body, bool is_error) override {
        std::lock_guard<std::mutex> lk(mu_);
        msg_title_ = title;
        msg_body_ = body;
        msg_error_ = is_error;
        has_msg_ = true;
    }

    int run(std::function<int(IProgressUi&)> worker) {
        ensure_x_threads();
        Display* dpy = XOpenDisplay(nullptr);
        if (!dpy) {
            HeadlessProgressUi headless(title_);
            return worker(headless);
        }

        int screen = DefaultScreen(dpy);
        Window root = RootWindow(dpy, screen);
        Visual* visual = DefaultVisual(dpy, screen);
        Colormap cmap = DefaultColormap(dpy, screen);
        int depth = DefaultDepth(dpy, screen);

        int sw = DisplayWidth(dpy, screen);
        int sh = DisplayHeight(dpy, screen);
        int px = std::max(0, (sw - width_) / 2);
        int py = std::max(0, (sh - height_) / 2);

        Rgb bg_init = (theme_ == DialogTheme::Classic2016)
            ? Rgb{0xff, 0xff, 0xff}
            : (theme_ == DialogTheme::Classic2008 ? Rgb{0xf0, 0xf0, 0xf0} : palette_.surface);

        XSetWindowAttributes swa {};
        swa.background_pixel = rgb_pixel(bg_init);
        swa.border_pixel = rgb_pixel(palette_.outline_variant);
        swa.event_mask = ExposureMask | ButtonPressMask | ButtonReleaseMask |
                         PointerMotionMask | KeyPressMask | StructureNotifyMask;

        Window win = XCreateWindow(dpy, root, px, py, static_cast<unsigned>(width_), static_cast<unsigned>(height_), 1,
                                   depth, InputOutput, visual,
                                   CWBackPixel | CWBorderPixel | CWEventMask, &swa);

        const char* wtitle = (theme_ == DialogTheme::Classic2008) ? "ROBLOX" : "ROBLOX Launcher";
        XStoreName(dpy, win, wtitle);
        set_dialog_wm_icon(dpy, win);
        XSizeHints hints {};
        hints.flags = PMinSize | PMaxSize | PPosition;
        hints.min_width = hints.max_width = width_;
        hints.min_height = hints.max_height = height_;
        hints.x = px;
        hints.y = py;
        XSetWMNormalHints(dpy, win, &hints);

        Atom wm_delete = XInternAtom(dpy, "WM_DELETE_WINDOW", False);
        XSetWMProtocols(dpy, win, &wm_delete, 1);

        Atom wm_type = XInternAtom(dpy, "_NET_WM_WINDOW_TYPE", False);
        Atom wm_dialog = XInternAtom(dpy, "_NET_WM_WINDOW_TYPE_DIALOG", False);
        XChangeProperty(dpy, win, wm_type, XA_ATOM, 32, PropModeReplace,
                        reinterpret_cast<unsigned char*>(&wm_dialog), 1);

        XMapRaised(dpy, win);
        XMoveWindow(dpy, win, px, py);

        Pixmap back = XCreatePixmap(dpy, win, static_cast<unsigned>(width_), static_cast<unsigned>(height_), static_cast<unsigned>(depth));
        GC gc = XCreateGC(dpy, back, 0, nullptr);
        XftDraw* xft_draw = XftDrawCreate(dpy, back, visual, cmap);

        XftFont* title_font = XftFontOpenName(dpy, screen, theme_ == DialogTheme::Material3
                                              ? "sans-serif:bold:pixelsize=17"
                                              : (theme_ == DialogTheme::Classic2016 ? "sans-serif:pixelsize=14" : "sans-serif:pixelsize=12"));
        XftFont* sub_font   = XftFontOpenName(dpy, screen, theme_ == DialogTheme::Material3
                                              ? "sans-serif:pixelsize=13" : "sans-serif:pixelsize=12");
        XftFont* btn_font   = XftFontOpenName(dpy, screen, theme_ == DialogTheme::Material3
                                              ? "sans-serif:bold:pixelsize=13" : "sans-serif:pixelsize=13");

        XftColor col_text {}, col_sub {}, col_btn_text {}, col_dark {};
        XRenderColor xr_text = rgb_xrender(theme_ == DialogTheme::Material3 ? palette_.on_surface : Rgb{0x19, 0x19, 0x19});
        XRenderColor xr_sub  = rgb_xrender(theme_ == DialogTheme::Material3 ? palette_.on_surface_variant : Rgb{0x66, 0x66, 0x66});
        XRenderColor xr_btn  = rgb_xrender(theme_ == DialogTheme::Material3 ? palette_.on_secondary_container : Rgb{0x19, 0x19, 0x19});
        XRenderColor xr_dark = rgb_xrender(Rgb{0x00, 0x00, 0x00});
        XftColorAllocValue(dpy, visual, cmap, &xr_text, &col_text);
        XftColorAllocValue(dpy, visual, cmap, &xr_sub, &col_sub);
        XftColorAllocValue(dpy, visual, cmap, &xr_btn, &col_btn_text);
        XftColorAllocValue(dpy, visual, cmap, &xr_dark, &col_dark);

        std::atomic<int> exit_code{0};
        std::atomic<bool> done{false};
        std::thread t([&]() {
            int rc = worker(*this);
            exit_code.store(rc);
            done.store(true);
        });

        float anim_phase = 0.0f;
        bool btn_hover = false;
        bool btn_down = false;

        int bx, by, bw, bh;
        if (theme_ == DialogTheme::Classic2016) {
            bw = 130; bh = 44; bx = (width_ - bw) / 2; by = 265;
        } else if (theme_ == DialogTheme::Classic2008) {
            bw = 75; bh = 23; bx = 271; by = 94;
        } else {
            bw = 114; bh = 40; bx = width_ - 142; by = height_ - 64;
        }

        auto in_cancel = [&](int x, int y) {
            return x >= bx && x <= bx + bw && y >= by && y <= by + bh;
        };

        auto render = [&]() {
            std::string title, subtitle;
            int prog;
            bool cancel_enabled;
            {
                std::lock_guard<std::mutex> lk(mu_);
                title = title_;
                subtitle = subtitle_;
                prog = progress_;
                cancel_enabled = cancel_enabled_;
            }

            if (theme_ == DialogTheme::Classic2016) {
                XSetForeground(dpy, gc, rgb_pixel(Rgb{0xff, 0xff, 0xff}));
                XFillRectangle(dpy, back, gc, 0, 0, static_cast<unsigned>(width_), static_cast<unsigned>(height_));
                XSetForeground(dpy, gc, rgb_pixel(Rgb{0xb8, 0xb8, 0xb8}));
                XDrawRectangle(dpy, back, gc, 0, 0, static_cast<unsigned>(width_ - 1), static_cast<unsigned>(height_ - 1));

                draw_rgba_rect_x11(dpy, back, visual, depth, gc, (width_ - kAppBanner2016Width) / 2 + kBanner2016CenterOffsetX, 32,
                                   kAppBanner2016Rgba, kAppBanner2016Width, kAppBanner2016Height, Rgb{0xff, 0xff, 0xff});
                draw_centered_text(dpy, xft_draw, &col_text, title_font, 10, 196, width_ - 20, 22, title);
                if (!subtitle.empty()) {
                    draw_centered_text(dpy, xft_draw, &col_sub, sub_font, 10, 219, width_ - 20, 18, subtitle);
                }

                int tx = 24, ty = 242, tw = 452, th = 20;
                XSetForeground(dpy, gc, rgb_pixel(Rgb{0xe8, 0xe8, 0xe8}));
                XFillRectangle(dpy, back, gc, tx, ty, static_cast<unsigned>(tw), static_cast<unsigned>(th));
                XSetForeground(dpy, gc, rgb_pixel(kMikuBarClassic));
                if (prog < 0) {
                    float p = std::fmod(anim_phase, 1.0f);
                    int seg_w = 120;
                    int sx = tx - seg_w + static_cast<int>((tw + seg_w) * p);
                    int cl = std::max(tx + 1, sx);
                    int cr = std::min(tx + tw - 1, sx + seg_w);
                    if (cr > cl) XFillRectangle(dpy, back, gc, cl, ty + 1, static_cast<unsigned>(cr - cl), static_cast<unsigned>(th - 2));
                } else if (prog > 0) {
                    int fw = ((tw - 2) * prog) / 100;
                    if (fw > 0) XFillRectangle(dpy, back, gc, tx + 1, ty + 1, static_cast<unsigned>(fw), static_cast<unsigned>(th - 2));
                }
                XSetForeground(dpy, gc, rgb_pixel(Rgb{0xb8, 0xb8, 0xb8}));
                XDrawRectangle(dpy, back, gc, tx, ty, static_cast<unsigned>(tw), static_cast<unsigned>(th));

                if (cancel_enabled) {
                    Rgb bbg = btn_down ? Rgb{0xe0, 0xe0, 0xe0} : (btn_hover ? Rgb{0xf2, 0xf2, 0xf2} : Rgb{0xff, 0xff, 0xff});
                    XSetForeground(dpy, gc, rgb_pixel(bbg));
                    XFillRectangle(dpy, back, gc, bx, by, static_cast<unsigned>(bw), static_cast<unsigned>(bh));
                    XSetForeground(dpy, gc, rgb_pixel(Rgb{0xb8, 0xb8, 0xb8}));
                    XDrawRectangle(dpy, back, gc, bx, by, static_cast<unsigned>(bw - 1), static_cast<unsigned>(bh - 1));
                    draw_centered_text(dpy, xft_draw, &col_btn_text, btn_font, bx, by, bw, bh,
                                       cancel_.load() ? "Cancelling..." : "Cancel");
                }
            } else if (theme_ == DialogTheme::Classic2008) {
                XSetForeground(dpy, gc, rgb_pixel(Rgb{0xf0, 0xf0, 0xf0}));
                XFillRectangle(dpy, back, gc, 0, 0, static_cast<unsigned>(width_), static_cast<unsigned>(height_));
                draw_rgba_icon_x11(dpy, back, visual, depth, gc, 16, 16,
                                   kAppIcon32Rgba, kAppIcon32Size, Rgb{0xf0, 0xf0, 0xf0});

                if (title_font) {
                    XftDrawStringUtf8(xft_draw, &col_dark, title_font, 60, 29,
                                      reinterpret_cast<const FcChar8*>(title.c_str()), static_cast<int>(title.size()));
                }
                if (sub_font && !subtitle.empty()) {
                    XftDrawStringUtf8(xft_draw, &col_sub, sub_font, 60, 46,
                                      reinterpret_cast<const FcChar8*>(subtitle.c_str()), static_cast<int>(subtitle.size()));
                }

                int tx = 60, ty = 54, tw = 286, th = 20;
                XSetForeground(dpy, gc, rgb_pixel(Rgb{0xe6, 0xe6, 0xe6}));
                XFillRectangle(dpy, back, gc, tx, ty, static_cast<unsigned>(tw), static_cast<unsigned>(th));
                XSetForeground(dpy, gc, rgb_pixel(kMikuBarClassic));
                if (prog < 0) {
                    float p = std::fmod(anim_phase, 1.0f);
                    int seg_w = 80;
                    int sx = tx - seg_w + static_cast<int>((tw + seg_w) * p);
                    int cl = std::max(tx + 1, sx);
                    int cr = std::min(tx + tw - 1, sx + seg_w);
                    if (cr > cl) XFillRectangle(dpy, back, gc, cl, ty + 1, static_cast<unsigned>(cr - cl), static_cast<unsigned>(th - 2));
                } else if (prog > 0) {
                    int fw = ((tw - 2) * prog) / 100;
                    if (fw > 0) XFillRectangle(dpy, back, gc, tx + 1, ty + 1, static_cast<unsigned>(fw), static_cast<unsigned>(th - 2));
                }
                XSetForeground(dpy, gc, rgb_pixel(Rgb{0xbc, 0xbc, 0xbc}));
                XDrawRectangle(dpy, back, gc, tx, ty, static_cast<unsigned>(tw), static_cast<unsigned>(th));

                if (cancel_enabled) {
                    Rgb bbg = btn_down ? Rgb{0xcc, 0xe4, 0xf7} : (btn_hover ? Rgb{0xe5, 0xf1, 0xfb} : Rgb{0xe1, 0xe1, 0xe1});
                    Rgb bdr = (btn_hover || btn_down) ? Rgb{0x00, 0x78, 0xd7} : Rgb{0xad, 0xad, 0xad};
                    XSetForeground(dpy, gc, rgb_pixel(bbg));
                    XFillRectangle(dpy, back, gc, bx, by, static_cast<unsigned>(bw), static_cast<unsigned>(bh));
                    XSetForeground(dpy, gc, rgb_pixel(bdr));
                    XDrawRectangle(dpy, back, gc, bx, by, static_cast<unsigned>(bw - 1), static_cast<unsigned>(bh - 1));
                    draw_centered_text(dpy, xft_draw, &col_dark, sub_font, bx, by, bw, bh, "Cancel");
                }
            } else {
                // Material 3 Expressive (default)
                XSetForeground(dpy, gc, rgb_pixel(palette_.surface));
                XFillRectangle(dpy, back, gc, 0, 0, static_cast<unsigned>(width_), static_cast<unsigned>(height_));

                // Full-body Miku optically centered directly on the clean M3 surface
                draw_rgba_rect_x11(dpy, back, visual, depth, gc,
                                   (width_ - kAppBannerWidth) / 2 + kBannerCenterOffsetX,
                                   22,
                                   kAppBannerRgba, kAppBannerWidth, kAppBannerHeight,
                                   palette_.surface);

                draw_centered_text(dpy, xft_draw, &col_text, title_font, 24, 192, width_ - 48, 24, title);
                if (!subtitle.empty()) {
                    draw_centered_text(dpy, xft_draw, &col_sub, sub_font, 24, 218, width_ - 48, 20, subtitle);
                }

                // M3 Expressive 12px pill progress indicator with 4px gap & end stop dot
                Rgb bar_fill = is_default_teal_
                    ? (palette_.is_dark ? kMikuBarM3Dark : kMikuBarM3Light)
                    : palette_.primary;
                Rgb bar_track = is_default_teal_
                    ? (palette_.is_dark ? kMikuTrackM3Dark : kMikuTrackM3Light)
                    : palette_.primary_container;

                int tx = 28, ty = 254, tw = width_ - 56, th = 12;
                constexpr int gap = 4;
                auto draw_stop_dot = [&]() {
                    XSetForeground(dpy, gc, rgb_pixel(bar_fill));
                    XFillArc(dpy, back, gc, tx + tw - 8, ty + 4, 4, 4, 0, 360 * 64);
                };

                if (prog < 0) {
                    float p = std::fmod(anim_phase, 1.0f);
                    int seg_w = static_cast<int>(tw * 0.34f);
                    int seg_x = tx - seg_w + static_cast<int>((tw + seg_w) * p);
                    int cl = std::max(tx, seg_x);
                    int cr = std::min(tx + tw, seg_x + seg_w);
                    XSetForeground(dpy, gc, rgb_pixel(bar_track));
                    if (cl - gap > tx + 2) fill_rounded_rect(dpy, back, gc, tx, ty, (cl - gap) - tx, th, 6);
                    if (cr + gap < tx + tw - 2) fill_rounded_rect(dpy, back, gc, cr + gap, ty, (tx + tw) - (cr + gap), th, 6);
                    XSetForeground(dpy, gc, rgb_pixel(bar_fill));
                    if (cr > cl + 2) fill_rounded_rect(dpy, back, gc, cl, ty, cr - cl, th, 6);
                } else if (prog == 0) {
                    XSetForeground(dpy, gc, rgb_pixel(bar_track));
                    fill_rounded_rect(dpy, back, gc, tx, ty, tw, th, 6);
                    draw_stop_dot();
                } else if (prog >= 100) {
                    XSetForeground(dpy, gc, rgb_pixel(bar_fill));
                    fill_rounded_rect(dpy, back, gc, tx, ty, tw, th, 6);
                } else {
                    int fw = std::max(th, (tw * prog) / 100);
                    XSetForeground(dpy, gc, rgb_pixel(bar_fill));
                    fill_rounded_rect(dpy, back, gc, tx, ty, fw, th, 6);
                    int rx = tx + fw + gap;
                    int rw = (tx + tw) - rx;
                    if (rw >= 2) {
                        XSetForeground(dpy, gc, rgb_pixel(bar_track));
                        fill_rounded_rect(dpy, back, gc, rx, ty, rw, th, 6);
                        if (rw >= 10) draw_stop_dot();
                    }
                }

                // Tonal progress chip on the left, pill Cancel button on the right
                std::string foot = (prog >= 0) ? (std::to_string(prog) + "%") : "Working...";
                int chip_x = 28, chip_y = height_ - 60, chip_w = (prog >= 0) ? 68 : 96, chip_h = 32;
                XSetForeground(dpy, gc, rgb_pixel(palette_.surface_container));
                fill_rounded_rect(dpy, back, gc, chip_x, chip_y, chip_w, chip_h, 16);
                draw_centered_text(dpy, xft_draw, &col_sub, sub_font, chip_x, chip_y, chip_w, chip_h, foot);

                if (cancel_enabled) {
                    Rgb bg = btn_down ? palette_.primary_container : palette_.secondary_container;
                    if (!btn_down && btn_hover) {
                        int d = palette_.is_dark ? 14 : -10;
                        bg = Rgb{
                            static_cast<uint8_t>(std::clamp(static_cast<int>(bg.r) + d, 0, 255)),
                            static_cast<uint8_t>(std::clamp(static_cast<int>(bg.g) + d, 0, 255)),
                            static_cast<uint8_t>(std::clamp(static_cast<int>(bg.b) + d, 0, 255))
                        };
                    }
                    XSetForeground(dpy, gc, rgb_pixel(bg));
                    fill_rounded_rect(dpy, back, gc, bx, by, bw, bh, 20);
                    draw_centered_text(dpy, xft_draw, &col_btn_text, btn_font, bx, by, bw, bh,
                                       cancel_.load() ? "Cancelling..." : "Cancel");
                }
            }

            XCopyArea(dpy, back, win, gc, 0, 0, static_cast<unsigned>(width_), static_cast<unsigned>(height_), 0, 0);
            XFlush(dpy);
        };

        render();

        while (!done.load()) {
            while (XPending(dpy) > 0) {
                XEvent ev;
                XNextEvent(dpy, &ev);
                if (ev.type == Expose) {
                    render();
                } else if (ev.type == MotionNotify) {
                    bool ov = in_cancel(ev.xmotion.x, ev.xmotion.y);
                    if (ov != btn_hover) {
                        btn_hover = ov;
                        render();
                    }
                } else if (ev.type == ButtonPress && ev.xbutton.button == 1) {
                    if (in_cancel(ev.xbutton.x, ev.xbutton.y)) {
                        btn_down = true;
                        render();
                    }
                } else if (ev.type == ButtonRelease && ev.xbutton.button == 1) {
                    if (btn_down) {
                        btn_down = false;
                        if (in_cancel(ev.xbutton.x, ev.xbutton.y)) {
                            cancel_.store(true);
                        }
                        render();
                    }
                } else if (ev.type == KeyPress) {
                    KeySym ks = XLookupKeysym(&ev.xkey, 0);
                    if (ks == XK_Escape) {
                        cancel_.store(true);
                        render();
                    }
                } else if (ev.type == ClientMessage &&
                           static_cast<Atom>(ev.xclient.data.l[0]) == wm_delete) {
                    cancel_.store(true);
                    render();
                }
            }

            anim_phase += 0.02f;
            render();
            std::this_thread::sleep_for(std::chrono::milliseconds(25));
        }

        if (t.joinable()) t.join();

        XftColorFree(dpy, visual, cmap, &col_text);
        XftColorFree(dpy, visual, cmap, &col_sub);
        XftColorFree(dpy, visual, cmap, &col_btn_text);
        XftColorFree(dpy, visual, cmap, &col_dark);
        if (title_font) XftFontClose(dpy, title_font);
        if (sub_font) XftFontClose(dpy, sub_font);
        if (btn_font) XftFontClose(dpy, btn_font);
        XftDrawDestroy(xft_draw);
        XFreeGC(dpy, gc);
        XFreePixmap(dpy, back);
        XDestroyWindow(dpy, win);
        XSync(dpy, False);
        XCloseDisplay(dpy);

        if (has_msg_) {
            show_standalone_message(msg_title_, msg_body_, msg_error_);
        }
        return exit_code.load();
    }

private:
    DialogTheme theme_;
    int width_ = 440;
    int height_ = 364;
    M3Palette palette_;
    bool is_default_teal_ = true;
    std::mutex mu_;
    std::string title_;
    std::string subtitle_;
    int progress_ = -1;
    bool cancel_enabled_ = true;
    std::atomic<bool> cancel_{false};

    bool has_msg_ = false;
    std::string msg_title_;
    std::string msg_body_;
    bool msg_error_ = false;
};

} // namespace

int run_with_progress_dialog(const Settings& settings,
                             const std::string& initial_title,
                             std::function<int(IProgressUi&)> worker) {
    X11ProgressDialog dlg(settings, initial_title);
    return dlg.run(std::move(worker));
}

void show_standalone_message(const std::string& title, const std::string& body, bool is_error) {
    std::fprintf(stderr, "[%s] %s: %s\n", is_error ? "ERROR" : "INFO", title.c_str(), body.c_str());

    ensure_x_threads();
    Display* dpy = XOpenDisplay(nullptr);
    if (!dpy) return;

    M3Palette pal = get_m3_palette("teal", resolve_dark_mode("system"));
    int screen = DefaultScreen(dpy);
    Window root = RootWindow(dpy, screen);
    Visual* visual = DefaultVisual(dpy, screen);
    Colormap cmap = DefaultColormap(dpy, screen);
    int depth = DefaultDepth(dpy, screen);

    XftFont* tf = XftFontOpenName(dpy, screen, "sans-serif:bold:pixelsize=15");
    XftFont* bf = XftFontOpenName(dpy, screen, "sans-serif:pixelsize=13");

    const int w = 464;
    const int pad_x = 24;
    const int max_text_w = w - pad_x * 2;
    const int line_h = 20;

    std::vector<std::string> lines;
    auto measure_px = [&](const std::string& s) -> int {
        if (!bf || s.empty()) return 0;
        XGlyphInfo ext {};
        XftTextExtentsUtf8(dpy, bf, reinterpret_cast<const FcChar8*>(s.c_str()), static_cast<int>(s.size()), &ext);
        return ext.xOff;
    };

    size_t p_start = 0;
    while (p_start <= body.size()) {
        size_t nl = body.find('\n', p_start);
        std::string para = (nl == std::string::npos) ? body.substr(p_start) : body.substr(p_start, nl - p_start);
        if (!para.empty() && para.back() == '\r') para.pop_back();
        if (para.empty()) {
            lines.emplace_back("");
        } else {
            std::string cur;
            size_t pos = 0;
            while (pos < para.size()) {
                while (pos < para.size() && para[pos] == ' ') ++pos;
                if (pos >= para.size()) break;
                size_t sp = para.find(' ', pos);
                std::string word = (sp == std::string::npos) ? para.substr(pos) : para.substr(pos, sp - pos);
                std::string cand = cur.empty() ? word : (cur + " " + word);
                if (!cur.empty() && measure_px(cand) > max_text_w) {
                    lines.push_back(cur);
                    cur = word;
                } else {
                    cur = cand;
                }
                if (sp == std::string::npos) break;
                pos = sp + 1;
            }
            if (!cur.empty()) lines.push_back(cur);
        }
        if (nl == std::string::npos) break;
        p_start = nl + 1;
    }

    int h = std::max(176, std::min(520, 74 + static_cast<int>(lines.size()) * line_h + 64));
    int px = std::max(0, (DisplayWidth(dpy, screen) - w) / 2);
    int py = std::max(0, (DisplayHeight(dpy, screen) - h) / 2);

    XSetWindowAttributes swa {};
    swa.background_pixel = rgb_pixel(pal.surface_container);
    swa.border_pixel = rgb_pixel(pal.outline_variant);
    swa.event_mask = ExposureMask | ButtonPressMask | ButtonReleaseMask | KeyPressMask;

    Window win = XCreateWindow(dpy, root, px, py, static_cast<unsigned>(w), static_cast<unsigned>(h),
                               1, depth, InputOutput, visual,
                               CWBackPixel | CWBorderPixel | CWEventMask, &swa);
    XStoreName(dpy, win, title.c_str());
    XSizeHints hints {};
    hints.flags = PMinSize | PMaxSize | PPosition;
    hints.min_width = hints.max_width = w;
    hints.min_height = hints.max_height = h;
    hints.x = px;
    hints.y = py;
    XSetWMNormalHints(dpy, win, &hints);

    Atom wm_delete = XInternAtom(dpy, "WM_DELETE_WINDOW", False);
    XSetWMProtocols(dpy, win, &wm_delete, 1);

    Atom wm_type = XInternAtom(dpy, "_NET_WM_WINDOW_TYPE", False);
    Atom wm_dialog = XInternAtom(dpy, "_NET_WM_WINDOW_TYPE_DIALOG", False);
    XChangeProperty(dpy, win, wm_type, XA_ATOM, 32, PropModeReplace,
                    reinterpret_cast<unsigned char*>(&wm_dialog), 1);

    XMapRaised(dpy, win);
    XMoveWindow(dpy, win, px, py);

    Pixmap back = XCreatePixmap(dpy, win, static_cast<unsigned>(w), static_cast<unsigned>(h), static_cast<unsigned>(depth));
    GC gc = XCreateGC(dpy, back, 0, nullptr);
    XftDraw* draw = XftDrawCreate(dpy, back, visual, cmap);

    XftColor ct {}, cb {}, cok {};
    XRenderColor xrt = rgb_xrender(is_error ? pal.error : pal.on_surface);
    XRenderColor xrb = rgb_xrender(pal.on_surface_variant);
    XRenderColor xok = rgb_xrender(pal.on_primary);
    XftColorAllocValue(dpy, visual, cmap, &xrt, &ct);
    XftColorAllocValue(dpy, visual, cmap, &xrb, &cb);
    XftColorAllocValue(dpy, visual, cmap, &xok, &cok);

    const int bx = w - 108, by = h - 52, bw = 84, bh = 34;

    auto paint_msg = [&]() {
        XSetForeground(dpy, gc, rgb_pixel(pal.surface_container));
        XFillRectangle(dpy, back, gc, 0, 0, static_cast<unsigned>(w), static_cast<unsigned>(h));
        if (tf) {
            XftDrawStringUtf8(draw, &ct, tf, pad_x, 38,
                              reinterpret_cast<const FcChar8*>(title.c_str()), static_cast<int>(title.size()));
        }
        if (bf) {
            int y = 68;
            for (const auto& line : lines) {
                if (y > h - 62) break;
                if (!line.empty()) {
                    XftDrawStringUtf8(draw, &cb, bf, pad_x, y,
                                      reinterpret_cast<const FcChar8*>(line.c_str()), static_cast<int>(line.size()));
                }
                y += line_h;
            }
        }
        XSetForeground(dpy, gc, rgb_pixel(pal.primary));
        fill_rounded_rect(dpy, back, gc, bx, by, bw, bh, 17);
        draw_centered_text(dpy, draw, &cok, bf, bx, by, bw, bh, "OK");
        XCopyArea(dpy, back, win, gc, 0, 0, static_cast<unsigned>(w), static_cast<unsigned>(h), 0, 0);
        XFlush(dpy);
    };

    paint_msg();

    bool open = true;
    while (open) {
        XEvent ev;
        XNextEvent(dpy, &ev);
        if (ev.type == Expose) {
            paint_msg();
        } else if (ev.type == ButtonRelease && ev.xbutton.button == 1) {
            if (ev.xbutton.x >= bx && ev.xbutton.x <= bx + bw &&
                ev.xbutton.y >= by && ev.xbutton.y <= by + bh) {
                open = false;
            }
        } else if (ev.type == KeyPress) {
            KeySym ks = XLookupKeysym(&ev.xkey, 0);
            if (ks == XK_Return || ks == XK_Escape || ks == XK_space) open = false;
        } else if (ev.type == ClientMessage && static_cast<Atom>(ev.xclient.data.l[0]) == wm_delete) {
            open = false;
        }
    }

    XftColorFree(dpy, visual, cmap, &ct);
    XftColorFree(dpy, visual, cmap, &cb);
    XftColorFree(dpy, visual, cmap, &cok);
    if (tf) XftFontClose(dpy, tf);
    if (bf) XftFontClose(dpy, bf);
    XftDrawDestroy(draw);
    XFreeGC(dpy, gc);
    XFreePixmap(dpy, back);
    XDestroyWindow(dpy, win);
    XSync(dpy, False);
    XCloseDisplay(dpy);
}

} // namespace mbx
