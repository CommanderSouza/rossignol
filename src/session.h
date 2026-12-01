#pragma once

#include "library.h"

#include <cstdint>
#include <filesystem>
#include <string>
#include <vector>

namespace rossignol {

enum class Repeat : std::uint8_t { Off, All, One };

// The playlist and player settings, restored on the next start.
struct Session {
  static constexpr std::size_t maxTracks = 20000;

  std::vector<Track> tracks;
  int current = -1;
  std::int64_t positionMs = 0;
  double volume = 0.8; // 0..1, cubic (perceptual) scale
  bool muted = false;
  bool shuffle = false;
  Repeat repeat = Repeat::Off;
  bool spectrum = true;

  bool operator==(const Session&) const = default;
};

Session parseSession(const std::string& text);
std::string serializeSession(const Session& session);

Session loadSession(const std::filesystem::path& file);
bool saveSession(const std::filesystem::path& file, const Session& session);

std::filesystem::path defaultSessionFile();

} // namespace rossignol
