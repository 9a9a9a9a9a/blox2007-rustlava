#include "ui/progress_dialog.hpp"
#include "ui/common_theme.hpp"
#include "ui/app_icon_data.hpp"
#include "platform/fs.hpp"

#include <windows.h>
#include <gdiplus.h>

#include <algorithm>
#include <cmath>
#include <mutex>
#include <thread>
#include <vector>

namespace mbx {

namespace {

constexpr UINT WM_APP_UPDATE = WM_APP + 1;
constexpr UINT WM_APP_DONE   = WM_APP + 2;
constexpr UINT_PTR kAnimTimerId = 1;

enum class DialogTheme { Material3, Classic2016, Classic2008 };

DialogTheme parse_theme(const std::string&) {
    return DialogTheme::Classic2008;
}

inline Gdiplus::Color gcol(Rgb c, BYTE a = 255) {
    return Gdiplus::Color(a, c.r, c.g, c.b);
}

void add_rounded_rect(Gdiplus::GraphicsPath& path, float x, float y, float w, float h, float r) {
    float d = r * 2.0f;
    if (d > w) d = w;
    if (d > h) d = h;
    path.AddArc(x, y, d, d, 180.0f, 90.0f);
    path.AddArc(x + w - d, y, d, d, 270.0f, 90.0f);
    path.AddArc(x + w - d, y + h - d, d, d, 0.0f, 90.0f);
    path.AddArc(x, y + h - d, d, d, 90.0f, 90.0f);
    path.CloseFigure();
}

void draw_rgba_image(Gdiplus::Graphics& g, float x, float y, float dst_w, float dst_h,
                     const unsigned char* rgba, int src_w, int src_h) {
    std::vector<BYTE> bgra(static_cast<size_t>(src_w * src_h * 4));
    for (int i = 0; i < src_w * src_h; ++i) {
        bgra[i * 4 + 0] = rgba[i * 4 + 2];
        bgra[i * 4 + 1] = rgba[i * 4 + 1];
        bgra[i * 4 + 2] = rgba[i * 4 + 0];
        bgra[i * 4 + 3] = rgba[i * 4 + 3];
    }
    Gdiplus::Bitmap bmp(src_w, src_h, src_w * 4, PixelFormat32bppARGB, bgra.data());
    auto old_mode = g.GetInterpolationMode();
    g.SetInterpolationMode(Gdiplus::InterpolationModeHighQualityBicubic);
    g.DrawImage(&bmp, Gdiplus::RectF(x, y, dst_w, dst_h));
    g.SetInterpolationMode(old_mode);
}

void draw_emblem(Gdiplus::Graphics& g, float x, float y, float size, Rgb, Rgb, float) {
    draw_rgba_image(g, x, y, size, size, kAppIcon64Rgba, kAppIcon64Size, kAppIcon64Size);
}

constexpr Rgb kMikuBarClassic      {0x2e, 0xb8, 0x2e};
constexpr Rgb kMikuBarM3Light      {0x90, 0x4a, 0x44};
constexpr Rgb kMikuBarM3Dark       {0xff, 0xb4, 0xab};
constexpr Rgb kMikuTrackM3Light    {0xff, 0xda, 0xd6};
constexpr Rgb kMikuTrackM3Dark     {0x73, 0x33, 0x2e};
constexpr float kBannerCenterOffsetX     = 0.0f;
constexpr float kBanner2016CenterOffsetX = 0.0f;

class WinProgressDialog : public IProgressUi {
public:
    WinProgressDialog(const Settings& settings, const std::string& initial_title)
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
        {
            std::lock_guard<std::mutex> lk(mu_);
            title_ = title;
        }
        post_update();
    }

    void set_subtitle(const std::string& subtitle) override {
        {
            std::lock_guard<std::mutex> lk(mu_);
            subtitle_ = subtitle;
        }
        post_update();
    }

    void set_progress(int percent) override {
        {
            std::lock_guard<std::mutex> lk(mu_);
            progress_ = std::max(-1, std::min(100, percent));
        }
        post_update();
    }

    void set_cancel_enabled(bool enabled) override {
        {
            std::lock_guard<std::mutex> lk(mu_);
            cancel_enabled_ = enabled;
        }
        post_update();
    }

    const std::atomic<bool>& cancel_token() const override { return cancel_; }

    void show_message(const std::string& title, const std::string& body, bool is_error) override {
        std::lock_guard<std::mutex> lk(mu_);
        pending_msg_title_ = title;
        pending_msg_body_ = body;
        pending_msg_error_ = is_error;
        has_pending_msg_ = true;
    }

    int run(std::function<int(IProgressUi&)> worker) {
        Gdiplus::GdiplusStartupInput gsi;
        ULONG_PTR gdiplus_token = 0;
        Gdiplus::GdiplusStartup(&gdiplus_token, &gsi, nullptr);

        HINSTANCE hInst = GetModuleHandleW(nullptr);
        const wchar_t* cls_name = L"Blox2007ProgressWnd";
        WNDCLASSEXW wc {};
        wc.cbSize = sizeof(wc);
        wc.lpfnWndProc = &WinProgressDialog::wnd_proc;
        wc.hInstance = hInst;
        wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
        wc.hIcon = LoadIconW(hInst, MAKEINTRESOURCEW(1));
        wc.lpszClassName = cls_name;
        wc.style = CS_HREDRAW | CS_VREDRAW;
        RegisterClassExW(&wc);

        DWORD style = (theme_ == DialogTheme::Classic2008)
            ? (WS_CAPTION | WS_SYSMENU | WS_VISIBLE)
            : (WS_POPUP | WS_VISIBLE);
        RECT wr{0, 0, width_, height_};
        AdjustWindowRectEx(&wr, style, FALSE, WS_EX_APPWINDOW);
        int win_w = wr.right - wr.left;
        int win_h = wr.bottom - wr.top;

        int sx = GetSystemMetrics(SM_CXSCREEN);
        int sy = GetSystemMetrics(SM_CYSCREEN);
        int px = (sx - win_w) / 2;
        int py = (sy - win_h) / 2;

        const wchar_t* wnd_title = (theme_ == DialogTheme::Classic2008) ? L"ROBLOX" : L"ROBLOX Launcher";
        hwnd_ = CreateWindowExW(
            WS_EX_APPWINDOW,
            cls_name,
            wnd_title,
            style,
            px, py, win_w, win_h,
            nullptr, nullptr, hInst, this);

        if (hwnd_) {
            if (theme_ == DialogTheme::Material3) {
                HRGN rgn = CreateRoundRectRgn(0, 0, win_w + 1, win_h + 1, 56, 56);
                SetWindowRgn(hwnd_, rgn, TRUE);
            }
            ShowWindow(hwnd_, SW_SHOWNORMAL);
            UpdateWindow(hwnd_);
            SetTimer(hwnd_, kAnimTimerId, 20, nullptr);
        }

        std::atomic<int> exit_code{0};
        std::thread t([&]() {
            int rc = worker(*this);
            exit_code.store(rc);
            done_.store(true);
            if (hwnd_) PostMessageW(hwnd_, WM_APP_DONE, 0, 0);
        });

        MSG msg {};
        while (hwnd_ && GetMessageW(&msg, nullptr, 0, 0) > 0) {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        if (t.joinable()) t.join();

        if (has_pending_msg_) {
            MessageBoxW(nullptr,
                        utf8_to_wide(pending_msg_body_).c_str(),
                        utf8_to_wide(pending_msg_title_).c_str(),
                        MB_OK | (pending_msg_error_ ? MB_ICONERROR : MB_ICONINFORMATION));
        }

        Gdiplus::GdiplusShutdown(gdiplus_token);
        return exit_code.load();
    }

private:
    void post_update() {
        if (hwnd_) PostMessageW(hwnd_, WM_APP_UPDATE, 0, 0);
    }

    RECT cancel_rect() const {
        if (theme_ == DialogTheme::Classic2016) {
            return RECT{(width_ - 130) / 2, 265, (width_ - 130) / 2 + 130, 265 + 44};
        }
        if (theme_ == DialogTheme::Classic2008) {
            return RECT{271, 94, 271 + 75, 94 + 23};
        }
        return RECT{width_ - 142, height_ - 64, width_ - 28, height_ - 24};
    }

    void paint_material3(Gdiplus::Graphics& g, const std::string& title, const std::string& subtitle,
                         int prog, bool cancel_enabled) {
        Gdiplus::SolidBrush bg_brush(gcol(palette_.surface));
        g.FillRectangle(&bg_brush, 0, 0, width_, height_);

        Gdiplus::GraphicsPath border_path;
        add_rounded_rect(border_path, 0.5f, 0.5f, width_ - 1.5f, height_ - 1.5f, 28.0f);
        Gdiplus::Pen border_pen(gcol(palette_.outline_variant), 1.0f);
        g.DrawPath(&border_pen, &border_path);

        // Full-body Miku optically centered directly on the clean M3 surface
        draw_rgba_image(g, (width_ - static_cast<float>(kAppBannerWidth)) * 0.5f + kBannerCenterOffsetX,
                        22.0f,
                        static_cast<float>(kAppBannerWidth), static_cast<float>(kAppBannerHeight),
                        kAppBannerRgba, kAppBannerWidth, kAppBannerHeight);

        Gdiplus::FontFamily ff(L"Segoe UI");
        Gdiplus::Font title_font(&ff, 17.0f, Gdiplus::FontStyleBold, Gdiplus::UnitPixel);
        Gdiplus::Font sub_font(&ff, 13.0f, Gdiplus::FontStyleRegular, Gdiplus::UnitPixel);
        Gdiplus::Font badge_font(&ff, 12.5f, Gdiplus::FontStyleBold, Gdiplus::UnitPixel);
        Gdiplus::Font btn_font(&ff, 13.5f, Gdiplus::FontStyleBold, Gdiplus::UnitPixel);

        Gdiplus::SolidBrush text_brush(gcol(palette_.on_surface));
        Gdiplus::SolidBrush sub_brush(gcol(palette_.on_surface_variant));
        Gdiplus::StringFormat csf;
        csf.SetAlignment(Gdiplus::StringAlignmentCenter);
        csf.SetTrimming(Gdiplus::StringTrimmingEllipsisCharacter);
        csf.SetFormatFlags(Gdiplus::StringFormatFlagsNoWrap);

        std::wstring wtitle = utf8_to_wide(title);
        std::wstring wsub = utf8_to_wide(subtitle);
        g.DrawString(wtitle.c_str(), -1, &title_font, Gdiplus::RectF(24.0f, 192.0f, width_ - 48.0f, 24.0f), &csf, &text_brush);
        if (!wsub.empty()) {
            g.DrawString(wsub.c_str(), -1, &sub_font, Gdiplus::RectF(24.0f, 218.0f, width_ - 48.0f, 20.0f), &csf, &sub_brush);
        }

        // Material 3 Expressive linear progress indicator (12px pill, 4px segmented gap, end stop dot)
        Rgb bar_fill = is_default_teal_
            ? (palette_.is_dark ? kMikuBarM3Dark : kMikuBarM3Light)
            : palette_.primary;
        Rgb bar_track = is_default_teal_
            ? (palette_.is_dark ? kMikuTrackM3Dark : kMikuTrackM3Light)
            : palette_.primary_container;

        float track_x = 28.0f, track_y = 254.0f, track_w = static_cast<float>(width_ - 56), track_h = 12.0f;
        float r = track_h * 0.5f;
        constexpr float gap = 4.0f;
        Gdiplus::SolidBrush track_brush(gcol(bar_track));
        Gdiplus::SolidBrush fill_brush(gcol(bar_fill));

        auto fill_pill = [&](float px, float pw, Gdiplus::SolidBrush& br) {
            if (pw < 2.0f) return;
            Gdiplus::GraphicsPath p;
            add_rounded_rect(p, px, track_y, pw, track_h, std::min(r, pw * 0.5f));
            g.FillPath(&br, &p);
        };

        if (prog < 0) {
            float t = std::fmod(anim_phase_, 1.0f);
            float seg_w = track_w * 0.34f;
            float seg_x = track_x - seg_w + (track_w + seg_w) * t;
            float cl = std::max(track_x, seg_x);
            float cr = std::min(track_x + track_w, seg_x + seg_w);
            if (cl - gap > track_x + 2.0f) fill_pill(track_x, (cl - gap) - track_x, track_brush);
            if (cr > cl + 2.0f) fill_pill(cl, cr - cl, fill_brush);
            if (cr + gap < track_x + track_w - 2.0f) fill_pill(cr + gap, (track_x + track_w) - (cr + gap), track_brush);
        } else if (prog == 0) {
            fill_pill(track_x, track_w, track_brush);
            g.FillEllipse(&fill_brush, track_x + track_w - 8.0f, track_y + 4.0f, 4.0f, 4.0f);
        } else if (prog >= 100) {
            fill_pill(track_x, track_w, fill_brush);
        } else {
            float fw = std::max(track_h, track_w * (static_cast<float>(prog) / 100.0f));
            fill_pill(track_x, fw, fill_brush);
            float rx = track_x + fw + gap;
            float rw = (track_x + track_w) - rx;
            if (rw >= 2.0f) {
                fill_pill(rx, rw, track_brush);
                if (rw >= 10.0f) {
                    g.FillEllipse(&fill_brush, track_x + track_w - 8.0f, track_y + 4.0f, 4.0f, 4.0f);
                }
            }
        }

        // Tonal progress chip on the left, pill Cancel button on the right
        std::wstring foot = (prog >= 0) ? (std::to_wstring(prog) + L"%") : L"Working...";
        float chip_x = 28.0f, chip_y = static_cast<float>(height_ - 60), chip_w = (prog >= 0) ? 68.0f : 96.0f, chip_h = 32.0f;
        Gdiplus::GraphicsPath chip_path;
        add_rounded_rect(chip_path, chip_x, chip_y, chip_w, chip_h, 16.0f);
        Gdiplus::SolidBrush chip_bg(gcol(palette_.surface_container));
        g.FillPath(&chip_bg, &chip_path);

        Gdiplus::StringFormat mid_sf;
        mid_sf.SetAlignment(Gdiplus::StringAlignmentCenter);
        mid_sf.SetLineAlignment(Gdiplus::StringAlignmentCenter);
        g.DrawString(foot.c_str(), -1, &badge_font, Gdiplus::RectF(chip_x, chip_y, chip_w, chip_h), &mid_sf, &sub_brush);

        if (cancel_enabled) {
            RECT cr = cancel_rect();
            Gdiplus::GraphicsPath btn_path;
            add_rounded_rect(btn_path, static_cast<float>(cr.left), static_cast<float>(cr.top),
                             static_cast<float>(cr.right - cr.left), static_cast<float>(cr.bottom - cr.top), 20.0f);
            Rgb btn_bg = btn_down_ ? palette_.primary_container : palette_.secondary_container;
            if (!btn_down_ && btn_hover_) {
                int delta = palette_.is_dark ? 14 : -10;
                btn_bg = Rgb{
                    static_cast<uint8_t>(std::clamp(static_cast<int>(btn_bg.r) + delta, 0, 255)),
                    static_cast<uint8_t>(std::clamp(static_cast<int>(btn_bg.g) + delta, 0, 255)),
                    static_cast<uint8_t>(std::clamp(static_cast<int>(btn_bg.b) + delta, 0, 255))
                };
            }
            Gdiplus::SolidBrush btn_brush(gcol(btn_bg));
            g.FillPath(&btn_brush, &btn_path);

            Gdiplus::SolidBrush btn_txt(gcol(palette_.on_secondary_container));
            g.DrawString(cancel_.load() ? L"Cancelling..." : L"Cancel", -1, &btn_font,
                         Gdiplus::RectF(static_cast<float>(cr.left), static_cast<float>(cr.top),
                                        static_cast<float>(cr.right - cr.left), static_cast<float>(cr.bottom - cr.top)),
                         &mid_sf, &btn_txt);
        }
    }

    // Classic 2016 Roblox Bootstrapper (500x320 white card, 1px #b8b8b8 border, 90x90 logo at y=70,
    // 11pt Tahoma centered at y=200, 452x20 progress bar at y=242, 130x44 Cancel at y=265).
    void paint_classic2016(Gdiplus::Graphics& g, const std::string& title, const std::string& subtitle,
                           int prog, bool cancel_enabled) {
        Gdiplus::SolidBrush white_bg(Gdiplus::Color(255, 255, 255, 255));
        g.FillRectangle(&white_bg, 0, 0, width_, height_);

        Gdiplus::Pen border_pen(Gdiplus::Color(255, 184, 184, 184), 1.0f);
        g.DrawRectangle(&border_pen, 0, 0, width_ - 1, height_ - 1);

        draw_rgba_image(g, (width_ - static_cast<float>(kAppBanner2016Width)) * 0.5f + kBanner2016CenterOffsetX, 32.0f,
                        static_cast<float>(kAppBanner2016Width), static_cast<float>(kAppBanner2016Height),
                        kAppBanner2016Rgba, kAppBanner2016Width, kAppBanner2016Height);

        Gdiplus::FontFamily ff(L"Tahoma");
        Gdiplus::Font msg_font(&ff, 14.5f, Gdiplus::FontStyleRegular, Gdiplus::UnitPixel);
        Gdiplus::Font sub_font(&ff, 11.5f, Gdiplus::FontStyleRegular, Gdiplus::UnitPixel);
        Gdiplus::Font btn_font(&ff, 14.0f, Gdiplus::FontStyleRegular, Gdiplus::UnitPixel);

        Gdiplus::SolidBrush txt_brush(Gdiplus::Color(255, 25, 25, 25));
        Gdiplus::SolidBrush sub_brush(Gdiplus::Color(255, 110, 110, 110));
        Gdiplus::StringFormat csf;
        csf.SetAlignment(Gdiplus::StringAlignmentCenter);
        csf.SetTrimming(Gdiplus::StringTrimmingEllipsisCharacter);
        csf.SetFormatFlags(Gdiplus::StringFormatFlagsNoWrap);

        std::wstring wtitle = utf8_to_wide(title);
        g.DrawString(wtitle.c_str(), -1, &msg_font, Gdiplus::RectF(10.0f, 196.0f, width_ - 20.0f, 22.0f), &csf, &txt_brush);
        if (!subtitle.empty()) {
            std::wstring wsub = utf8_to_wide(subtitle);
            g.DrawString(wsub.c_str(), -1, &sub_font, Gdiplus::RectF(10.0f, 219.0f, width_ - 20.0f, 18.0f), &csf, &sub_brush);
        }

        // 452x20 progress bar at (24, 242)
        float bx = 24.0f, by = 242.0f, bw = 452.0f, bh = 20.0f;
        Gdiplus::SolidBrush track_b(Gdiplus::Color(255, 232, 232, 232));
        g.FillRectangle(&track_b, bx, by, bw, bh);
        Gdiplus::SolidBrush fill_b(gcol(kMikuBarClassic));
        if (prog < 0) {
            float t = std::fmod(anim_phase_, 1.0f);
            float seg_w = 120.0f;
            float sx = bx - seg_w + (bw + seg_w) * t;
            float cl = std::max(bx + 1.0f, sx);
            float cr = std::min(bx + bw - 1.0f, sx + seg_w);
            if (cr > cl) g.FillRectangle(&fill_b, cl, by + 1.0f, cr - cl, bh - 2.0f);
        } else if (prog > 0) {
            float fw = (bw - 2.0f) * (static_cast<float>(prog) / 100.0f);
            g.FillRectangle(&fill_b, bx + 1.0f, by + 1.0f, fw, bh - 2.0f);
        }
        g.DrawRectangle(&border_pen, static_cast<int>(bx), static_cast<int>(by), static_cast<int>(bw), static_cast<int>(bh));

        if (cancel_enabled) {
            RECT cr = cancel_rect();
            Gdiplus::SolidBrush btn_bg(btn_down_
                ? Gdiplus::Color(255, 224, 224, 224)
                : (btn_hover_ ? Gdiplus::Color(255, 242, 242, 242) : Gdiplus::Color(255, 255, 255, 255)));
            int cl = static_cast<int>(cr.left), ct = static_cast<int>(cr.top);
            int cw = static_cast<int>(cr.right - cr.left), ch = static_cast<int>(cr.bottom - cr.top);
            g.FillRectangle(&btn_bg, cl, ct, cw, ch);
            g.DrawRectangle(&border_pen, cl, ct, cw - 1, ch - 1);

            Gdiplus::StringFormat mid_sf;
            mid_sf.SetAlignment(Gdiplus::StringAlignmentCenter);
            mid_sf.SetLineAlignment(Gdiplus::StringAlignmentCenter);
            g.DrawString(cancel_.load() ? L"Cancelling..." : L"Cancel", -1, &btn_font,
                         Gdiplus::RectF(static_cast<float>(cr.left), static_cast<float>(cr.top),
                                        static_cast<float>(cr.right - cr.left), static_cast<float>(cr.bottom - cr.top)),
                         &mid_sf, &txt_brush);
        }
    }

    // Classic 2008/2011 Windows dialog (362x131, 32x32 icon, status label, recessed bar, 75x23 Cancel).
    void paint_classic2008(Gdiplus::Graphics& g, const std::string& title, const std::string& subtitle,
                           int prog, bool cancel_enabled) {
        Gdiplus::SolidBrush face_bg(Gdiplus::Color(255, 240, 240, 240));
        g.FillRectangle(&face_bg, 0, 0, width_, height_);

        draw_emblem(g, 16.0f, 16.0f, 32.0f, Rgb{0x00, 0x6a, 0x64}, Rgb{0xff, 0xff, 0xff}, 5.0f);

        Gdiplus::FontFamily ff(L"Segoe UI");
        Gdiplus::Font msg_font(&ff, 12.0f, Gdiplus::FontStyleRegular, Gdiplus::UnitPixel);
        Gdiplus::Font sub_font(&ff, 11.0f, Gdiplus::FontStyleRegular, Gdiplus::UnitPixel);
        Gdiplus::SolidBrush black_b(Gdiplus::Color(255, 0, 0, 0));
        Gdiplus::SolidBrush gray_b(Gdiplus::Color(255, 96, 96, 96));
        Gdiplus::StringFormat sf;
        sf.SetTrimming(Gdiplus::StringTrimmingEllipsisCharacter);
        sf.SetFormatFlags(Gdiplus::StringFormatFlagsNoWrap);

        std::wstring wtitle = utf8_to_wide(title);
        g.DrawString(wtitle.c_str(), -1, &msg_font, Gdiplus::RectF(60.0f, 16.0f, width_ - 74.0f, 18.0f), &sf, &black_b);
        if (!subtitle.empty()) {
            std::wstring wsub = utf8_to_wide(subtitle);
            g.DrawString(wsub.c_str(), -1, &sub_font, Gdiplus::RectF(60.0f, 33.0f, width_ - 74.0f, 16.0f), &sf, &gray_b);
        }

        float bx = 60.0f, by = 54.0f, bw = 286.0f, bh = 20.0f;
        Gdiplus::SolidBrush track_b(Gdiplus::Color(255, 230, 230, 230));
        g.FillRectangle(&track_b, bx, by, bw, bh);
        Gdiplus::SolidBrush fill_b(gcol(kMikuBarClassic));
        if (prog < 0) {
            float t = std::fmod(anim_phase_, 1.0f);
            float seg_w = 80.0f;
            float sx = bx - seg_w + (bw + seg_w) * t;
            float cl = std::max(bx + 1.0f, sx);
            float cr = std::min(bx + bw - 1.0f, sx + seg_w);
            if (cr > cl) g.FillRectangle(&fill_b, cl, by + 1.0f, cr - cl, bh - 2.0f);
        } else if (prog > 0) {
            float fw = (bw - 2.0f) * (static_cast<float>(prog) / 100.0f);
            g.FillRectangle(&fill_b, bx + 1.0f, by + 1.0f, fw, bh - 2.0f);
        }
        Gdiplus::Pen bar_pen(Gdiplus::Color(255, 188, 188, 188), 1.0f);
        g.DrawRectangle(&bar_pen, static_cast<int>(bx), static_cast<int>(by), static_cast<int>(bw), static_cast<int>(bh));

        if (cancel_enabled) {
            RECT cr = cancel_rect();
            Gdiplus::SolidBrush btn_bg(btn_down_
                ? Gdiplus::Color(255, 204, 228, 247)
                : (btn_hover_ ? Gdiplus::Color(255, 229, 241, 251) : Gdiplus::Color(255, 225, 225, 225)));
            Gdiplus::Pen btn_pen(btn_hover_ || btn_down_
                ? Gdiplus::Color(255, 0, 120, 215)
                : Gdiplus::Color(255, 173, 173, 173), 1.0f);
            int cl = static_cast<int>(cr.left), ct = static_cast<int>(cr.top);
            int cw = static_cast<int>(cr.right - cr.left), ch = static_cast<int>(cr.bottom - cr.top);
            g.FillRectangle(&btn_bg, cl, ct, cw, ch);
            g.DrawRectangle(&btn_pen, cl, ct, cw - 1, ch - 1);

            Gdiplus::StringFormat csf;
            csf.SetAlignment(Gdiplus::StringAlignmentCenter);
            csf.SetLineAlignment(Gdiplus::StringAlignmentCenter);
            g.DrawString(L"Cancel", -1, &msg_font,
                         Gdiplus::RectF(static_cast<float>(cr.left), static_cast<float>(cr.top),
                                        static_cast<float>(cr.right - cr.left), static_cast<float>(cr.bottom - cr.top)),
                         &csf, &black_b);
        }
    }

    void paint(HDC hdc) {
        HDC mem_dc = CreateCompatibleDC(hdc);
        HBITMAP bmp = CreateCompatibleBitmap(hdc, width_, height_);
        HGDIOBJ old_bmp = SelectObject(mem_dc, bmp);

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

        {
            Gdiplus::Graphics g(mem_dc);
            g.SetSmoothingMode(Gdiplus::SmoothingModeAntiAlias);
            g.SetTextRenderingHint(Gdiplus::TextRenderingHintClearTypeGridFit);

            if (theme_ == DialogTheme::Classic2016) {
                paint_classic2016(g, title, subtitle, prog, cancel_enabled);
            } else if (theme_ == DialogTheme::Classic2008) {
                paint_classic2008(g, title, subtitle, prog, cancel_enabled);
            } else {
                paint_material3(g, title, subtitle, prog, cancel_enabled);
            }
        }

        BitBlt(hdc, 0, 0, width_, height_, mem_dc, 0, 0, SRCCOPY);
        SelectObject(mem_dc, old_bmp);
        DeleteObject(bmp);
        DeleteDC(mem_dc);
    }

    static LRESULT CALLBACK wnd_proc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
        auto* self = reinterpret_cast<WinProgressDialog*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
        if (msg == WM_CREATE) {
            auto* cs = reinterpret_cast<CREATESTRUCTW*>(lp);
            self = static_cast<WinProgressDialog*>(cs->lpCreateParams);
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
            case WM_TIMER:
                if (wp == kAnimTimerId) {
                    self->anim_phase_ += 0.018f;
                    InvalidateRect(hwnd, nullptr, FALSE);
                }
                return 0;
            case WM_APP_UPDATE:
                InvalidateRect(hwnd, nullptr, FALSE);
                return 0;
            case WM_APP_DONE:
                KillTimer(hwnd, kAnimTimerId);
                DestroyWindow(hwnd);
                return 0;
            case WM_MOUSEMOVE: {
                POINT pt{static_cast<short>(LOWORD(lp)), static_cast<short>(HIWORD(lp))};
                RECT cr = self->cancel_rect();
                bool over = PtInRect(&cr, pt) != FALSE;
                if (over != self->btn_hover_) {
                    self->btn_hover_ = over;
                    InvalidateRect(hwnd, nullptr, FALSE);
                }
                return 0;
            }
            case WM_LBUTTONDOWN: {
                POINT pt{static_cast<short>(LOWORD(lp)), static_cast<short>(HIWORD(lp))};
                RECT cr = self->cancel_rect();
                if (PtInRect(&cr, pt)) {
                    self->btn_down_ = true;
                    SetCapture(hwnd);
                    InvalidateRect(hwnd, nullptr, FALSE);
                } else if (self->theme_ != DialogTheme::Classic2008) {
                    ReleaseCapture();
                    SendMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION, 0);
                }
                return 0;
            }
            case WM_LBUTTONUP: {
                if (self->btn_down_) {
                    self->btn_down_ = false;
                    ReleaseCapture();
                    POINT pt{static_cast<short>(LOWORD(lp)), static_cast<short>(HIWORD(lp))};
                    RECT cr = self->cancel_rect();
                    if (PtInRect(&cr, pt)) {
                        self->cancel_.store(true);
                    }
                    InvalidateRect(hwnd, nullptr, FALSE);
                }
                return 0;
            }
            case WM_KEYDOWN:
                if (wp == VK_ESCAPE) {
                    self->cancel_.store(true);
                    InvalidateRect(hwnd, nullptr, FALSE);
                }
                return 0;
            case WM_CLOSE:
                self->cancel_.store(true);
                if (self->done_.load()) DestroyWindow(hwnd);
                return 0;
            case WM_DESTROY:
                KillTimer(hwnd, kAnimTimerId);
                PostQuitMessage(0);
                return 0;
        }
        return DefWindowProcW(hwnd, msg, wp, lp);
    }

    DialogTheme theme_;
    int width_ = 440;
    int height_ = 364;
    M3Palette palette_;
    bool is_default_teal_ = true;
    HWND hwnd_ = nullptr;
    std::mutex mu_;
    std::string title_;
    std::string subtitle_;
    int progress_ = -1;
    bool cancel_enabled_ = true;
    std::atomic<bool> cancel_{false};
    std::atomic<bool> done_{false};
    float anim_phase_ = 0.0f;
    bool btn_hover_ = false;
    bool btn_down_ = false;

    bool has_pending_msg_ = false;
    std::string pending_msg_title_;
    std::string pending_msg_body_;
    bool pending_msg_error_ = false;
};

} // namespace

int run_with_progress_dialog(const Settings& settings,
                             const std::string& initial_title,
                             std::function<int(IProgressUi&)> worker) {
    WinProgressDialog dlg(settings, initial_title);
    return dlg.run(std::move(worker));
}

void show_standalone_message(const std::string& title, const std::string& body, bool is_error) {
    MessageBoxW(nullptr,
                utf8_to_wide(body).c_str(),
                utf8_to_wide(title).c_str(),
                MB_OK | (is_error ? MB_ICONERROR : MB_ICONINFORMATION));
}

} // namespace mbx
