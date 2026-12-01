#pragma once

#include <cstdint>
#include <functional>
#include <string>
#include <vector>

typedef struct _GDBusConnection GDBusConnection;
typedef struct _GVariant GVariant;
typedef struct _GError GError;
typedef struct _GDBusMethodInvocation GDBusMethodInvocation;

namespace rossignol {

// What the desktop sees through MPRIS (Noctalia's media widget, playerctl, ...).
struct MprisState {
  std::string status = "Stopped"; // Playing, Paused or Stopped
  std::string loop = "None";      // None, Track or Playlist
  bool shuffle = false;
  double volume = 1.0;
  bool canNext = false;
  bool canPrevious = false;
  bool canPlay = false;
  bool canSeek = false;
  // Metadata of the current track; trackId < 0 means no track.
  int trackId = -1;
  std::string title;
  std::string artist;
  std::string album;
  std::string albumArtist;
  std::string genre;
  std::string url;
  std::string artUrl;
  std::int64_t lengthUs = 0;
  int trackNumber = 0;

  bool operator==(const MprisState&) const = default;
};

// Serves org.mpris.MediaPlayer2 and Rossignol's own local.rossignol.Player interface,
// which lets a second launch hand its files to the running window.
class Mpris {
public:
  struct Handlers {
    std::function<void()> play, pause, playPause, stop, next, previous, raise, quit;
    std::function<void(std::int64_t)> seekBy;      // microseconds, relative
    std::function<void(std::int64_t)> setPosition; // microseconds, absolute
    std::function<void(double)> setVolume;
    std::function<void(bool)> setShuffle;
    std::function<void(const std::string&)> setLoop;
    std::function<void(const std::vector<std::string>&, bool)> enqueue; // paths, play first
    std::function<std::int64_t()> positionUs;
  };

  explicit Mpris(Handlers handlers);
  ~Mpris();
  Mpris(const Mpris&) = delete;
  Mpris& operator=(const Mpris&) = delete;

  void publish(const MprisState& state);
  void seeked(std::int64_t positionUs);

  // Sends paths to an already running Rossignol. Returns true when one accepted them.
  static bool forwardToRunning(const std::vector<std::string>& paths, bool play);

private:
  static void methodCall(GDBusConnection*, const char*, const char*, const char* interface, const char* method,
                         GVariant* parameters, GDBusMethodInvocation* invocation, void* data);
  static GVariant* getProperty(GDBusConnection*, const char*, const char*, const char* interface,
                               const char* property, GError** error, void* data);
  static int setProperty(GDBusConnection*, const char*, const char*, const char* interface, const char* property,
                         GVariant* value, GError** error, void* data);
  GVariant* metadata() const;
  GVariant* playerProperty(const std::string& name) const;

  Handlers m_handlers;
  MprisState m_state;
  GDBusConnection* m_connection = nullptr;
  std::vector<unsigned> m_registrations;
  std::vector<unsigned> m_names;
};

} // namespace rossignol
