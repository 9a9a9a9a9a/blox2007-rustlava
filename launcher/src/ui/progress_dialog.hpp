#pragma once

#include "core/state.hpp"

#include <atomic>
#include <functional>
#include <string>

namespace mbx {

// Abstract progress UI used by the launcher worker thread.
class IProgressUi {
public:
    virtual ~IProgressUi() = default;
    virtual void set_title(const std::string& title) = 0;
    virtual void set_subtitle(const std::string& subtitle) = 0;
    // percent: 0..100 for determinate progress, -1 for indeterminate animation.
    virtual void set_progress(int percent) = 0;
    virtual void set_cancel_enabled(bool enabled) = 0;
    virtual const std::atomic<bool>& cancel_token() const = 0;
    virtual void show_message(const std::string& title, const std::string& body, bool is_error) = 0;
};

// Runs `worker(ui)` on a background thread while driving the platform progress dialog
// (Material 3 Expressive, Classic 2016, or Classic 2008/2011 per settings.theme) until
// `worker` completes or the user cancels. Returns the exit code returned by `worker`.
int run_with_progress_dialog(const Settings& settings,
                             const std::string& initial_title,
                             std::function<int(IProgressUi&)> worker);

// Runs a short animated preview of the currently selected progress dialog theme.
void preview_progress_dialog(const Settings& settings);

// Displays a standalone alert/info message box (used when no progress dialog is open).
void show_standalone_message(const std::string& title, const std::string& body, bool is_error);

} // namespace mbx
