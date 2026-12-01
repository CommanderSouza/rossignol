#include "engine.h"

#include <gst/audio/streamvolume.h>
#include <gst/gst.h>

#include <algorithm>
#include <memory>
#include <stdexcept>
#include <utility>

namespace rossignol {
namespace {

constexpr int spectrumThreshold = -80;
constexpr std::uint64_t spectrumInterval = GST_SECOND / 30;
constexpr std::size_t maxQueuedFrames = 64;

std::string fileUri(const std::string& path) {
  const std::unique_ptr<char, decltype(&g_free)> uri(g_filename_to_uri(path.c_str(), nullptr, nullptr), g_free);
  return uri ? uri.get() : std::string{};
}

} // namespace

Engine::Engine(Callbacks callbacks) : m_callbacks(std::move(callbacks)) {
  m_playbin = gst_element_factory_make("playbin3", "player");
  if (!m_playbin) {
    m_playbin = gst_element_factory_make("playbin", "player");
  }
  if (!m_playbin) {
    throw std::runtime_error("GStreamer playbin is missing (install gst-plugins-base)");
  }
  gst_object_ref_sink(m_playbin);
  // Audio only: never open a video window for files with embedded video or cover streams.
  guint flags = 0;
  g_object_get(m_playbin, "flags", &flags, nullptr);
  flags &= ~((1U << 0) | (1U << 2)); // GST_PLAY_FLAG_VIDEO | GST_PLAY_FLAG_TEXT
  g_object_set(m_playbin, "flags", flags, nullptr);

  m_spectrum = gst_element_factory_make("spectrum", "spectrum");
  if (m_spectrum) {
    g_object_set(m_spectrum, "bands", static_cast<guint>(spectrumBands), "threshold", spectrumThreshold,
                 "interval", static_cast<guint64>(spectrumInterval), "post-messages", TRUE, "message-phase",
                 FALSE, "multi-channel", FALSE, nullptr);
    g_object_set(m_playbin, "audio-filter", m_spectrum, nullptr);
  }
  g_signal_connect(m_playbin, "about-to-finish", G_CALLBACK(+[](GstElement* playbin, gpointer data) {
                     aboutToFinish(playbin, data);
                   }),
                   this);
  auto* bus = gst_element_get_bus(m_playbin);
  m_busWatch = gst_bus_add_watch(bus, reinterpret_cast<GstBusFunc>(&Engine::busWatch), this);
  gst_object_unref(bus);
}

Engine::~Engine() {
  if (m_busWatch) {
    g_source_remove(m_busWatch);
  }
  gst_element_set_state(m_playbin, GST_STATE_NULL);
  gst_object_unref(m_playbin);
}

int Engine::busWatch(GstBus*, GstMessage* message, void* data) {
  static_cast<Engine*>(data)->handle(message);
  return G_SOURCE_CONTINUE;
}

void Engine::aboutToFinish(GstElement* playbin, void* data) {
  auto& engine = *static_cast<Engine*>(data);
  const std::lock_guard lock(engine.m_nextMutex);
  if (engine.m_nextUri.empty()) {
    return;
  }
  g_object_set(playbin, "uri", engine.m_nextUri.c_str(), nullptr);
  engine.m_nextUri.clear();
  engine.m_armedPath = std::exchange(engine.m_nextPath, {});
  engine.m_gaplessArmed = true;
}

void Engine::handle(GstMessage* message) {
  switch (GST_MESSAGE_TYPE(message)) {
  case GST_MESSAGE_EOS:
    gst_element_set_state(m_playbin, GST_STATE_READY);
    m_loaded = false;
    m_frames.clear();
    setState(State::Stopped);
    if (m_callbacks.ended) {
      m_callbacks.ended();
    }
    break;
  case GST_MESSAGE_ERROR: {
    GError* error = nullptr;
    gchar* debug = nullptr;
    gst_message_parse_error(message, &error, &debug);
    const std::string text = error ? error->message : "Playback failed.";
    if (debug) {
      g_debug("%s", debug);
    }
    g_clear_error(&error);
    g_free(debug);
    gst_element_set_state(m_playbin, GST_STATE_READY);
    m_loaded = false;
    m_frames.clear();
    setState(State::Stopped);
    if (m_callbacks.error) {
      m_callbacks.error(text);
    }
    break;
  }
  case GST_MESSAGE_STREAM_START: {
    bool gapless = false;
    std::string path;
    {
      const std::lock_guard lock(m_nextMutex);
      gapless = std::exchange(m_gaplessArmed, false);
      path = std::exchange(m_armedPath, {});
    }
    if (gapless && m_callbacks.gaplessAdvance) {
      m_callbacks.gaplessAdvance(path);
    }
    break;
  }
  case GST_MESSAGE_ASYNC_DONE:
    if (m_pendingSeekMs >= 0) {
      const auto target = std::exchange(m_pendingSeekMs, -1);
      gst_element_seek_simple(m_playbin, GST_FORMAT_TIME,
                              static_cast<GstSeekFlags>(GST_SEEK_FLAG_FLUSH | GST_SEEK_FLAG_ACCURATE),
                              target * GST_MSECOND);
    }
    break;
  case GST_MESSAGE_STATE_CHANGED:
    if (GST_MESSAGE_SRC(message) == GST_OBJECT(m_playbin)) {
      GstState state = GST_STATE_NULL;
      gst_message_parse_state_changed(message, nullptr, &state, nullptr);
      if (state == GST_STATE_PLAYING) {
        setState(State::Playing);
      } else if (state == GST_STATE_PAUSED && m_loaded && !m_wantPlaying) {
        // A flushing seek passes through PAUSED; only report a pause the user asked for.
        setState(State::Paused);
      }
    }
    break;
  case GST_MESSAGE_ELEMENT: {
    const auto* structure = gst_message_get_structure(message);
    if (!structure || !gst_structure_has_name(structure, "spectrum")) {
      break;
    }
    const auto* values = gst_structure_get_value(structure, "magnitude");
    GstClockTime endTime = 0;
    if (!values || !gst_structure_get_clock_time(structure, "endtime", &endTime)) {
      break;
    }
    SpectrumFrame frame{.endTime = endTime};
    const auto size = gst_value_list_get_size(values);
    frame.magnitudes.reserve(size);
    for (guint i = 0; i < size; ++i) {
      frame.magnitudes.push_back(g_value_get_float(gst_value_list_get_value(values, i)));
    }
    m_frames.push_back(std::move(frame));
    while (m_frames.size() > maxQueuedFrames) {
      m_frames.pop_front();
    }
    break;
  }
  default: break;
  }
}

void Engine::setState(State state) {
  if (m_state == state) {
    return;
  }
  m_state = state;
  if (m_callbacks.stateChanged) {
    m_callbacks.stateChanged(state);
  }
}

void Engine::load(const std::string& path, bool play, std::int64_t startMs) {
  const auto uri = fileUri(path);
  gst_element_set_state(m_playbin, GST_STATE_READY);
  {
    const std::lock_guard lock(m_nextMutex);
    m_nextUri.clear();
    m_nextPath.clear();
    m_armedPath.clear();
    m_gaplessArmed = false;
  }
  m_frames.clear();
  if (uri.empty()) {
    m_loaded = false;
    setState(State::Stopped);
    return;
  }
  g_object_set(m_playbin, "uri", uri.c_str(), nullptr);
  m_loaded = true;
  m_wantPlaying = play;
  m_pendingSeekMs = startMs > 0 ? startMs : -1;
  gst_element_set_state(m_playbin, play ? GST_STATE_PLAYING : GST_STATE_PAUSED);
}

void Engine::setNext(const std::string& path) {
  const auto uri = path.empty() ? std::string{} : fileUri(path);
  const std::lock_guard lock(m_nextMutex);
  m_nextUri = uri;
  m_nextPath = uri.empty() ? std::string{} : path;
}

void Engine::play() {
  if (m_loaded) {
    m_wantPlaying = true;
    gst_element_set_state(m_playbin, GST_STATE_PLAYING);
  }
}

void Engine::pause() {
  if (m_loaded) {
    m_wantPlaying = false;
    gst_element_set_state(m_playbin, GST_STATE_PAUSED);
  }
}

void Engine::stop() {
  gst_element_set_state(m_playbin, GST_STATE_READY);
  m_loaded = false;
  m_wantPlaying = false;
  m_pendingSeekMs = -1;
  m_frames.clear();
  setState(State::Stopped);
}

void Engine::seek(std::int64_t ms) {
  if (!m_loaded) {
    return;
  }
  ms = std::max<std::int64_t>(0, ms);
  GstState current = GST_STATE_NULL;
  GstState pending = GST_STATE_NULL;
  gst_element_get_state(m_playbin, &current, &pending, 0);
  if (pending != GST_STATE_VOID_PENDING || current < GST_STATE_PAUSED) {
    m_pendingSeekMs = ms; // applied once prerolled
    return;
  }
  m_frames.clear();
  gst_element_seek_simple(m_playbin, GST_FORMAT_TIME,
                          static_cast<GstSeekFlags>(GST_SEEK_FLAG_FLUSH | GST_SEEK_FLAG_ACCURATE), ms * GST_MSECOND);
}

std::int64_t Engine::positionMs() const {
  if (m_pendingSeekMs >= 0) {
    return m_pendingSeekMs;
  }
  gint64 position = 0;
  if (!m_loaded || !gst_element_query_position(m_playbin, GST_FORMAT_TIME, &position)) {
    return 0;
  }
  return position / static_cast<gint64>(GST_MSECOND);
}

std::int64_t Engine::durationMs() const {
  gint64 duration = 0;
  if (!m_loaded || !gst_element_query_duration(m_playbin, GST_FORMAT_TIME, &duration) || duration < 0) {
    return 0;
  }
  return duration / static_cast<gint64>(GST_MSECOND);
}

void Engine::setVolume(double cubic) {
  gst_stream_volume_set_volume(GST_STREAM_VOLUME(m_playbin), GST_STREAM_VOLUME_FORMAT_CUBIC,
                               std::clamp(cubic, 0.0, 1.0));
}

void Engine::setMuted(bool muted) {
  gst_stream_volume_set_mute(GST_STREAM_VOLUME(m_playbin), muted);
}

void Engine::setSpectrumEnabled(bool enabled) {
  if (m_spectrum) {
    g_object_set(m_spectrum, "post-messages", enabled ? TRUE : FALSE, nullptr);
  }
  if (!enabled) {
    m_frames.clear();
  }
}

std::uint64_t Engine::runningTime() const {
  auto* clock = gst_element_get_clock(m_playbin);
  if (!clock) {
    return 0;
  }
  const auto now = gst_clock_get_time(clock);
  gst_object_unref(clock);
  const auto base = gst_element_get_base_time(m_playbin);
  return now > base ? now - base : 0;
}

bool Engine::takeSpectrum(std::vector<float>& magnitudes) {
  if (m_frames.empty() || m_state != State::Playing) {
    return false;
  }
  const auto now = runningTime();
  bool found = false;
  while (!m_frames.empty() && m_frames.front().endTime <= now) {
    magnitudes = std::move(m_frames.front().magnitudes);
    m_frames.pop_front();
    found = true;
  }
  return found;
}

} // namespace rossignol
