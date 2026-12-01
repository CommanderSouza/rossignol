#include "library.h"

#include <cstdlib>
#include <fstream>
#include <glib.h>
#include <print>

using namespace rossignol;
namespace fs = std::filesystem;

namespace {
int failures = 0;

void check(bool condition, const char* what) {
  if (!condition) {
    std::println(stderr, "FAIL: {}", what);
    ++failures;
  }
}

void touch(const fs::path& path) {
  fs::create_directories(path.parent_path());
  std::ofstream(path) << "x";
}
} // namespace

int main() {
  check(naturalLess("Track 2", "Track 10"), "numbers compare by value");
  check(!naturalLess("Track 10", "Track 2"), "natural order is strict");
  check(naturalLess("a", "B"), "letters ignore case");
  check(naturalLess("01 Intro", "2 Song"), "leading zeros do not matter");
  check(!naturalLess("same", "same"), "equal strings are not less");

  check(formatDuration(0) == "0:00", "zero duration");
  check(formatDuration(61000) == "1:01", "minutes and seconds");
  check(formatDuration(3723000) == "1:02:03", "hours");

  check(isAudioFile("/x/song.FLAC"), "extension is case-insensitive");
  check(!isAudioFile("/x/cover.jpg"), "images are not audio");
  check(!isAudioFile("/x/flac"), "a bare name is not audio");

  Track track{.path = "/music/My Song.opus", .sampleRate = 48000, .channels = 2, .bitsPerSample = 0};
  check(track.displayTitle() == "My Song", "title falls back to the file name");
  check(track.formatLine() == "OPUS · 48 kHz", "format line");

  std::vector<Track> tracks = {
      {.path = "/b/2.flac", .artist = "Zed", .album = "Second", .year = 2001, .number = 2},
      {.path = "/a/1.flac", .artist = "Abba", .album = "First", .year = 1975, .number = 1},
      {.path = "/b/1.flac", .artist = "Zed", .album = "Second", .year = 2001, .number = 1},
  };
  sortByAlbum(tracks);
  check(tracks[0].path == "/a/1.flac" && tracks[1].path == "/b/1.flac" && tracks[2].path == "/b/2.flac",
        "album sort orders by artist, album and track number");

  const auto root = fs::path(g_get_tmp_dir()) / std::format("rossignol-test-{}", g_get_monotonic_time());
  touch(root / "Album" / "10 Ten.mp3");
  touch(root / "Album" / "2 Two.mp3");
  touch(root / "Album" / "cover.jpg");
  touch(root / "Album" / "CD2" / "1 One.flac");
  touch(root / ".hidden" / "x.mp3");
  touch(root / "loose.ogg");
  const auto files = collectAudioFiles({root});
  check(files.size() == 4, "hidden folders and non-audio files are skipped");
  if (files.size() == 4) {
    check(files[0].filename() == "loose.ogg", "files come before subfolders");
    check(files[1].filename() == "2 Two.mp3" && files[2].filename() == "10 Ten.mp3", "natural order in a folder");
    check(files[3].filename() == "1 One.flac", "subfolders follow");
  }
  const auto unreadable = readTrack(root / "loose.ogg");
  check(unreadable.title.empty() && unreadable.displayTitle() == "loose", "unparsable files keep their name");
  fs::remove_all(root);

  return failures == 0 ? EXIT_SUCCESS : EXIT_FAILURE;
}
