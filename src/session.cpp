#include "session.h"

#include <algorithm>
#include <cmath>
#include <fstream>
#include <glib.h>
#include <nlohmann/json.hpp>
#include <sstream>

namespace rossignol {
namespace {
using Json = nlohmann::json;

std::string repeatName(Repeat repeat) {
  switch (repeat) {
  case Repeat::All: return "all";
  case Repeat::One: return "one";
  default: return "off";
  }
}

Repeat repeatFromName(const std::string& name) {
  if (name == "all") {
    return Repeat::All;
  }
  return name == "one" ? Repeat::One : Repeat::Off;
}

template <typename T> T clampedInt(const Json& value, const char* key, T low, T high) {
  const auto it = value.find(key);
  if (it == value.end() || !it->is_number_integer()) {
    return low;
  }
  return std::clamp(it->get<T>(), low, high);
}

std::string stringField(const Json& value, const char* key) {
  const auto it = value.find(key);
  return it != value.end() && it->is_string() ? it->get<std::string>() : std::string{};
}

Track trackFromJson(const Json& value) {
  Track track;
  track.path = stringField(value, "path");
  track.title = stringField(value, "title");
  track.artist = stringField(value, "artist");
  track.album = stringField(value, "album");
  track.albumArtist = stringField(value, "albumArtist");
  track.genre = stringField(value, "genre");
  track.year = clampedInt(value, "year", 0, 9999);
  track.number = clampedInt(value, "number", 0, 9999);
  track.disc = clampedInt(value, "disc", 0, 999);
  track.durationMs = clampedInt<std::int64_t>(value, "duration", 0, std::int64_t{1} << 40);
  track.bitrate = clampedInt(value, "bitrate", 0, 1000000);
  track.sampleRate = clampedInt(value, "sampleRate", 0, 10000000);
  track.channels = clampedInt(value, "channels", 0, 64);
  track.bitsPerSample = clampedInt(value, "bits", 0, 64);
  return track;
}

Json trackToJson(const Track& track) {
  Json value = {{"path", track.path}};
  const auto put = [&value](const char* key, const auto& field, bool present) {
    if (present) {
      value[key] = field;
    }
  };
  put("title", track.title, !track.title.empty());
  put("artist", track.artist, !track.artist.empty());
  put("album", track.album, !track.album.empty());
  put("albumArtist", track.albumArtist, !track.albumArtist.empty());
  put("genre", track.genre, !track.genre.empty());
  put("year", track.year, track.year > 0);
  put("number", track.number, track.number > 0);
  put("disc", track.disc, track.disc > 0);
  put("duration", track.durationMs, track.durationMs > 0);
  put("bitrate", track.bitrate, track.bitrate > 0);
  put("sampleRate", track.sampleRate, track.sampleRate > 0);
  put("channels", track.channels, track.channels > 0);
  put("bits", track.bitsPerSample, track.bitsPerSample > 0);
  return value;
}
} // namespace

Session parseSession(const std::string& text) {
  Session session;
  const auto root = Json::parse(text, nullptr, false);
  if (!root.is_object()) {
    return session;
  }
  if (const auto tracks = root.find("tracks"); tracks != root.end() && tracks->is_array()) {
    for (const auto& entry : *tracks) {
      if (session.tracks.size() >= Session::maxTracks) {
        break;
      }
      if (entry.is_object()) {
        auto track = trackFromJson(entry);
        if (!track.path.empty()) {
          session.tracks.push_back(std::move(track));
        }
      }
    }
  }
  const int count = static_cast<int>(session.tracks.size());
  session.current = count == 0 ? -1 : clampedInt(root, "current", -1, count - 1);
  if (root.contains("current") && root["current"].is_number_integer() && root["current"].get<int>() < 0) {
    session.current = -1;
  }
  session.positionMs = session.current < 0 ? 0 : clampedInt<std::int64_t>(root, "position", 0, std::int64_t{1} << 40);
  const double volume = root.value("volume", 0.8);
  session.volume = std::isfinite(volume) ? std::clamp(volume, 0.0, 1.0) : 0.8;
  session.muted = root.value("muted", false);
  session.shuffle = root.value("shuffle", false);
  session.repeat = repeatFromName(stringField(root, "repeat"));
  session.spectrum = root.value("spectrum", true);
  return session;
}

std::string serializeSession(const Session& session) {
  Json tracks = Json::array();
  const auto count = std::min(session.tracks.size(), Session::maxTracks);
  for (std::size_t i = 0; i < count; ++i) {
    tracks.push_back(trackToJson(session.tracks[i]));
  }
  const bool hasCurrent = session.current >= 0 && session.current < static_cast<int>(count);
  const Json root = {
      {"current", hasCurrent ? session.current : -1},
      {"position", hasCurrent ? session.positionMs : 0},
      {"volume", session.volume},
      {"muted", session.muted},
      {"shuffle", session.shuffle},
      {"repeat", repeatName(session.repeat)},
      {"spectrum", session.spectrum},
      {"tracks", std::move(tracks)},
  };
  // Invalid UTF-8 in a file name or tag is replaced instead of failing the whole save.
  return root.dump(1, ' ', false, Json::error_handler_t::replace) + "\n";
}

Session loadSession(const std::filesystem::path& file) {
  std::ifstream input(file);
  if (!input) {
    return {};
  }
  std::stringstream text;
  text << input.rdbuf();
  return parseSession(text.str());
}

bool saveSession(const std::filesystem::path& file, const Session& session) {
  const auto content = serializeSession(session);
  g_mkdir_with_parents(file.parent_path().c_str(), 0700);
  GError* error = nullptr;
  if (!g_file_set_contents_full(file.c_str(), content.data(), static_cast<gssize>(content.size()),
                                G_FILE_SET_CONTENTS_CONSISTENT, 0600, &error)) {
    g_printerr("rossignol: could not save %s: %s\n", file.c_str(), error->message);
    g_clear_error(&error);
    return false;
  }
  return true;
}

std::filesystem::path defaultSessionFile() {
  return std::filesystem::path(g_get_user_state_dir()) / "rossignol" / "session.json";
}

} // namespace rossignol
