#include "session.h"

#include <cstdlib>
#include <print>

using namespace rossignol;

namespace {
int failures = 0;

void check(bool condition, const char* what) {
  if (!condition) {
    std::println(stderr, "FAIL: {}", what);
    ++failures;
  }
}
} // namespace

int main() {
  Session session;
  session.tracks.push_back({.path = "/music/a.flac", .title = "Alpha", .artist = "Artist", .album = "Album",
                            .year = 1999, .number = 1, .durationMs = 201000, .sampleRate = 44100, .channels = 2,
                            .bitsPerSample = 16});
  session.tracks.push_back({.path = "/music/b é.mp3"});
  session.current = 1;
  session.positionMs = 4200;
  session.volume = 0.42;
  session.muted = true;
  session.shuffle = true;
  session.repeat = Repeat::One;
  session.spectrum = false;

  const auto restored = parseSession(serializeSession(session));
  check(restored == session, "round-trip keeps every field");

  check(parseSession("not json").tracks.empty(), "garbage gives an empty session");
  check(parseSession("{}").current == -1, "missing current means no track");

  const auto clamped = parseSession(R"({"current": 7, "volume": 3.5, "repeat": "sideways",
                                        "tracks": [{"path": "/x.ogg"}, {"title": "no path"}, 5]})");
  check(clamped.tracks.size() == 1, "entries without a path are dropped");
  check(clamped.current == 0, "current is clamped to the playlist");
  check(clamped.volume == 1.0, "volume is clamped to 0..1");
  check(clamped.repeat == Repeat::Off, "unknown repeat falls back to off");

  Session stale;
  stale.current = 3;
  stale.positionMs = 99;
  const auto empty = parseSession(serializeSession(stale));
  check(empty.current == -1 && empty.positionMs == 0, "a current index past the end is not saved");

  return failures == 0 ? EXIT_SUCCESS : EXIT_FAILURE;
}
