#pragma once

#include <cstdint>
#include <string>

namespace mbx {

struct Rgb {
    uint8_t r;
    uint8_t g;
    uint8_t b;
};

// Material 3 Expressive color tokens matching frontend/public/css/styles.css and accents.css.
struct M3Palette {
    Rgb surface;
    Rgb surface_container;
    Rgb surface_container_high;
    Rgb on_surface;
    Rgb on_surface_variant;
    Rgb primary;
    Rgb on_primary;
    Rgb primary_container;
    Rgb on_primary_container;
    Rgb secondary_container;
    Rgb on_secondary_container;
    Rgb outline_variant;
    Rgb error;
    bool is_dark;
};

// Resolves the M3 palette for `accent` ("teal", "blue", "purple", "pink", "red", "orange", "green", "gray")
// and `dark` mode.
M3Palette get_m3_palette(const std::string& accent, bool dark);

// Resolves whether dark mode should be used for `color_mode` ("system", "light", "dark").
bool resolve_dark_mode(const std::string& color_mode);

} // namespace mbx
