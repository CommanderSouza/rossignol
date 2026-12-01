#pragma once

#include <cstdint>
#include <deque>
#include <functional>
#include <mutex>
#include <string>
#include <vector>

typedef struct _GstElement GstElement;
typedef struct _GstBus GstBus;
typedef struct _GstMessage GstMessage;

namespace rossignol {

// GStreamer playbin with gapless transitions and a spectrum analyzer.
// Every callback runs on the GLib main context (the UI thread).
class Engine {
public:
  enum class State : std::uint8_t { Stopped, Paused, Playing };

  struct Callbacks {
    std::function<void(State)> stateChanged;
    // A queued file took over without a gap; the previous one ended.
    std::function<void(const std::string& path)> gaplessAdvance;
    std::function<void()> ended;
    std::function<void(const std::string&)> error;
  };

  static constexpr int spectrumBands = 512;

  explicit Engine(Callbacks callbacks);
  ~Engine();
  Engine(const Engine&) = delete;
  Engine& operator=(const Engine&) = delete;

  // Loads a file and starts paused or playing, optionally at an offset.
  void load(const std::string& path, bool play, std::int64_t startMs = 0);
  // The file to play right after the current one ends, or empty for none.
  void setNext(const std::string& path);
  void play();
  void pause();
  void stop();
  void seek(std::int64_t ms);

  State state() const noexcept { return m_state; }
  bool loaded() const noexcept { return m_loaded; }
  std::int64_t positionMs() const;
  std::int64_t durationMs() const;

  void setVolume(double cubic);
  void setMuted(bool muted);
  void setSpectrumEnabled(bool enabled);

  // Spectrum magnitudes in dB (threshold..0) for the audio that is audible right now.
  // Returns false when nothing new is ready.
  bool takeSpectrum(std::vector<float>& magnitudes);

private:
  static int busWatch(GstBus* bus, GstMessage* message, void* data);
  static void aboutToFinish(GstElement* playbin, void* data);
  void handle(GstMessage* message);
  void setState(State state);
  std::uint64_t runningTime() const;

  Callbacks m_callbacks;
  GstElement* m_playbin = nullptr;
  GstElement* m_spectrum = nullptr;
  unsigned m_busWatch = 0;
  State m_state = State::Stopped;
  bool m_loaded = false;
  bool m_wantPlaying = false;
  std::int64_t m_pendingSeekMs = -1;

  std::mutex m_nextMutex;
  std::string m_nextUri;       // guarded: read by the streaming thread
  std::string m_nextPath;      // guarded
  std::string m_armedPath;     // guarded: the file handed to playbin by about-to-finish
  bool m_gaplessArmed = false; // guarded

  struct SpectrumFrame {
    std::uint64_t endTime = 0;
    std::vector<float> magnitudes;
  };
  std::deque<SpectrumFrame> m_frames;
};

} // namespace rossignol
