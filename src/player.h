#pragma once

#include "core/timer_manager.h"
#include "cover.h"
#include "engine.h"
#include "mpris.h"
#include "render/animation/animation_manager.h"
#include "render/core/texture_handle.h"
#include "render/scene/input_dispatcher.h"
#include "session.h"
#include "ui/controls/virtual_list_view.h"
#include "wayland/toplevel_surface.h"

#include <atomic>
#include <cstdint>
#include <deque>
#include <filesystem>
#include <memory>
#include <optional>
#include <random>
#include <string>
#include <thread>
#include <vector>

class Box;
class Button;
class ContextMenuControl;
class Flex;
class Glyph;
class Image;
class Input;
class Label;
class Node;
class Slider;
class TextInputService;
struct KeyboardEvent;
struct PointerEvent;
struct _XdpPortal;
struct _GCancellable;

namespace rossignol {

class DropTarget;
class Player;

// Feeds the playlist rows to the toolkit's virtual list.
class PlaylistAdapter final : public VirtualListAdapter {
public:
  explicit PlaylistAdapter(Player& player) : m_player(player) {}
  std::size_t itemCount() const override;
  std::uint64_t itemKey(std::size_t index) const override;
  std::uint64_t itemRevision(std::size_t index) const override;
  bool itemInteractive(std::size_t) const override { return true; }
  float measureItem(Renderer& renderer, std::size_t index, float width) override;
  std::unique_ptr<Node> createItem() override;
  void bindItem(Renderer& renderer, Node& item, std::size_t index, float width, bool hovered) override;
  void onActivate(std::size_t index) override;

private:
  Player& m_player;
};

class Player {
public:
  Player(WaylandConnection& connection, RenderContext& renderer, TextInputService& textInput, DropTarget& drop,
         std::vector<std::filesystem::path> files);
  ~Player();
  Player(const Player&) = delete;
  Player& operator=(const Player&) = delete;

  bool running() const noexcept { return m_surface.isRunning(); }

private:
  friend class PlaylistAdapter;
  static constexpr float headerHeight = 46.0F;
  static constexpr float rowHeight = 46.0F;

  enum class MenuAction : std::uint8_t {
    AddFiles, AddFolder, SortAlbum, SortTitle, SortPath, Reverse, RemoveMissing, Clear, Spectrum, Folder, Shortcuts
  };

  struct ScanBatch {
    std::uint64_t job = 0;
    std::vector<Track> tracks;
    bool last = false;
    std::size_t total = 0;
  };
  struct ScanJob {
    std::uint64_t id = 0;
    std::vector<std::filesystem::path> inputs;
    bool play = false;
  };
  struct Callback {
    Player* player;
    std::weak_ptr<int> lifetime;
    std::uint64_t generation = 0;
  };

  // player.cpp
  void prepareFrame();
  void pointer(const PointerEvent& event);
  void key(const KeyboardEvent& event);
  void showNotice(std::string text, bool error = false);
  void scheduleSave();
  Session snapshot() const;

  // player_chrome.cpp
  void buildScene();
  void buildHeader();
  void buildNowPlaying();
  void buildPlaylist();
  void buildMenu();
  void buildShortcuts();
  void layoutHeader(float width);
  void layoutNowPlaying(float x, float y, float width, float height, bool wide);
  void layoutPlaylist(float x, float y, float width, float height);
  void layoutSpectrum(float x, float y, float width, float height);
  void setDropHover(bool hover);
  void setMenu(bool open);
  void runMenuAction(MenuAction action);
  void setShortcuts(bool open);
  void syncTransport();
  void syncNowPlaying();
  void syncPosition();
  void tickSpectrum();
  void updateSpectrumTimer();

  // player_list.cpp
  void rebuildView();
  void setFilter(bool open);
  void select(int track, bool reveal);
  void moveSelection(int delta);
  void moveSelected(int delta);
  void removeSelected();
  void clearPlaylist();
  void sortPlaylist(MenuAction how);
  void removeMissing();
  void playlistChanged();
  void reshuffle(bool keepCurrentFirst);
  int peekNext(bool manual) const;
  void queueGapless();
  void playIndex(int track, bool play = true, std::int64_t startMs = 0);
  void playPause();
  void stop();
  void next();
  void previous();
  void seekTo(std::int64_t ms);
  void setVolume(double volume);
  void setMuted(bool muted);
  void setShuffle(bool shuffle);
  void setRepeat(Repeat repeat);
  void trackStarted();
  void publishMpris();

  // player_files.cpp
  void enqueue(std::vector<std::filesystem::path> inputs, bool play);
  void startNextScan();
  void receiveBatch(ScanBatch batch);
  void loadCover();
  void uploadCover();
  bool ensurePortal();
  void choose(bool folder);
  void openFolder();
  void raise();

  WaylandConnection& m_connection;
  RenderContext& m_renderer;
  AnimationManager m_animations;
  std::unique_ptr<Box> m_root;
  ToplevelSurface m_surface;
  InputDispatcher m_input;
  std::shared_ptr<int> m_lifetime = std::make_shared<int>(0);
  std::filesystem::path m_sessionFile = defaultSessionFile();
  Timer m_saveTimer;
  Timer m_positionTimer;
  Timer m_spectrumTimer;
  Timer m_noticeExpiry;

  // Playback
  std::unique_ptr<Engine> m_engine;
  std::unique_ptr<Mpris> m_mpris;
  std::vector<Track> m_tracks;
  std::vector<std::uint64_t> m_keys; // stable row identity per track
  std::uint64_t m_nextKey = 1;
  std::uint64_t m_revision = 1;     // bumps when row visuals change
  int m_current = -1;
  int m_queued = -1;                // gapless candidate handed to the engine
  int m_selected = -1;
  int m_failures = 0;
  double m_volume = 0.8;
  bool m_muted = false;
  bool m_shuffle = false;
  Repeat m_repeat = Repeat::Off;
  bool m_spectrumOn = true;
  std::vector<int> m_order;          // shuffle order of track indices
  std::size_t m_orderPos = 0;
  std::mt19937 m_random{std::random_device{}()};
  std::int64_t m_lastPositionMs = 0;
  bool m_syncing = false;           // suppresses slider callbacks during programmatic updates

  // Playlist view
  std::vector<int> m_view; // track indices shown, after the filter
  std::string m_query;
  PlaylistAdapter m_adapter{*this};
  std::uint64_t m_lastClickTime = 0;
  int m_lastClickTrack = -1;

  // Scanning
  std::deque<ScanJob> m_scanQueue;
  std::uint64_t m_scanJobId = 0;
  std::uint64_t m_activeScan = 0;
  bool m_activeScanPlay = false;
  bool m_activeScanStarted = false;
  std::size_t m_scanAdded = 0;
  std::shared_ptr<std::atomic<bool>> m_scanCancel;
  std::thread m_scanThread;

  // Cover art
  std::uint64_t m_coverGeneration = 0;
  std::optional<Cover> m_readyCover;
  bool m_readyCoverPending = false;
  TextureHandle m_coverTexture;
  std::filesystem::path m_coverFile;
  std::filesystem::path m_coverCache = defaultCoverCacheDir();

  // Spectrum
  std::vector<float> m_magnitudes;
  std::vector<float> m_bars;
  std::vector<Box*> m_barNodes;

  // Chrome
  Box* m_header = nullptr;
  Flex* m_headerLeft = nullptr;
  Flex* m_headerRight = nullptr;
  Label* m_title = nullptr;
  Button* m_filterButton = nullptr;
  Button* m_menuButton = nullptr;

  Box* m_nowPane = nullptr;
  Box* m_coverFrame = nullptr;
  Image* m_cover = nullptr;
  Glyph* m_coverGlyph = nullptr;
  Flex* m_info = nullptr;
  Label* m_trackTitle = nullptr;
  Label* m_trackArtist = nullptr;
  Label* m_trackAlbum = nullptr;
  Label* m_trackFormat = nullptr;
  Node* m_spectrum = nullptr;
  Slider* m_seek = nullptr;
  Label* m_elapsed = nullptr;
  Label* m_remaining = nullptr;
  Flex* m_transport = nullptr;
  Button* m_shuffleButton = nullptr;
  Button* m_previousButton = nullptr;
  Button* m_playButton = nullptr;
  Button* m_nextButton = nullptr;
  Button* m_repeatButton = nullptr;
  Flex* m_volumeRow = nullptr;
  Button* m_muteButton = nullptr;
  Slider* m_volumeSlider = nullptr;

  Box* m_listPane = nullptr;
  Box* m_filterBar = nullptr;
  Flex* m_filterRow = nullptr;
  Input* m_filterInput = nullptr;
  Label* m_filterCount = nullptr;
  VirtualListView* m_list = nullptr;
  Flex* m_empty = nullptr;
  Label* m_emptyText = nullptr;
  Flex* m_footer = nullptr;
  Label* m_footerText = nullptr;
  Box* m_dropZone = nullptr;
  Flex* m_notice = nullptr;
  Label* m_noticeText = nullptr;

  InputArea* m_menuDismiss = nullptr;
  Box* m_menuFrame = nullptr;
  ContextMenuControl* m_menu = nullptr;

  Box* m_shortcutsShade = nullptr;
  Flex* m_shortcuts = nullptr;

  _XdpPortal* m_portal = nullptr;
  _GCancellable* m_portalCancel = nullptr;
};

} // namespace rossignol
