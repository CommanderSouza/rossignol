#include "cover.h"

#include "library.h"

#include <taglib/fileref.h>
#include <taglib/tvariant.h>

#include <algorithm>
#include <array>
#include <cctype>
#include <fstream>
#include <glib.h>
#include <memory>

#define STB_IMAGE_IMPLEMENTATION
#define STBI_ONLY_JPEG
#define STBI_ONLY_PNG
#define STBI_ONLY_BMP
#define STBI_ONLY_GIF
#define STBI_NO_STDIO
#define STBI_NO_LINEAR
#define STBI_NO_HDR
#include <stb/stb_image.h>

namespace fs = std::filesystem;

namespace rossignol {
namespace {

// Area-average downscale; covers are often 1500 px or more and only shown small.
Cover decode(const std::uint8_t* data, std::size_t size, int maxEdge) {
  Cover cover;
  if (size == 0 || size > 64U * 1024U * 1024U) {
    return cover;
  }
  int width = 0;
  int height = 0;
  int channels = 0;
  const std::unique_ptr<stbi_uc, decltype(&stbi_image_free)> pixels(
      stbi_load_from_memory(data, static_cast<int>(size), &width, &height, &channels, 4), stbi_image_free);
  if (!pixels || width <= 0 || height <= 0) {
    return cover;
  }
  const int factor = std::max(1, (std::max(width, height) + maxEdge - 1) / maxEdge);
  cover.width = std::max(1, width / factor);
  cover.height = std::max(1, height / factor);
  cover.rgba.resize(static_cast<std::size_t>(cover.width) * cover.height * 4);
  for (int y = 0; y < cover.height; ++y) {
    for (int x = 0; x < cover.width; ++x) {
      std::array<unsigned, 4> sum{};
      for (int dy = 0; dy < factor; ++dy) {
        const auto* row = pixels.get() + (static_cast<std::size_t>(y * factor + dy) * width + x * factor) * 4;
        for (int dx = 0; dx < factor; ++dx) {
          for (int c = 0; c < 4; ++c) {
            sum[c] += row[dx * 4 + c];
          }
        }
      }
      auto* out = cover.rgba.data() + (static_cast<std::size_t>(y) * cover.width + x) * 4;
      for (int c = 0; c < 4; ++c) {
        out[c] = static_cast<std::uint8_t>(sum[c] / static_cast<unsigned>(factor * factor));
      }
    }
  }
  return cover;
}

std::vector<std::uint8_t> readFile(const fs::path& path) {
  std::ifstream input(path, std::ios::binary);
  if (!input) {
    return {};
  }
  return {std::istreambuf_iterator<char>(input), std::istreambuf_iterator<char>()};
}

fs::path folderImage(const fs::path& folder) {
  static constexpr std::string_view names[] = {"cover", "folder", "front", "album", "albumart"};
  static constexpr std::string_view extensions[] = {".jpg", ".jpeg", ".png"};
  std::error_code error;
  fs::path fallback;
  for (fs::directory_iterator it(folder, error), end; !error && it != end; it.increment(error)) {
    if (!it->is_regular_file(error)) {
      continue;
    }
    std::string stem = it->path().stem().string();
    std::string extension = it->path().extension().string();
    for (auto* part : {&stem, &extension}) {
      std::ranges::transform(*part, part->begin(), [](unsigned char c) { return static_cast<char>(std::tolower(c)); });
    }
    if (std::ranges::find(extensions, extension) == std::end(extensions)) {
      continue;
    }
    if (std::ranges::find(names, stem) != std::end(names)) {
      return it->path();
    }
    if (fallback.empty() || naturalLess(it->path().filename().string(), fallback.filename().string())) {
      fallback = it->path();
    }
  }
  return fallback;
}

} // namespace

Cover loadCover(const fs::path& track, const fs::path& cacheDir, int maxEdge) {
  const TagLib::FileRef file(track.c_str(), false);
  if (!file.isNull()) {
    const auto pictures = file.complexProperties("PICTURE");
    const TagLib::VariantMap* chosen = nullptr;
    for (const auto& picture : pictures) {
      if (!chosen || picture.value("pictureType").toString() == "Front Cover") {
        chosen = &picture;
      }
    }
    if (chosen) {
      const auto bytes = chosen->value("data").toByteVector();
      const auto* data = reinterpret_cast<const std::uint8_t*>(bytes.data());
      auto cover = decode(data, bytes.size(), maxEdge);
      if (cover.valid()) {
        // Name the copy after a checksum, so a new cover gets a new URL and clients refresh.
        const std::unique_ptr<char, decltype(&g_free)> digest(
            g_compute_checksum_for_data(G_CHECKSUM_SHA1, data, bytes.size()), g_free);
        const bool png = bytes.size() > 4 && data[0] == 0x89 && data[1] == 'P';
        const auto target = cacheDir / (std::string(digest.get()) + (png ? ".png" : ".jpg"));
        std::error_code error;
        if (fs::exists(target, error)) {
          cover.file = target;
        } else if (g_mkdir_with_parents(cacheDir.c_str(), 0700) == 0
                   && g_file_set_contents(target.c_str(), bytes.data(), static_cast<gssize>(bytes.size()), nullptr)) {
          cover.file = target;
        }
        return cover;
      }
    }
  }
  if (const auto image = folderImage(track.parent_path()); !image.empty()) {
    const auto bytes = readFile(image);
    auto cover = decode(bytes.data(), bytes.size(), maxEdge);
    if (cover.valid()) {
      cover.file = image;
      return cover;
    }
  }
  return {};
}

fs::path defaultCoverCacheDir() {
  return fs::path(g_get_user_cache_dir()) / "rossignol" / "covers";
}

} // namespace rossignol
