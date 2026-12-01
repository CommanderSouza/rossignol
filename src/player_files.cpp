#include "player.h"

#include "render/core/texture_manager.h"
#include "render/render_context.h"
#include "ui/controls/glyph.h"
#include "ui/controls/image.h"
#include "wayland/wayland_connection.h"

#include <algorithm>
#include <chrono>
#include <format>
#include <gio/gio.h>
#include <libportal/portal.h>

namespace fs = std::filesystem;

namespace rossignol {
namespace {

constexpr auto batchInterval = std::chrono::milliseconds(200);

template <typename Payload> struct Posted {
  Player* player;
  std::weak_ptr<int> lifetime;
  Payload payload;
};

} // namespace

void Player::enqueue(std::vector<fs::path> inputs, bool play) {
  std::erase_if(inputs, [](const fs::path& path) { return path.empty(); });
  if (inputs.empty()) {
    return;
  }
  for (auto& input : inputs) {
    std::error_code error;
    auto absolute = fs::absolute(input, error);
    if (!error) {
      input = std::move(absolute);
    }
  }
  m_scanQueue.push_back({.id = ++m_scanJobId, .inputs = std::move(inputs), .play = play});
  startNextScan();
}

void Player::startNextScan() {
  if (m_activeScan != 0 || m_scanQueue.empty()) {
    return;
  }
  if (m_scanThread.joinable()) {
    m_scanThread.join();
  }
  auto job = std::move(m_scanQueue.front());
  m_scanQueue.pop_front();
  m_activeScan = job.id;
  m_activeScanPlay = job.play;
  m_activeScanStarted = false;
  m_scanAdded = 0;
  m_scanCancel = std::make_shared<std::atomic<bool>>(false);
  rebuildView();
  m_scanThread = std::thread([this, job = std::move(job), cancel = m_scanCancel,
                              lifetime = std::weak_ptr<int>(m_lifetime)] {
    const auto deliver = [this, &lifetime](ScanBatch batch) {
      auto* posted = new Posted<ScanBatch>{this, lifetime, std::move(batch)};
      g_idle_add_full(G_PRIORITY_DEFAULT, +[](gpointer data) -> gboolean {
        const std::unique_ptr<Posted<ScanBatch>> message(static_cast<Posted<ScanBatch>*>(data));
        if (!message->lifetime.expired()) {
          message->player->receiveBatch(std::move(message->payload));
        }
        return G_SOURCE_REMOVE;
      }, posted, nullptr);
    };
    const auto files = collectAudioFiles(job.inputs, cancel.get());
    ScanBatch batch{.job = job.id, .total = files.size()};
    auto last = std::chrono::steady_clock::now();
    for (const auto& file : files) {
      if (cancel->load()) {
        return;
      }
      batch.tracks.push_back(readTrack(file));
      if (std::chrono::steady_clock::now() - last >= batchInterval) {
        deliver(ScanBatch{.job = job.id, .tracks = std::exchange(batch.tracks, {}), .total = files.size()});
        last = std::chrono::steady_clock::now();
      }
    }
    batch.last = true;
    deliver(std::move(batch));
  });
}

void Player::receiveBatch(ScanBatch batch) {
  if (batch.job != m_activeScan) {
    return;
  }
  const int first = static_cast<int>(m_tracks.size());
  const auto room = Session::maxTracks > m_tracks.size() ? Session::maxTracks - m_tracks.size() : 0;
  if (batch.tracks.size() > room) {
    batch.tracks.resize(room);
  }
  for (auto& track : batch.tracks) {
    m_tracks.push_back(std::move(track));
    m_keys.push_back(m_nextKey++);
  }
  const int added = static_cast<int>(m_tracks.size()) - first;
  m_scanAdded += static_cast<std::size_t>(added);
  // New tracks join the part of the shuffle order that has not been played yet.
  for (int i = first; i < first + added; ++i) {
    const auto start = std::min(m_order.size(), m_orderPos + 1);
    std::uniform_int_distribution<std::size_t> spot(start, m_order.size());
    m_order.insert(m_order.begin() + static_cast<std::ptrdiff_t>(spot(m_random)), i);
  }
  if (batch.last) {
    m_activeScan = 0;
    if (m_scanAdded == 0) {
      showNotice("No audio files were found.", true);
    } else if (m_scanAdded > 1) {
      showNotice(std::format("Added {} tracks.", m_scanAdded));
    }
  }
  playlistChanged();
  if (m_activeScanPlay && !m_activeScanStarted && added > 0) {
    m_activeScanStarted = true;
    playIndex(first);
    select(first, true);
  }
  if (batch.last) {
    startNextScan();
  }
}

void Player::loadCover() {
  const auto generation = ++m_coverGeneration;
  if (m_current < 0 || m_current >= static_cast<int>(m_tracks.size())) {
    m_readyCover = Cover{};
    m_readyCoverPending = true;
    m_coverFile.clear();
    m_surface.requestLayout();
    return;
  }
  struct Result {
    std::uint64_t generation;
    Cover cover;
  };
  std::thread([this, generation, path = fs::path(m_tracks[static_cast<std::size_t>(m_current)].path),
               cache = m_coverCache, lifetime = std::weak_ptr<int>(m_lifetime)] {
    auto* posted = new Posted<Result>{this, lifetime, Result{generation, rossignol::loadCover(path, cache)}};
    g_idle_add_full(G_PRIORITY_DEFAULT, +[](gpointer data) -> gboolean {
      const std::unique_ptr<Posted<Result>> message(static_cast<Posted<Result>*>(data));
      if (message->lifetime.expired()) {
        return G_SOURCE_REMOVE;
      }
      auto& player = *message->player;
      if (message->payload.generation == player.m_coverGeneration) {
        player.m_coverFile = message->payload.cover.file;
        player.m_readyCover = std::move(message->payload.cover);
        player.m_readyCoverPending = true;
        player.publishMpris();
        player.m_surface.requestLayout();
      }
      return G_SOURCE_REMOVE;
    }, posted, nullptr);
  }).detach();
}

void Player::uploadCover() {
  if (!m_readyCoverPending) {
    return;
  }
  m_readyCoverPending = false;
  if (!m_renderer.makeCurrent(m_surface.renderTarget())) {
    return;
  }
  auto& textures = m_renderer.textureManager();
  auto& renderer = m_surface.renderTarget().renderer();
  auto previous = m_coverTexture;
  m_coverTexture = {};
  if (m_readyCover && m_readyCover->valid()) {
    m_coverTexture = textures.loadFromRgba(m_readyCover->rgba.data(), m_readyCover->width, m_readyCover->height, true);
  }
  m_readyCover.reset();
  if (m_coverTexture.valid()) {
    m_cover->setExternalTexture(renderer, m_coverTexture);
    m_cover->setVisible(true);
    m_coverGlyph->setVisible(false);
  } else {
    m_cover->clear(renderer);
    m_cover->setVisible(false);
    m_coverGlyph->setVisible(true);
  }
  if (previous.valid()) {
    textures.unload(previous);
  }
}

bool Player::ensurePortal() {
  if (!m_portal) {
    GError* error = nullptr;
    m_portal = xdp_portal_initable_new(&error);
    if (!m_portal) {
      showNotice(error ? error->message : "The desktop portal is unavailable.", true);
      g_clear_error(&error);
    }
  }
  return m_portal != nullptr;
}

void Player::choose(bool folder) {
  if (m_portalCancel || !ensurePortal()) {
    return;
  }
  m_portalCancel = g_cancellable_new();
  GVariant* filterList = nullptr;
  if (!folder) {
    GVariantBuilder filters;
    GVariantBuilder rules;
    g_variant_builder_init(&filters, G_VARIANT_TYPE("a(sa(us))"));
    g_variant_builder_init(&rules, G_VARIANT_TYPE("a(us)"));
    g_variant_builder_add(&rules, "(us)", 1, "audio/*");
    g_variant_builder_add(&filters, "(s@a(us))", "Audio files", g_variant_builder_end(&rules));
    filterList = g_variant_ref_sink(g_variant_builder_end(&filters));
  }
  const auto flags = static_cast<XdpOpenFileFlags>(XDP_OPEN_FILE_FLAG_MULTIPLE
                                                   | (folder ? XDP_OPEN_FILE_FLAG_DIRECTORY : 0));
  xdp_portal_open_file(m_portal, nullptr, folder ? "Add Folder" : "Add Files", filterList, nullptr, nullptr, flags,
                       m_portalCancel, +[](GObject* source, GAsyncResult* result, gpointer data) {
    const std::unique_ptr<Callback> callback(static_cast<Callback*>(data));
    GError* error = nullptr;
    const std::unique_ptr<GVariant, decltype(&g_variant_unref)> selection(
        xdp_portal_open_file_finish(XDP_PORTAL(source), result, &error), g_variant_unref);
    if (callback->lifetime.expired()) {
      g_clear_error(&error);
      return;
    }
    auto& player = *callback->player;
    g_clear_object(&player.m_portalCancel);
    if (!selection) {
      if (error && !g_error_matches(error, G_IO_ERROR, G_IO_ERROR_CANCELLED)) {
        player.showNotice(error->message, true);
      }
      g_clear_error(&error);
      return;
    }
    std::vector<fs::path> paths;
    const char** uris = nullptr;
    if (g_variant_lookup(selection.get(), "uris", "^a&s", &uris) && uris) {
      for (auto** uri = uris; *uri; ++uri) {
        const std::unique_ptr<char, decltype(&g_free)> path(g_filename_from_uri(*uri, nullptr, nullptr), g_free);
        if (path) {
          paths.emplace_back(path.get());
        }
      }
    }
    g_free(static_cast<gpointer>(uris));
    if (paths.empty()) {
      player.showNotice("Choose files on this computer.", true);
      return;
    }
    const bool idle = player.m_tracks.empty() && player.m_activeScan == 0;
    player.enqueue(std::move(paths), idle);
  }, new Callback{this, m_lifetime});
  if (filterList) {
    g_variant_unref(filterList);
  }
}

void Player::openFolder() {
  if (m_current < 0 || m_current >= static_cast<int>(m_tracks.size())) {
    return;
  }
  auto* folder = g_file_new_for_path(fs::path(m_tracks[static_cast<std::size_t>(m_current)].path).parent_path().c_str());
  const std::unique_ptr<char, decltype(&g_free)> uri(g_file_get_uri(folder), g_free);
  g_object_unref(folder);
  g_app_info_launch_default_for_uri_async(uri.get(), nullptr, nullptr,
                                          +[](GObject*, GAsyncResult* result, gpointer data) {
    const std::unique_ptr<Callback> callback(static_cast<Callback*>(data));
    GError* error = nullptr;
    if (!g_app_info_launch_default_for_uri_finish(result, &error) && !callback->lifetime.expired()) {
      callback->player->showNotice(std::format("Could not open the folder: {}", error->message), true);
    }
    g_clear_error(&error);
  }, new Callback{this, m_lifetime});
}

void Player::raise() {
  m_connection.activateSurface(m_surface.wlSurface());
}

} // namespace rossignol
