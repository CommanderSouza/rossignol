#pragma once

#include <cstdint>
#include <filesystem>
#include <string>
#include <vector>

namespace rossignol {

// Album art decoded to straight-alpha RGBA8, at most `maxEdge` pixels on its longer side.
struct Cover {
  std::vector<std::uint8_t> rgba;
  int width = 0;
  int height = 0;
  // Where the art can be read by other programs (MPRIS artUrl): a folder image, or a
  // copy of embedded art written to the cache. Empty when there is no art.
  std::filesystem::path file;

  bool valid() const noexcept { return width > 0 && height > 0 && !rgba.empty(); }
};

// Embedded front cover first, then cover/folder/front images next to the file.
// Embedded art is copied to `cacheDir` so MPRIS clients can show it.
Cover loadCover(const std::filesystem::path& track, const std::filesystem::path& cacheDir, int maxEdge = 512);

std::filesystem::path defaultCoverCacheDir();

} // namespace rossignol
