#pragma once

#include <atomic>
#include <cstdint>
#include <filesystem>
#include <string>
#include <string_view>
#include <vector>

namespace rossignol {

// One playlist entry. Tags are read once when the file is added and kept in the session.
struct Track {
  std::string path;
  std::string title;
  std::string artist;
  std::string album;
  std::string albumArtist;
  std::string genre;
  int year = 0;
  int number = 0;
  int disc = 0;
  std::int64_t durationMs = 0;
  int bitrate = 0;    // kbit/s
  int sampleRate = 0; // Hz
  int channels = 0;
  int bitsPerSample = 0;

  // Title for display: the tag, or the file name without its extension.
  std::string displayTitle() const;
  // Artist for display, falling back to the album artist.
  std::string displayArtist() const;
  // Short technical line, for example "FLAC · 44.1 kHz · 16-bit · 912 kbps".
  std::string formatLine() const;

  bool operator==(const Track&) const = default;
};

bool isAudioFile(const std::filesystem::path& path);

// Reads tags and audio properties. Files TagLib cannot parse still get a path and title.
Track readTrack(const std::filesystem::path& path);

// Expands folders recursively (natural order, hidden entries skipped) and keeps audio files.
// The scan stops early when `cancel` becomes true.
std::vector<std::filesystem::path> collectAudioFiles(const std::vector<std::filesystem::path>& inputs,
                                                     const std::atomic<bool>* cancel = nullptr);

// "Track 2" sorts before "Track 10"; case-insensitive.
bool naturalLess(std::string_view a, std::string_view b);

// Album order: album artist, year, album, disc, track number, then path.
bool albumLess(const Track& a, const Track& b);
void sortByAlbum(std::vector<Track>& tracks);

std::string formatDuration(std::int64_t ms);

} // namespace rossignol
