#include "player.h"

#include "core/input/key_modifiers.h"
#include "drop_target.h"
#include "core/input/key_symbols.h"
#include "render/core/texture_manager.h"
#include "render/render_context.h"
#include "ui/controls/button.h"
#include "rossignol_config.h"
#include "ui/controls/box.h"
#include "ui/controls/context_menu.h"
#include "ui/controls/flex.h"
#include "ui/controls/input.h"
#include "ui/controls/label.h"
#include "wayland/wayland_connection.h"

#include <algorithm>
#include <gio/gio.h>
#include <libportal/portal.h>
#include <linux/input-event-codes.h>
#include <stdexcept>
#include <xkbcommon/xkbcommon.h>

namespace fs = std::filesystem;

namespace rossignol {
namespace {
constexpr std::int64_t seekStep = 5000;
constexpr std::int64_t longSeekStep = 30000;
constexpr double volumeStep = 0.05;
} // namespace

Player::Player(WaylandConnection& connection, RenderContext& renderer, TextInputService& textInput, DropTarget& drop,
               std::vector<fs::path> files)
    : m_connection(connection), m_renderer(renderer), m_surface(connection) {
  // Embedded covers are copied here only for MPRIS clients; start each run clean.
  std::error_code error;
  fs::remove_all(m_coverCache, error);

  auto session = loadSession(m_sessionFile);
  m_tracks = std::move(session.tracks);
  for (std::size_t i = 0; i < m_tracks.size(); ++i) {
    m_keys.push_back(m_nextKey++);
  }
  m_volume = session.volume;
  m_muted = session.muted;
  m_shuffle = session.shuffle;
  m_repeat = session.repeat;
  m_spectrumOn = session.spectrum;

  m_engine = std::make_unique<Engine>(Engine::Callbacks{
      .stateChanged = [this](Engine::State state) {
        if (state == Engine::State::Playing) {
          m_failures = 0;
          m_positionTimer.startRepeating(std::chrono::milliseconds(250), [this] { syncPosition(); });
        } else {
          m_positionTimer.stop();
        }
        syncTransport();
        syncPosition();
        updateSpectrumTimer();
        publishMpris();
        ++m_revision;
        m_list->notifyDataChanged();
        m_surface.requestLayout();
      },
      .gaplessAdvance = [this](const std::string& path) {
        // GStreamer may take the queued file long before the end (small files are read at once),
        // so trust the path it actually played over the playlist's current idea of "next".
        const int count = static_cast<int>(m_tracks.size());
        int index = m_queued >= 0 && m_queued < count && m_tracks[m_queued].path == path ? m_queued : -1;
        for (int step = 1; index < 0 && step <= count; ++step) {
          const int candidate = (std::max(m_current, 0) + step) % count;
          if (m_tracks[candidate].path == path) {
            index = candidate;
          }
        }
        m_queued = -1;
        if (index < 0) {
          m_engine->stop(); // the queued track was removed meanwhile
          return;
        }
        if (m_shuffle && index != m_current) {
          if (const auto it = std::ranges::find(m_order, index); it != m_order.end()) {
            m_orderPos = static_cast<std::size_t>(it - m_order.begin());
          }
        }
        m_current = index;
        trackStarted();
      },
      .ended = [this] {
        const int following = peekNext(false);
        if (following >= 0) {
          if (m_shuffle && following != m_current) {
            if (m_orderPos + 1 < m_order.size()) {
              ++m_orderPos;
            } else {
              reshuffle(false);
            }
          }
          playIndex(following);
        } else {
          m_lastPositionMs = 0;
          syncNowPlaying();
          syncPosition();
          publishMpris();
        }
      },
      .error = [this](const std::string& message) {
        if (m_current >= 0 && m_current < static_cast<int>(m_tracks.size())) {
          showNotice(std::format("Could not play {}: {}", m_tracks[m_current].displayTitle(), message), true);
        } else {
          showNotice(message, true);
        }
        // Skip unplayable files, but stop once every track has failed in a row.
        if (++m_failures < static_cast<int>(m_tracks.size())) {
          const int following = peekNext(true);
          if (following >= 0 && following != m_current) {
            if (m_shuffle && m_orderPos + 1 < m_order.size()) {
              ++m_orderPos;
            }
            playIndex(following);
            return;
          }
        }
        m_failures = 0;
        syncNowPlaying();
      },
  });
  m_engine->setVolume(m_volume);
  m_engine->setMuted(m_muted);
  m_engine->setSpectrumEnabled(m_spectrumOn);

  m_mpris = std::make_unique<Mpris>(Mpris::Handlers{
      .play = [this] {
        if (m_engine->state() != Engine::State::Playing) {
          playPause();
        }
      },
      .pause = [this] { m_engine->pause(); },
      .playPause = [this] { playPause(); },
      .stop = [this] { stop(); },
      .next = [this] { next(); },
      .previous = [this] { previous(); },
      .raise = [this] { raise(); },
      .quit = [this] { m_surface.close(); },
      .seekBy = [this](std::int64_t offset) { seekTo(m_engine->positionMs() + offset / 1000); },
      .setPosition = [this](std::int64_t position) { seekTo(position / 1000); },
      .setVolume = [this](double volume) { setVolume(volume); },
      .setShuffle = [this](bool shuffle) { setShuffle(shuffle); },
      .setLoop = [this](const std::string& loop) {
        setRepeat(loop == "Track" ? Repeat::One : loop == "Playlist" ? Repeat::All : Repeat::Off);
      },
      .enqueue = [this](const std::vector<std::string>& paths, bool play) {
        if (paths.empty()) {
          raise();
          return;
        }
        enqueue({paths.begin(), paths.end()}, play);
      },
      .positionUs = [this] { return m_engine->positionMs() * 1000; },
  });

  buildScene();
  m_surface.setDebugName("rossignol");
  m_surface.setRenderContext(&renderer);
  m_surface.setAnimationManager(&m_animations);
  m_surface.setSceneRoot(m_root.get());
  m_surface.setPrepareFrameCallback([this](bool, bool) { prepareFrame(); });
  m_surface.setConfigureCallback([this](std::uint32_t, std::uint32_t) { m_surface.requestLayout(); });
  if (!m_surface.initialize(nullptr, {.width = 1040, .height = 680, .minWidth = 380, .minHeight = 460,
                                      .title = "Rossignol", .appId = ROSSIGNOL_APP_ID})) {
    throw std::runtime_error("could not create the Wayland window");
  }
  m_input.setSceneRoot(m_root.get());
  m_input.setTextInputContext(m_surface.wlSurface(), &textInput);
  m_input.setCursorShapeCallback([this](std::uint32_t serial, std::uint32_t shape) {
    m_connection.setCursorShape(serial, shape);
  });
  connection.setPointerEventCallback([this](const PointerEvent& event) { pointer(event); });
  connection.setKeyboardEventCallback([this](const KeyboardEvent& event) { key(event); });
  connection.setKeyboardFocusCallback([this](wl_surface*, bool entered) {
    if (!entered) {
      m_input.setFocus(nullptr);
    }
  });

  drop.start({
      .hover = [this](bool hover) { setDropHover(hover); },
      .dropped = [this](std::vector<fs::path> paths) {
        const bool idle = m_tracks.empty() && m_activeScan == 0;
        enqueue(std::move(paths), idle);
      },
  });

  reshuffle(true);
  rebuildView();
  if (session.current >= 0 && session.current < static_cast<int>(m_tracks.size())
      && fs::is_regular_file(m_tracks[session.current].path, error)) {
    m_selected = session.current;
    playIndex(session.current, false, session.positionMs);
    m_lastPositionMs = session.positionMs;
  }
  syncNowPlaying();
  syncTransport();
  syncPosition();
  publishMpris();
  if (!files.empty()) {
    enqueue(std::move(files), true);
  }
}

Player::~Player() {
  saveSession(m_sessionFile, snapshot());
  m_lifetime.reset();
  if (m_scanCancel) {
    m_scanCancel->store(true);
  }
  if (m_scanThread.joinable()) {
    m_scanThread.join();
  }
  if (m_portalCancel) {
    g_cancellable_cancel(m_portalCancel);
    g_clear_object(&m_portalCancel);
  }
  g_clear_object(&m_portal);
  m_mpris.reset();
  m_engine.reset();
  m_connection.setPointerEventCallback({});
  m_connection.setKeyboardEventCallback({});
  m_connection.setKeyboardFocusCallback({});
  m_input.setSceneRoot(nullptr);
  m_input.setTextInputContext(nullptr, nullptr);
  if (m_coverTexture.valid() && m_renderer.makeCurrent(m_surface.renderTarget())) {
    m_renderer.textureManager().unload(m_coverTexture);
  }
  m_surface.setSceneRoot(nullptr);
}

Session Player::snapshot() const {
  Session session;
  session.tracks = m_tracks;
  session.current = m_current;
  session.positionMs = m_current >= 0 ? (m_engine->loaded() ? m_engine->positionMs() : m_lastPositionMs) : 0;
  session.volume = m_volume;
  session.muted = m_muted;
  session.shuffle = m_shuffle;
  session.repeat = m_repeat;
  session.spectrum = m_spectrumOn;
  return session;
}

void Player::scheduleSave() {
  m_saveTimer.start(std::chrono::seconds(2), [this] { saveSession(m_sessionFile, snapshot()); });
}

void Player::prepareFrame() {
  auto& renderer = m_surface.renderTarget().renderer();
  uploadCover();
  const auto width = static_cast<float>(m_surface.width());
  const auto height = static_cast<float>(m_surface.height());
  m_root->arrange(renderer, {0, 0, width, height});
  layoutHeader(width);
  const float bodyHeight = std::max(1.0F, height - headerHeight);
  const bool wide = width >= 820.0F;
  if (wide) {
    const float pane = std::clamp(width * 0.36F, 340.0F, 460.0F);
    layoutNowPlaying(0, headerHeight, pane, bodyHeight, true);
    layoutPlaylist(pane, headerHeight, width - pane, bodyHeight);
  } else {
    layoutNowPlaying(0, headerHeight, width, bodyHeight, false);
    const float top = headerHeight + m_nowPane->height();
    layoutPlaylist(0, top, width, std::max(1.0F, height - top));
  }
  if (m_notice->visible()) {
    const auto size = m_notice->measure(renderer, {.maxWidth = std::max(1.0F, width - 2 * Style::spaceLg)});
    m_notice->arrange(renderer, {(width - size.width) / 2, height - size.height - Style::spaceLg, size.width,
                                 size.height});
  }
  if (m_menuFrame->visible()) {
    float buttonX = 0.0F;
    float buttonY = 0.0F;
    Node::absolutePosition(m_menuButton, buttonX, buttonY);
    const float menuWidth = 280.0F;
    const float menuX = std::max(0.0F, buttonX + m_menuButton->width() - menuWidth);
    const float menuHeight = m_menu->preferredHeight();
    m_menuDismiss->arrange(renderer, {0, 0, width, height});
    m_menuFrame->arrange(renderer, {menuX, buttonY + m_menuButton->height(), menuWidth, menuHeight});
    m_menu->arrange(renderer, {0, 0, menuWidth, menuHeight});
  }
  if (m_shortcutsShade->visible()) {
    m_shortcutsShade->arrange(renderer, {0, 0, width, height});
    m_shortcutsShade->children().front()->arrange(renderer, {0, 0, width, height});
    const float dialog = std::min(width - 2 * Style::spaceMd, 460.0F);
    const auto size = m_shortcuts->measure(renderer, {.minWidth = dialog, .maxWidth = dialog,
                                                      .maxHeight = height - 2 * Style::spaceMd});
    m_shortcuts->arrange(renderer, {(width - dialog) / 2, std::max(Style::spaceMd, (height - size.height) / 2),
                                    dialog, std::min(size.height, height - 2 * Style::spaceMd)});
  }
}

void Player::pointer(const PointerEvent& event) {
  if (event.surface && event.surface != m_surface.wlSurface()) {
    return;
  }
  const auto x = static_cast<float>(event.sx);
  const auto y = static_cast<float>(event.sy);
  switch (event.type) {
  case PointerEvent::Type::Enter: m_input.pointerEnter(x, y, event.serial); break;
  case PointerEvent::Type::Leave: m_input.pointerLeave(); break;
  case PointerEvent::Type::Motion: m_input.pointerMotion(x, y, event.serial); break;
  case PointerEvent::Type::Button:
    if (!m_input.pointerButton(x, y, event.button, event.pressed, event.serial, event.time, event.touch)
        && event.button == BTN_LEFT && event.pressed && y < headerHeight && !m_shortcutsShade->visible()) {
      m_surface.beginMove(event.serial);
    }
    break;
  case PointerEvent::Type::Axis:
    m_input.pointerAxis(x, y, event.axis, event.axisSource, event.axisValue, event.axisDiscrete, event.axisValue120,
                        event.axisLines, event.axisGestureSerial);
    break;
  }
}

void Player::key(const KeyboardEvent& event) {
  if (!event.pressed) {
    return;
  }
  if (m_menuFrame->visible()) {
    if (event.sym == XKB_KEY_Escape || event.sym == XKB_KEY_F10) {
      setMenu(false);
    } else if (event.sym == XKB_KEY_Up || event.sym == XKB_KEY_Down) {
      m_menu->moveHighlight(event.sym == XKB_KEY_Up ? -1 : 1);
    } else if (KeySymbol::isEnterOrSpace(event.sym) && !event.repeat) {
      m_menu->activateHighlighted();
    }
    return;
  }
  if (m_shortcutsShade->visible()) {
    if (event.sym == XKB_KEY_Escape || event.sym == XKB_KEY_F1) {
      setShortcuts(false);
    }
    return;
  }
  const auto sym = xkb_keysym_to_lower(event.sym);
  const auto modifiers = event.modifiers;
  const bool ctrl = (modifiers & KeyMod::Ctrl) != 0;
  const bool shift = (modifiers & KeyMod::Shift) != 0;
  const bool alt = (modifiers & KeyMod::Alt) != 0;
  const bool typing = m_input.focusedArea() && m_input.focusedArea() == m_filterInput->inputArea();

  if (!event.repeat && !event.preedit) {
    if (ctrl && !alt) {
      switch (sym) {
      case XKB_KEY_o: choose(shift); return;
      case XKB_KEY_w:
      case XKB_KEY_q: m_surface.close(); return;
      case XKB_KEY_f: setFilter(true); return;
      case XKB_KEY_l: select(m_current, true); return;
      default: break;
      }
    }
    switch (event.sym) {
    case XKB_KEY_F1: setShortcuts(true); return;
    case XKB_KEY_F10: setMenu(true); return;
    case XKB_KEY_F11: m_surface.toggleFullscreen(); return;
    default: break;
    }
    if (event.sym == XKB_KEY_Escape) {
      if (typing) {
        setFilter(false);
      } else if (!m_query.empty() || m_filterBar->visible()) {
        setFilter(false);
      } else if (m_surface.fullscreen()) {
        m_surface.toggleFullscreen();
      }
      return;
    }
  }
  if (typing) {
    if (event.sym == XKB_KEY_Down || event.sym == XKB_KEY_Up) {
      moveSelection(event.sym == XKB_KEY_Down ? 1 : -1);
      return;
    }
    if (KeySymbol::isEnter(event.sym) && !event.repeat) {
      if (m_selected >= 0) {
        playIndex(m_selected);
      }
      return;
    }
    m_input.keyEvent(event.sym, event.utf32, event.modifiers, true, event.preedit);
    return;
  }
  if (event.preedit) {
    m_input.keyEvent(event.sym, event.utf32, event.modifiers, true, event.preedit);
    return;
  }

  // Playback and playlist keys; Winamp's Z X C V B row is kept for muscle memory.
  if (ctrl && !alt) {
    switch (event.sym) {
    case XKB_KEY_Left: previous(); return;
    case XKB_KEY_Right: next(); return;
    case XKB_KEY_Up: setVolume(m_volume + volumeStep); return;
    case XKB_KEY_Down: setVolume(m_volume - volumeStep); return;
    default: break;
    }
  }
  if (alt && !ctrl) {
    if (event.sym == XKB_KEY_Up || event.sym == XKB_KEY_Down) {
      moveSelected(event.sym == XKB_KEY_Up ? -1 : 1);
      return;
    }
  }
  if (ctrl || alt) {
    m_input.keyEvent(event.sym, event.utf32, event.modifiers, true, event.preedit);
    return;
  }
  switch (event.sym) {
  case XKB_KEY_Left: seekTo(m_engine->positionMs() - (shift ? longSeekStep : seekStep)); return;
  case XKB_KEY_Right: seekTo(m_engine->positionMs() + (shift ? longSeekStep : seekStep)); return;
  case XKB_KEY_Up: moveSelection(-1); return;
  case XKB_KEY_Down: moveSelection(1); return;
  case XKB_KEY_Page_Up: moveSelection(-10); return;
  case XKB_KEY_Page_Down: moveSelection(10); return;
  case XKB_KEY_Home: moveSelection(-static_cast<int>(m_view.size())); return;
  case XKB_KEY_End: moveSelection(static_cast<int>(m_view.size())); return;
  case XKB_KEY_plus:
  case XKB_KEY_equal:
  case XKB_KEY_KP_Add: setVolume(m_volume + volumeStep); return;
  case XKB_KEY_minus:
  case XKB_KEY_KP_Subtract: setVolume(m_volume - volumeStep); return;
  default: break;
  }
  if (event.repeat) {
    return;
  }
  if (KeySymbol::isEnter(event.sym)) {
    if (m_selected >= 0) {
      playIndex(m_selected);
    }
    return;
  }
  switch (sym) {
  case XKB_KEY_space: playPause(); return;
  case XKB_KEY_Delete: removeSelected(); return;
  case XKB_KEY_z: previous(); return;
  case XKB_KEY_x:
    if (m_engine->state() == Engine::State::Paused) {
      m_engine->play();
    } else if (m_selected >= 0 && m_engine->state() == Engine::State::Stopped) {
      playIndex(m_selected);
    } else if (m_current >= 0) {
      playIndex(m_current);
    }
    return;
  case XKB_KEY_c:
    if (m_engine->state() == Engine::State::Playing) {
      m_engine->pause();
    } else if (m_engine->state() == Engine::State::Paused) {
      m_engine->play();
    }
    return;
  case XKB_KEY_v: stop(); return;
  case XKB_KEY_b: next(); return;
  case XKB_KEY_m: setMuted(!m_muted); return;
  case XKB_KEY_s: setShuffle(!m_shuffle); return;
  case XKB_KEY_r:
    setRepeat(m_repeat == Repeat::Off ? Repeat::All : m_repeat == Repeat::All ? Repeat::One : Repeat::Off);
    return;
  default: break;
  }
  if (event.sym == XKB_KEY_Tab || event.sym == XKB_KEY_ISO_Left_Tab) {
    m_input.cycleTabFocus(shift);
    return;
  }
  m_input.keyEvent(event.sym, event.utf32, event.modifiers, true, event.preedit);
}

void Player::showNotice(std::string text, bool error) {
  m_noticeText->setText(text);
  m_noticeText->setColor(colorSpecFromRole(error ? ColorRole::Error : ColorRole::OnSurface));
  m_notice->setVisible(true);
  m_noticeExpiry.start(std::chrono::seconds(error ? 6 : 3), [this] {
    m_notice->setVisible(false);
    m_surface.requestLayout();
  });
  m_surface.requestLayout();
}

} // namespace rossignol
