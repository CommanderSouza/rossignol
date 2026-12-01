#include "library.h"

#include <taglib/aiffproperties.h>
#include <taglib/fileref.h>
#include <taglib/flacproperties.h>
#include <taglib/mp4properties.h>
#include <taglib/tag.h>
#include <taglib/tpropertymap.h>
#include <taglib/wavproperties.h>
#include <taglib/wavpackproperties.h>

#include <algorithm>
#include <cctype>
#include <charconv>
#include <format>
#include <glib.h>
#include <memory>
#include <tuple>

namespace fs = std::filesystem;

namespace rossignol {
namespace {

constexpr std::string_view audioExtensions[] = {
    "aac", "aif", "aiff", "alac", "ape", "dsf", "flac", "m4a", "m4b", "mka", "mp2", "mp3",
    "mpc", "oga", "ogg", "opus", "spx", "tta", "wav", "weba", "wma", "wv",
};

std::string lower(std::string_view text) {
  std::string out(text);
  std::ranges::transform(out, out.begin(), [](unsigned char c) { return static_cast<char>(std::tolower(c)); });
  return out;
}

std::string text(const TagLib::String& value) {
  return value.isEmpty() ? std::string{} : value.to8Bit(true);
}

// "3/12" and "3" both give 3.
int leadingNumber(const TagLib::PropertyMap& map, const char* key) {
  const auto it = map.find(key);
  if (it == map.end() || it->second.isEmpty()) {
    return 0;
  }
  const auto value = it->second.front().to8Bit(true);
  int number = 0;
  std::from_chars(value.data(), value.data() + value.size(), number);
  return std::max(0, number);
}

std::string firstValue(const TagLib::PropertyMap& map, const char* key) {
  const auto it = map.find(key);
  return it == map.end() || it->second.isEmpty() ? std::string{} : text(it->second.front());
}

int bitsPerSample(const TagLib::AudioProperties* properties) {
  if (const auto* flac = dynamic_cast<const TagLib::FLAC::Properties*>(properties)) {
    return flac->bitsPerSample();
  }
  if (const auto* wav = dynamic_cast<const TagLib::RIFF::WAV::Properties*>(properties)) {
    return wav->bitsPerSample();
  }
  if (const auto* aiff = dynamic_cast<const TagLib::RIFF::AIFF::Properties*>(properties)) {
    return aiff->bitsPerSample();
  }
  if (const auto* mp4 = dynamic_cast<const TagLib::MP4::Properties*>(properties)) {
    return mp4->codec() == TagLib::MP4::Properties::ALAC ? mp4->bitsPerSample() : 0;
  }
  if (const auto* wavpack = dynamic_cast<const TagLib::WavPack::Properties*>(properties)) {
    return wavpack->bitsPerSample();
  }
  return 0;
}

void collect(const fs::path& path, std::vector<fs::path>& out, const std::atomic<bool>* cancel, int depth) {
  if ((cancel && cancel->load()) || depth > 32) {
    return;
  }
  std::error_code error;
  const auto status = fs::status(path, error);
  if (error) {
    return;
  }
  if (fs::is_regular_file(status)) {
    if (isAudioFile(path)) {
      out.push_back(path);
    }
    return;
  }
  if (!fs::is_directory(status)) {
    return;
  }
  std::vector<fs::path> entries;
  for (fs::directory_iterator it(path, fs::directory_options::skip_permission_denied, error), end;
       !error && it != end; it.increment(error)) {
    const auto name = it->path().filename().string();
    if (!name.empty() && name.front() != '.') {
      entries.push_back(it->path());
    }
  }
  std::ranges::sort(entries, [](const fs::path& a, const fs::path& b) {
    return naturalLess(a.filename().string(), b.filename().string());
  });
  // Files of a folder come before its subfolders, so loose tracks stay together.
  std::ranges::stable_partition(entries, [](const fs::path& entry) {
    std::error_code ignored;
    return !fs::is_directory(entry, ignored);
  });
  for (const auto& entry : entries) {
    collect(entry, out, cancel, depth + 1);
  }
}

} // namespace

std::string Track::displayTitle() const {
  if (!title.empty()) {
    return title;
  }
  const std::unique_ptr<char, decltype(&g_free)> name(
      g_filename_display_name(fs::path(path).stem().c_str()), g_free);
  return name ? name.get() : fs::path(path).stem().string();
}

std::string Track::displayArtist() const {
  return artist.empty() ? albumArtist : artist;
}

std::string Track::formatLine() const {
  std::vector<std::string> parts;
  auto extension = fs::path(path).extension().string();
  if (!extension.empty()) {
    extension.erase(0, 1);
    std::ranges::transform(extension, extension.begin(), [](unsigned char c) { return std::toupper(c); });
    parts.push_back(extension);
  }
  if (sampleRate > 0) {
    parts.push_back(sampleRate % 1000 == 0 ? std::format("{} kHz", sampleRate / 1000)
                                           : std::format("{:.1f} kHz", sampleRate / 1000.0));
  }
  if (bitsPerSample > 0) {
    parts.push_back(std::format("{}-bit", bitsPerSample));
  }
  if (bitrate > 0) {
    parts.push_back(std::format("{} kbps", bitrate));
  }
  if (channels == 1) {
    parts.emplace_back("Mono");
  } else if (channels > 2) {
    parts.push_back(std::format("{} ch", channels));
  }
  std::string line;
  for (const auto& part : parts) {
    line += line.empty() ? part : " · " + part;
  }
  return line;
}

bool isAudioFile(const fs::path& path) {
  auto extension = lower(path.extension().string());
  if (extension.size() < 2) {
    return false;
  }
  extension.erase(0, 1);
  return std::ranges::find(audioExtensions, extension) != std::end(audioExtensions);
}

Track readTrack(const fs::path& path) {
  Track track{.path = path.string()};
  const TagLib::FileRef file(path.c_str(), true, TagLib::AudioProperties::Average);
  if (file.isNull()) {
    return track;
  }
  if (const auto* tag = file.tag()) {
    track.title = text(tag->title());
    track.artist = text(tag->artist());
    track.album = text(tag->album());
    track.genre = text(tag->genre());
    track.year = static_cast<int>(tag->year());
    track.number = static_cast<int>(tag->track());
  }
  const auto properties = file.properties();
  track.albumArtist = firstValue(properties, "ALBUMARTIST");
  track.disc = leadingNumber(properties, "DISCNUMBER");
  if (track.number == 0) {
    track.number = leadingNumber(properties, "TRACKNUMBER");
  }
  if (const auto* audio = file.audioProperties()) {
    track.durationMs = audio->lengthInMilliseconds();
    track.bitrate = audio->bitrate();
    track.sampleRate = audio->sampleRate();
    track.channels = audio->channels();
    track.bitsPerSample = bitsPerSample(audio);
  }
  return track;
}

std::vector<fs::path> collectAudioFiles(const std::vector<fs::path>& inputs, const std::atomic<bool>* cancel) {
  std::vector<fs::path> out;
  for (const auto& input : inputs) {
    collect(input, out, cancel, 0);
  }
  return out;
}

bool naturalLess(std::string_view a, std::string_view b) {
  std::size_t i = 0;
  std::size_t j = 0;
  while (i < a.size() && j < b.size()) {
    const auto ca = static_cast<unsigned char>(a[i]);
    const auto cb = static_cast<unsigned char>(b[j]);
    if (std::isdigit(ca) && std::isdigit(cb)) {
      const auto runA = a.find_first_not_of("0123456789", i);
      const auto runB = b.find_first_not_of("0123456789", j);
      auto numA = a.substr(i, runA == std::string_view::npos ? std::string_view::npos : runA - i);
      auto numB = b.substr(j, runB == std::string_view::npos ? std::string_view::npos : runB - j);
      i += numA.size();
      j += numB.size();
      while (numA.size() > 1 && numA.front() == '0') {
        numA.remove_prefix(1);
      }
      while (numB.size() > 1 && numB.front() == '0') {
        numB.remove_prefix(1);
      }
      if (numA.size() != numB.size()) {
        return numA.size() < numB.size();
      }
      if (numA != numB) {
        return numA < numB;
      }
      continue;
    }
    const auto la = std::tolower(ca);
    const auto lb = std::tolower(cb);
    if (la != lb) {
      return la < lb;
    }
    ++i;
    ++j;
  }
  return a.size() - i < b.size() - j;
}

bool albumLess(const Track& a, const Track& b) {
  const auto key = [](const Track& track) {
    return std::tuple{lower(track.albumArtist.empty() ? track.artist : track.albumArtist), track.year,
                      lower(track.album), track.disc, track.number};
  };
  const auto ka = key(a);
  const auto kb = key(b);
  if (ka != kb) {
    return ka < kb;
  }
  return naturalLess(a.path, b.path);
}

void sortByAlbum(std::vector<Track>& tracks) {
  std::ranges::stable_sort(tracks, albumLess);
}

std::string formatDuration(std::int64_t ms) {
  if (ms <= 0) {
    return "0:00";
  }
  const auto seconds = ms / 1000;
  if (seconds >= 3600) {
    return std::format("{}:{:02}:{:02}", seconds / 3600, (seconds / 60) % 60, seconds % 60);
  }
  return std::format("{}:{:02}", seconds / 60, seconds % 60);
}

} // namespace rossignol
