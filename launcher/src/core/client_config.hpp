#pragma once

#include "core/manifest.hpp"
#include "core/state.hpp"

#include <string>

namespace mbx {

// Applies user settings (FPS cap, renderer) to an installed client directory:
// - For fflags="true" clients: writes ClientSettings/ClientAppSettings.json using ONLY the
//   flag names supplied by the manifest's <fflags> entry (never hardcoded flag names).
// - For 2009E ("2009"): updates <int name="MaxFrameRate"> in GlobalSettings.xml when present.
bool apply_client_config(const ClientEntry& client,
                         const std::string& version_dir,
                         const Settings& settings,
                         std::string& out_error);

} // namespace mbx
