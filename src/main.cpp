#include "app/main_loop.h"
#include "app/palette_watcher.h"
#include "core/application_identity.h"
#include "core/files/resource_paths.h"
#include "core/input/key_symbols.h"
#include "core/input/keybind_matcher.h"
#include "core/log.h"
#include "event_loop/deferred_call_poll_source.h"
#include "event_loop/glib_poll_source.h"
#include "event_loop/timer_poll_source.h"
#include "drop_target.h"
#include "mpris.h"
#include "player.h"
#include "render/gl_shared_context.h"
#include "render/render_context.h"
#include "render/text/system_font.h"
#include "rossignol_config.h"
#include "ui/controls/input.h"
#include "ui/palette_file.h"
#include "ui/style.h"
#include "wayland/key_repeat_poll_source.h"
#include "wayland/text_input_service.h"
#include "wayland/wayland_connection.h"

#include <clocale>
#include <csignal>
#include <cstdlib>
#include <exception>
#include <filesystem>
#include <gst/gst.h>
#include <print>
#include <stdexcept>
#include <string_view>

namespace fs = std::filesystem;

int main(int argc, char* argv[]) {
  std::vector<fs::path> files;
  bool endOfOptions = false;
  for (int i = 1; i < argc; ++i) {
    const std::string_view arg = argv[i];
    if (!endOfOptions && arg == "--help") {
      std::println("Usage: rossignol [--] [FILE|FOLDER...]\nPlay music on Wayland. Files and folders are added "
                   "to the playlist, and the first one starts playing.");
      return EXIT_SUCCESS;
    }
    if (!endOfOptions && arg == "--version") {
      std::println("Rossignol {}", ROSSIGNOL_VERSION);
      return EXIT_SUCCESS;
    }
    if (!endOfOptions && arg == "--") {
      endOfOptions = true;
      continue;
    }
    if (!endOfOptions && arg.starts_with('-')) {
      std::println(stderr, "Usage: rossignol [--] [FILE|FOLDER...]");
      return EXIT_FAILURE;
    }
    std::error_code error;
    auto path = fs::absolute(fs::path(arg), error);
    files.push_back(error ? fs::path(arg) : std::move(path));
  }

  try {
    std::setlocale(LC_ALL, "");
    std::setlocale(LC_NUMERIC, "C");
    std::signal(SIGPIPE, SIG_IGN);
    g_set_prgname(ROSSIGNOL_APP_ID);
    g_set_application_name("Rossignol");

    // One window: a second launch hands its files to the running player and exits.
    std::vector<std::string> paths;
    for (const auto& file : files) {
      paths.push_back(file.string());
    }
    if (rossignol::Mpris::forwardToRunning(paths, true)) {
      return EXIT_SUCCESS;
    }

    gst_init(&argc, &argv);
    setApplicationIdentity({.name = "rossignol", .envPrefix = "ROSSIGNOL"});
    initLogLevelFromEnvironment();

    const auto bin = fs::read_symlink("/proc/self/exe").parent_path();
    auto assets = fs::path(ROSSIGNOL_INSTALL_ASSETS_DIR);
    for (const auto& candidate : {bin / "assets", bin.parent_path() / "share/rossignol/assets"}) {
      if (fs::is_regular_file(candidate / "fonts/noctalia-tabler.ttf")
          && fs::is_regular_file(candidate / "fonts/tabler.json")) {
        assets = candidate;
        break;
      }
    }
    paths::setAssetRoots({.application = assets, .library = assets});
    KeybindMatcher::setMatcher(KeybindAction::Validate, [](std::uint32_t sym, std::uint32_t modifiers) {
      return modifiers == 0 && KeySymbol::isEnterOrSpace(sym);
    });
    KeybindMatcher::setMatcher(KeybindAction::Cancel, [](std::uint32_t sym, std::uint32_t modifiers) {
      return modifiers == 0 && sym == XKB_KEY_Escape;
    });
    Input::setValidateKeyMatcher([](std::uint32_t sym, std::uint32_t modifiers) {
      return modifiers == 0 && KeySymbol::isEnter(sym);
    });

    GlibPollSource glib;
    setPalette(luciole::defaultPalette(luciole::ColorScheme::Dark));
    luciole::PaletteWatcher palette(luciole::ColorScheme::Auto);

    TextInputService textInput;
    WaylandConnection connection;
    auto& drop = connection.extension<rossignol::DropTarget>();
    if (!connection.connect()) {
      throw std::runtime_error("could not connect to Wayland: " + connection.describeDisplayError());
    }
    connection.setTextInputService(&textInput);

    GlSharedContext graphics;
    graphics.initialize(connection.display());
    RenderContext renderer;
    renderer.initialize(graphics);
    text::refreshSystemFont();
    renderer.setTextFontFamily(text::resolveFontFamily(""));
    renderer.setTextScale(text::currentSystemFont().textScale(Style::fontSizeBody));

    {
      rossignol::Player player(connection, renderer, textInput, drop, std::move(files));
      TimerPollSource timers;
      DeferredCallPollSource deferred;
      KeyRepeatPollSource repeat(connection);
      MainLoop loop(connection, {&glib, &timers, &deferred, &repeat}, [&player] { return player.running(); });
      loop.run();
    }
    gst_deinit();
  } catch (const std::exception& error) {
    std::println(stderr, "rossignol: {}", error.what());
    return EXIT_FAILURE;
  }
}
