#include "player.h"

#include "ui/builders.h"
#include "wayland/wayland_connection.h"

#include <algorithm>
#include <cctype>
#include <format>
#include <glib.h>
#include <numeric>

namespace fs = std::filesystem;

namespace rossignol {
namespace {

constexpr std::int64_t doubleClickUs = 400000;
constexpr std::int64_t restartThresholdMs = 3000;

class PlaylistRow final : public Flex {
public:
  PlaylistRow() {
    setDirection(FlexDirection::Horizontal);
    setAlign(FlexAlign::Center);
    setGap(Style::spaceMd);
    setPadding(0.0F, Style::spaceMd);
    setStyleRadius(Style::radiusMd);
    auto lead = ui::node({.width = 28.0F, .height = 20.0F});
    m_lead = lead.get();
    lead->addChild(ui::label({.out = &number, .fontSize = Style::fontSizeCaption,
                              .color = colorSpecFromRole(ColorRole::OnSurfaceVariant), .width = 28.0F,
                              .maxLines = 1, .textAlign = TextAlign::End}));
    lead->addChild(ui::glyph({.out = &glyph, .glyph = "player-play-filled", .glyphSize = 16.0F,
                              .color = colorSpecFromRole(ColorRole::Primary), .visible = false}));
    addChild(std::move(lead));
    addChild(ui::column({.align = FlexAlign::Stretch, .gap = 0.0F, .flexGrow = 1.0F},
                        ui::label({.out = &title, .fontSize = Style::fontSizeBody, .maxLines = 1,
                                   .ellipsize = TextEllipsize::End}),
                        ui::label({.out = &subtitle, .fontSize = Style::fontSizeCaption,
                                   .color = colorSpecFromRole(ColorRole::OnSurfaceVariant), .maxLines = 1,
                                   .ellipsize = TextEllipsize::End})));
    addChild(ui::label({.out = &duration, .fontSize = Style::fontSizeCaption, .fontFeatures = "tnum",
                        .color = colorSpecFromRole(ColorRole::OnSurfaceVariant), .maxLines = 1,
                        .textAlign = TextAlign::End}));
  }

  void placeGlyph(Renderer& renderer) {
    const auto size = static_cast<Node*>(glyph)->measure(renderer, {});
    glyph->arrange(renderer, {28.0F - size.width, (20.0F - size.height) / 2, size.width, size.height});
    const auto text = static_cast<Node*>(number)->measure(renderer, {.maxWidth = 28.0F});
    number->arrange(renderer, {0.0F, (20.0F - text.height) / 2, 28.0F, text.height});
  }

  Label* number = nullptr;
  Glyph* glyph = nullptr;
  Label* title = nullptr;
  Label* subtitle = nullptr;
  Label* duration = nullptr;

private:
  Node* m_lead = nullptr;
};

std::string folded(std::string_view text) {
  std::string out(text);
  std::ranges::transform(out, out.begin(), [](unsigned char c) { return static_cast<char>(std::tolower(c)); });
  return out;
}

bool matches(const Track& track, const std::vector<std::string>& words) {
  const auto haystack = folded(std::format("{} {} {} {} {}", track.displayTitle(), track.artist, track.albumArtist,
                                           track.album, fs::path(track.path).filename().string()));
  return std::ranges::all_of(words, [&haystack](const std::string& word) {
    return haystack.find(word) != std::string::npos;
  });
}

} // namespace

// ── Adapter ──────────────────────────────────────────────────────────────────

std::size_t PlaylistAdapter::itemCount() const {
  return m_player.m_view.size();
}

std::uint64_t PlaylistAdapter::itemKey(std::size_t index) const {
  return m_player.m_keys[static_cast<std::size_t>(m_player.m_view[index])];
}

std::uint64_t PlaylistAdapter::itemRevision(std::size_t) const {
  return m_player.m_revision;
}

float PlaylistAdapter::measureItem(Renderer&, std::size_t, float) {
  return Player::rowHeight;
}

std::unique_ptr<Node> PlaylistAdapter::createItem() {
  return std::make_unique<PlaylistRow>();
}

void PlaylistAdapter::bindItem(Renderer& renderer, Node& item, std::size_t index, float, bool hovered) {
  auto& row = static_cast<PlaylistRow&>(item);
  const int trackIndex = m_player.m_view[index];
  const auto& track = m_player.m_tracks[static_cast<std::size_t>(trackIndex)];
  const bool current = trackIndex == m_player.m_current;
  const bool selected = trackIndex == m_player.m_selected;
  row.setFill(selected  ? colorSpecFromRole(ColorRole::SecondaryContainer)
              : hovered ? colorSpecFromRole(ColorRole::Hover, 0.35F)
                        : clearColorSpec());
  const auto text = selected ? ColorRole::OnSecondaryContainer : ColorRole::OnSurface;
  row.title->setText(track.displayTitle());
  row.title->setColor(colorSpecFromRole(current ? ColorRole::Primary : text));
  row.title->setFontWeight(current ? FontWeight::SemiBold : FontWeight::Normal);
  std::string subtitle = track.displayArtist();
  if (!track.album.empty()) {
    subtitle += subtitle.empty() ? track.album : " — " + track.album;
  }
  row.subtitle->setText(subtitle.empty() ? fs::path(track.path).parent_path().filename().string() : subtitle);
  row.duration->setText(track.durationMs > 0 ? formatDuration(track.durationMs) : std::string{});
  row.number->setText(std::to_string(trackIndex + 1));
  row.number->setVisible(!current);
  row.glyph->setVisible(current);
  if (current) {
    const bool playing = m_player.m_engine->state() == Engine::State::Playing;
    row.glyph->setGlyph(playing ? "player-play-filled" : "player-pause-filled");
  }
  row.placeGlyph(renderer);
}

void PlaylistAdapter::onActivate(std::size_t index) {
  if (index >= m_player.m_view.size()) {
    return;
  }
  const int track = m_player.m_view[index];
  const auto now = static_cast<std::uint64_t>(g_get_monotonic_time());
  if (m_player.m_lastClickTrack == track && now - m_player.m_lastClickTime < doubleClickUs) {
    m_player.m_lastClickTrack = -1;
    m_player.playIndex(track);
    return;
  }
  m_player.m_lastClickTrack = track;
  m_player.m_lastClickTime = now;
  m_player.select(track, false);
}

// ── View and selection ───────────────────────────────────────────────────────

void Player::rebuildView() {
  m_view.clear();
  std::vector<std::string> words;
  for (std::size_t start = 0; start < m_query.size();) {
    const auto end = m_query.find(' ', start);
    const auto word = m_query.substr(start, end == std::string::npos ? std::string::npos : end - start);
    if (!word.empty()) {
      words.push_back(folded(word));
    }
    start = end == std::string::npos ? m_query.size() : end + 1;
  }
  for (int i = 0; i < static_cast<int>(m_tracks.size()); ++i) {
    if (words.empty() || matches(m_tracks[static_cast<std::size_t>(i)], words)) {
      m_view.push_back(i);
    }
  }
  ++m_revision;
  m_list->notifyDataChanged();
  m_filterCount->setText(words.empty() ? std::string{} : std::format("{} of {}", m_view.size(), m_tracks.size()));

  std::int64_t total = 0;
  for (const auto& track : m_tracks) {
    total += track.durationMs;
  }
  std::string footer = m_tracks.empty() ? std::string("Empty playlist")
                       : m_tracks.size() == 1 ? std::string("1 track")
                                              : std::format("{} tracks", m_tracks.size());
  if (total > 0) {
    footer += std::format(" · {}", formatDuration(total));
  }
  if (m_activeScan != 0) {
    footer += std::format(" · adding {}…", m_scanAdded);
  }
  m_footerText->setText(footer);
  m_empty->setVisible(m_view.empty());
  m_emptyText->setText(m_tracks.empty()
                           ? "Your playlist is empty.\nAdd files or a folder, or open music from Luciole."
                           : "No tracks match the filter.");
  m_empty->children().back()->setVisible(m_tracks.empty());
  m_surface.requestLayout();
}

void Player::setFilter(bool open) {
  m_filterBar->setVisible(open);
  if (open) {
    m_input.setFocus(m_filterInput->inputArea());
    m_filterInput->selectAll();
  } else {
    m_input.setFocus(nullptr);
    if (!m_query.empty()) {
      m_query.clear();
      m_filterInput->setValue("");
      rebuildView();
    }
    select(m_selected, true);
  }
  syncTransport();
  m_surface.requestLayout();
}

void Player::select(int track, bool reveal) {
  if (track < 0 || track >= static_cast<int>(m_tracks.size())) {
    return;
  }
  m_selected = track;
  ++m_revision;
  m_list->notifyDataChanged();
  if (reveal) {
    if (const auto it = std::ranges::find(m_view, track); it != m_view.end()) {
      m_list->scrollToIndex(static_cast<std::size_t>(it - m_view.begin()));
    }
  }
  m_surface.requestLayout();
}

void Player::moveSelection(int delta) {
  if (m_view.empty()) {
    return;
  }
  const auto it = std::ranges::find(m_view, m_selected);
  int position = it == m_view.end() ? (delta > 0 ? -1 : static_cast<int>(m_view.size()))
                                    : static_cast<int>(it - m_view.begin());
  position = std::clamp(position + delta, 0, static_cast<int>(m_view.size()) - 1);
  select(m_view[static_cast<std::size_t>(position)], true);
}

// ── Playlist edits ───────────────────────────────────────────────────────────

void Player::playlistChanged() {
  m_order.erase(std::remove_if(m_order.begin(), m_order.end(),
                               [this](int index) { return index >= static_cast<int>(m_tracks.size()); }),
                m_order.end());
  rebuildView();
  queueGapless();
  syncTransport();
  syncNowPlaying();
  syncPosition();
  publishMpris();
  scheduleSave();
}

void Player::moveSelected(int delta) {
  if (!m_query.empty() || m_selected < 0) {
    return; // moving inside a filtered view would be ambiguous
  }
  const int target = m_selected + delta;
  if (target < 0 || target >= static_cast<int>(m_tracks.size())) {
    return;
  }
  std::swap(m_tracks[static_cast<std::size_t>(m_selected)], m_tracks[static_cast<std::size_t>(target)]);
  std::swap(m_keys[static_cast<std::size_t>(m_selected)], m_keys[static_cast<std::size_t>(target)]);
  const auto remap = [&](int index) {
    return index == m_selected ? target : index == target ? m_selected : index;
  };
  m_current = remap(m_current);
  m_queued = remap(m_queued);
  for (auto& index : m_order) {
    index = remap(index);
  }
  m_selected = target;
  playlistChanged();
  select(target, true);
}

void Player::removeSelected() {
  if (m_selected < 0 || m_selected >= static_cast<int>(m_tracks.size())) {
    return;
  }
  const int removed = m_selected;
  const auto viewIt = std::ranges::find(m_view, removed);
  const auto viewPos = viewIt == m_view.end() ? 0 : viewIt - m_view.begin();
  if (removed == m_current) {
    m_engine->stop();
    m_current = -1;
    m_lastPositionMs = 0;
    loadCover();
  } else if (m_current > removed) {
    --m_current;
  }
  m_tracks.erase(m_tracks.begin() + removed);
  m_keys.erase(m_keys.begin() + removed);
  const auto orderIt = std::ranges::find(m_order, removed);
  if (orderIt != m_order.end()) {
    if (static_cast<std::size_t>(orderIt - m_order.begin()) < m_orderPos) {
      --m_orderPos;
    }
    m_order.erase(orderIt);
  }
  for (auto& index : m_order) {
    if (index > removed) {
      --index;
    }
  }
  m_orderPos = std::min(m_orderPos, m_order.empty() ? 0 : m_order.size() - 1);
  m_queued = -1;
  m_selected = -1;
  playlistChanged();
  if (!m_view.empty()) {
    select(m_view[std::min(static_cast<std::size_t>(viewPos), m_view.size() - 1)], true);
  }
}

void Player::clearPlaylist() {
  m_engine->stop();
  m_tracks.clear();
  m_keys.clear();
  m_order.clear();
  m_orderPos = 0;
  m_current = -1;
  m_queued = -1;
  m_selected = -1;
  m_lastPositionMs = 0;
  loadCover();
  playlistChanged();
}

void Player::sortPlaylist(MenuAction how) {
  if (m_tracks.empty()) {
    return;
  }
  // Sort indices so the current track, selection and keys follow their tracks.
  std::vector<int> order(m_tracks.size());
  std::iota(order.begin(), order.end(), 0);
  if (how == MenuAction::Reverse) {
    std::ranges::reverse(order);
  } else if (how == MenuAction::SortAlbum) {
    std::ranges::stable_sort(order, [this](int a, int b) {
      return albumLess(m_tracks[static_cast<std::size_t>(a)], m_tracks[static_cast<std::size_t>(b)]);
    });
  } else {
    std::ranges::stable_sort(order, [this, how](int a, int b) {
      const auto& ta = m_tracks[static_cast<std::size_t>(a)];
      const auto& tb = m_tracks[static_cast<std::size_t>(b)];
      if (how == MenuAction::SortTitle) {
        return naturalLess(ta.displayTitle(), tb.displayTitle());
      }
      return naturalLess(fs::path(ta.path).filename().string(), fs::path(tb.path).filename().string());
    });
  }
  std::vector<int> newIndex(order.size());
  std::vector<Track> tracks;
  std::vector<std::uint64_t> keys;
  tracks.reserve(order.size());
  keys.reserve(order.size());
  for (std::size_t i = 0; i < order.size(); ++i) {
    newIndex[static_cast<std::size_t>(order[i])] = static_cast<int>(i);
    tracks.push_back(std::move(m_tracks[static_cast<std::size_t>(order[i])]));
    keys.push_back(m_keys[static_cast<std::size_t>(order[i])]);
  }
  m_tracks = std::move(tracks);
  m_keys = std::move(keys);
  const auto remap = [&newIndex](int index) { return index < 0 ? index : newIndex[static_cast<std::size_t>(index)]; };
  m_current = remap(m_current);
  m_selected = remap(m_selected);
  m_queued = -1;
  for (auto& index : m_order) {
    index = remap(index);
  }
  playlistChanged();
  select(m_current >= 0 ? m_current : 0, true);
}

void Player::removeMissing() {
  std::size_t removed = 0;
  for (int i = static_cast<int>(m_tracks.size()) - 1; i >= 0; --i) {
    std::error_code error;
    if (!fs::is_regular_file(m_tracks[static_cast<std::size_t>(i)].path, error)) {
      m_selected = i;
      removeSelected();
      ++removed;
    }
  }
  showNotice(removed == 0 ? std::string("No missing files.")
                          : std::format("Removed {} missing file{}.", removed, removed == 1 ? "" : "s"));
}

// ── Order ────────────────────────────────────────────────────────────────────

void Player::reshuffle(bool keepCurrentFirst) {
  m_order.resize(m_tracks.size());
  std::iota(m_order.begin(), m_order.end(), 0);
  std::ranges::shuffle(m_order, m_random);
  m_orderPos = 0;
  if (keepCurrentFirst && m_current >= 0) {
    if (const auto it = std::ranges::find(m_order, m_current); it != m_order.end()) {
      std::iter_swap(m_order.begin(), it);
    }
  }
}

int Player::peekNext(bool manual) const {
  const int count = static_cast<int>(m_tracks.size());
  if (count == 0) {
    return -1;
  }
  if (m_current < 0) {
    return m_shuffle && !m_order.empty() ? m_order.front() : 0;
  }
  if (m_repeat == Repeat::One && !manual) {
    return m_current;
  }
  if (m_shuffle) {
    if (m_orderPos + 1 < m_order.size()) {
      return m_order[m_orderPos + 1];
    }
    // Wrapping reshuffles; report "some track" and let the caller reshuffle.
    return m_repeat == Repeat::All || manual ? m_order.empty() ? -1 : m_order.front() : -1;
  }
  if (m_current + 1 < count) {
    return m_current + 1;
  }
  return m_repeat == Repeat::All ? 0 : -1;
}

void Player::queueGapless() {
  int following = -1;
  if (m_current >= 0 && m_engine->loaded()) {
    following = peekNext(false);
    // A reshuffle at the wrap is not predictable here; that transition is not gapless.
    if (m_shuffle && following != m_current && m_orderPos + 1 >= m_order.size()) {
      following = -1;
    }
  }
  m_queued = following;
  m_engine->setNext(following >= 0 ? m_tracks[static_cast<std::size_t>(following)].path : std::string{});
}

// ── Transport ────────────────────────────────────────────────────────────────

void Player::playIndex(int track, bool play, std::int64_t startMs) {
  if (track < 0 || track >= static_cast<int>(m_tracks.size())) {
    return;
  }
  if (m_shuffle) {
    if (const auto it = std::ranges::find(m_order, track); it != m_order.end()) {
      m_orderPos = static_cast<std::size_t>(it - m_order.begin());
    }
  }
  m_current = track;
  m_lastPositionMs = startMs;
  m_engine->load(m_tracks[static_cast<std::size_t>(track)].path, play, startMs);
  trackStarted();
}

void Player::trackStarted() {
  queueGapless();
  loadCover();
  syncNowPlaying();
  syncTransport();
  syncPosition();
  ++m_revision;
  m_list->notifyDataChanged();
  publishMpris();
  scheduleSave();
}

void Player::playPause() {
  switch (m_engine->state()) {
  case Engine::State::Playing: m_engine->pause(); break;
  case Engine::State::Paused: m_engine->play(); break;
  case Engine::State::Stopped:
    if (m_current >= 0 && m_current < static_cast<int>(m_tracks.size())) {
      playIndex(m_current, true, m_lastPositionMs);
    } else if (m_selected >= 0) {
      playIndex(m_selected);
    } else if (const int first = peekNext(true); first >= 0) {
      playIndex(first);
    }
    break;
  }
}

void Player::stop() {
  m_engine->stop();
  m_lastPositionMs = 0;
  syncPosition();
  publishMpris();
}

void Player::next() {
  int following = peekNext(true);
  if (following < 0) {
    return;
  }
  if (m_shuffle) {
    if (m_orderPos + 1 < m_order.size()) {
      ++m_orderPos;
    } else {
      reshuffle(false);
      following = m_order.front();
    }
  }
  playIndex(following);
}

void Player::previous() {
  if (m_tracks.empty()) {
    return;
  }
  if (m_current >= 0 && m_engine->positionMs() > restartThresholdMs) {
    seekTo(0);
    return;
  }
  int target = m_current;
  if (m_shuffle) {
    if (m_orderPos > 0) {
      --m_orderPos;
      target = m_order[m_orderPos];
    }
  } else if (m_current > 0) {
    target = m_current - 1;
  } else if (m_repeat == Repeat::All) {
    target = static_cast<int>(m_tracks.size()) - 1;
  }
  playIndex(std::max(0, target));
}

void Player::seekTo(std::int64_t ms) {
  if (!m_engine->loaded()) {
    if (m_current >= 0) {
      m_lastPositionMs = std::max<std::int64_t>(0, ms);
      syncPosition();
    }
    return;
  }
  std::int64_t duration = m_engine->durationMs();
  if (duration <= 0 && m_current >= 0) {
    duration = m_tracks[static_cast<std::size_t>(m_current)].durationMs;
  }
  ms = std::clamp<std::int64_t>(ms, 0, std::max<std::int64_t>(0, duration - 250));
  m_engine->seek(ms);
  m_lastPositionMs = ms;
  m_mpris->seeked(ms * 1000);
  syncPosition();
}

void Player::setVolume(double volume) {
  m_volume = std::clamp(volume, 0.0, 1.0);
  m_engine->setVolume(m_volume);
  if (m_muted && m_volume > 0.0) {
    m_muted = false;
    m_engine->setMuted(false);
  }
  syncTransport();
  publishMpris();
  scheduleSave();
  m_surface.requestLayout();
}

void Player::setMuted(bool muted) {
  m_muted = muted;
  m_engine->setMuted(muted);
  syncTransport();
  publishMpris();
  scheduleSave();
  m_surface.requestLayout();
}

void Player::setShuffle(bool shuffle) {
  m_shuffle = shuffle;
  reshuffle(true);
  queueGapless();
  syncTransport();
  publishMpris();
  scheduleSave();
  showNotice(shuffle ? "Shuffle on" : "Shuffle off");
}

void Player::setRepeat(Repeat repeat) {
  m_repeat = repeat;
  queueGapless();
  syncTransport();
  publishMpris();
  scheduleSave();
  showNotice(repeat == Repeat::Off ? "Repeat off" : repeat == Repeat::All ? "Repeat playlist" : "Repeat track");
}

void Player::publishMpris() {
  MprisState state;
  switch (m_engine->state()) {
  case Engine::State::Playing: state.status = "Playing"; break;
  case Engine::State::Paused: state.status = "Paused"; break;
  case Engine::State::Stopped: state.status = "Stopped"; break;
  }
  state.loop = m_repeat == Repeat::One ? "Track" : m_repeat == Repeat::All ? "Playlist" : "None";
  state.shuffle = m_shuffle;
  state.volume = m_muted ? 0.0 : m_volume;
  state.canPlay = !m_tracks.empty();
  state.canNext = !m_tracks.empty();
  state.canPrevious = !m_tracks.empty();
  state.canSeek = m_engine->loaded();
  if (m_current >= 0 && m_current < static_cast<int>(m_tracks.size())) {
    const auto& track = m_tracks[static_cast<std::size_t>(m_current)];
    state.trackId = static_cast<int>(m_keys[static_cast<std::size_t>(m_current)]);
    state.title = track.displayTitle();
    state.artist = track.displayArtist();
    state.album = track.album;
    state.albumArtist = track.albumArtist;
    state.genre = track.genre;
    state.trackNumber = track.number;
    const auto duration = m_engine->durationMs();
    state.lengthUs = (duration > 0 ? duration : track.durationMs) * 1000;
    const std::unique_ptr<char, decltype(&g_free)> uri(g_filename_to_uri(track.path.c_str(), nullptr, nullptr),
                                                       g_free);
    state.url = uri ? uri.get() : "";
    if (!m_coverFile.empty()) {
      const std::unique_ptr<char, decltype(&g_free)> art(g_filename_to_uri(m_coverFile.c_str(), nullptr, nullptr),
                                                         g_free);
      state.artUrl = art ? art.get() : "";
    }
  }
  m_mpris->publish(state);
}

} // namespace rossignol
