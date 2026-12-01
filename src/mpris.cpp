#include "mpris.h"

#include "rossignol_config.h"

#include <gio/gio.h>

#include <algorithm>
#include <cmath>
#include <format>
#include <memory>
#include <stdexcept>
#include <utility>

namespace rossignol {
namespace {

constexpr const char* objectPath = "/org/mpris/MediaPlayer2";
constexpr const char* rootInterface = "org.mpris.MediaPlayer2";
constexpr const char* playerInterface = "org.mpris.MediaPlayer2.Player";
constexpr const char* appInterface = "local.rossignol.Player";
constexpr const char* appPath = "/local/rossignol/Player";
constexpr const char* noTrack = "/org/mpris/MediaPlayer2/TrackList/NoTrack";

constexpr const char* introspection = R"xml(
<node>
  <interface name="org.mpris.MediaPlayer2">
    <method name="Raise"/>
    <method name="Quit"/>
    <property name="CanQuit" type="b" access="read"/>
    <property name="CanRaise" type="b" access="read"/>
    <property name="HasTrackList" type="b" access="read"/>
    <property name="Identity" type="s" access="read"/>
    <property name="DesktopEntry" type="s" access="read"/>
    <property name="SupportedUriSchemes" type="as" access="read"/>
    <property name="SupportedMimeTypes" type="as" access="read"/>
  </interface>
  <interface name="org.mpris.MediaPlayer2.Player">
    <method name="Next"/>
    <method name="Previous"/>
    <method name="Pause"/>
    <method name="PlayPause"/>
    <method name="Stop"/>
    <method name="Play"/>
    <method name="Seek"><arg direction="in" name="Offset" type="x"/></method>
    <method name="SetPosition">
      <arg direction="in" name="TrackId" type="o"/>
      <arg direction="in" name="Position" type="x"/>
    </method>
    <method name="OpenUri"><arg direction="in" name="Uri" type="s"/></method>
    <signal name="Seeked"><arg name="Position" type="x"/></signal>
    <property name="PlaybackStatus" type="s" access="read"/>
    <property name="LoopStatus" type="s" access="readwrite"/>
    <property name="Rate" type="d" access="readwrite"/>
    <property name="Shuffle" type="b" access="readwrite"/>
    <property name="Metadata" type="a{sv}" access="read"/>
    <property name="Volume" type="d" access="readwrite"/>
    <property name="Position" type="x" access="read"/>
    <property name="MinimumRate" type="d" access="read"/>
    <property name="MaximumRate" type="d" access="read"/>
    <property name="CanGoNext" type="b" access="read"/>
    <property name="CanGoPrevious" type="b" access="read"/>
    <property name="CanPlay" type="b" access="read"/>
    <property name="CanPause" type="b" access="read"/>
    <property name="CanSeek" type="b" access="read"/>
    <property name="CanControl" type="b" access="read"/>
  </interface>
  <interface name="local.rossignol.Player">
    <method name="Enqueue">
      <arg direction="in" name="Paths" type="as"/>
      <arg direction="in" name="Play" type="b"/>
    </method>
  </interface>
</node>)xml";

constexpr const char* audioTypes[] = {ROSSIGNOL_AUDIO_TYPES};

std::string trackPath(int id) {
  return id < 0 ? std::string(noTrack) : std::format("/local/rossignol/Track/{}", id);
}

GVariant* stringArray(const std::vector<std::string>& values) {
  GVariantBuilder builder;
  g_variant_builder_init(&builder, G_VARIANT_TYPE("as"));
  for (const auto& value : values) {
    g_variant_builder_add(&builder, "s", value.c_str());
  }
  return g_variant_builder_end(&builder);
}


} // namespace

void Mpris::methodCall(GDBusConnection*, const char*, const char*, const char* interface, const char* method,
                       GVariant* parameters, GDBusMethodInvocation* invocation, void* data) {
  auto& self = *static_cast<Mpris*>(data);
  const auto& h = self.m_handlers;
  const std::string_view name = method;
  const auto call = [](const std::function<void()>& handler) {
    if (handler) {
      handler();
    }
  };
  if (std::string_view(interface) == appInterface && name == "Enqueue") {
    const gchar** paths = nullptr;
    gboolean play = FALSE;
    g_variant_get(parameters, "(^a&sb)", &paths, &play);
    std::vector<std::string> list;
    for (auto** it = paths; it && *it; ++it) {
      list.emplace_back(*it);
    }
    g_free(static_cast<gpointer>(paths));
    if (h.enqueue) {
      h.enqueue(list, play);
    }
  } else if (name == "Raise") {
    call(h.raise);
  } else if (name == "Quit") {
    call(h.quit);
  } else if (name == "Next") {
    call(h.next);
  } else if (name == "Previous") {
    call(h.previous);
  } else if (name == "Pause") {
    call(h.pause);
  } else if (name == "PlayPause") {
    call(h.playPause);
  } else if (name == "Stop") {
    call(h.stop);
  } else if (name == "Play") {
    call(h.play);
  } else if (name == "Seek") {
    gint64 offset = 0;
    g_variant_get(parameters, "(x)", &offset);
    if (h.seekBy) {
      h.seekBy(offset);
    }
  } else if (name == "SetPosition") {
    const gchar* track = nullptr;
    gint64 position = 0;
    g_variant_get(parameters, "(&ox)", &track, &position);
    if (track && trackPath(self.m_state.trackId) == track && h.setPosition) {
      h.setPosition(position);
    }
  } else if (name == "OpenUri") {
    const gchar* uri = nullptr;
    g_variant_get(parameters, "(&s)", &uri);
    const std::unique_ptr<char, decltype(&g_free)> path(g_filename_from_uri(uri, nullptr, nullptr), g_free);
    if (!path) {
      g_dbus_method_invocation_return_error(invocation, G_DBUS_ERROR, G_DBUS_ERROR_INVALID_ARGS,
                                            "Only local files are supported");
      return;
    }
    if (h.enqueue) {
      h.enqueue({path.get()}, true);
    }
  }
  g_dbus_method_invocation_return_value(invocation, nullptr);
}

GVariant* Mpris::metadata() const {
  GVariantBuilder builder;
  g_variant_builder_init(&builder, G_VARIANT_TYPE("a{sv}"));
  g_variant_builder_add(&builder, "{sv}", "mpris:trackid",
                        g_variant_new_object_path(trackPath(m_state.trackId).c_str()));
  if (m_state.trackId >= 0) {
    const auto text = [&builder](const char* key, const std::string& value) {
      if (!value.empty()) {
        g_variant_builder_add(&builder, "{sv}", key, g_variant_new_string(value.c_str()));
      }
    };
    const auto list = [&builder](const char* key, const std::string& value) {
      if (!value.empty()) {
        g_variant_builder_add(&builder, "{sv}", key, stringArray({value}));
      }
    };
    text("xesam:title", m_state.title);
    list("xesam:artist", m_state.artist);
    text("xesam:album", m_state.album);
    list("xesam:albumArtist", m_state.albumArtist);
    list("xesam:genre", m_state.genre);
    text("xesam:url", m_state.url);
    text("mpris:artUrl", m_state.artUrl);
    if (m_state.lengthUs > 0) {
      g_variant_builder_add(&builder, "{sv}", "mpris:length", g_variant_new_int64(m_state.lengthUs));
    }
    if (m_state.trackNumber > 0) {
      g_variant_builder_add(&builder, "{sv}", "xesam:trackNumber", g_variant_new_int32(m_state.trackNumber));
    }
  }
  return g_variant_builder_end(&builder);
}

GVariant* Mpris::playerProperty(const std::string& name) const {
  if (name == "PlaybackStatus") {
    return g_variant_new_string(m_state.status.c_str());
  }
  if (name == "LoopStatus") {
    return g_variant_new_string(m_state.loop.c_str());
  }
  if (name == "Rate" || name == "MinimumRate" || name == "MaximumRate") {
    return g_variant_new_double(1.0);
  }
  if (name == "Shuffle") {
    return g_variant_new_boolean(m_state.shuffle);
  }
  if (name == "Metadata") {
    return metadata();
  }
  if (name == "Volume") {
    return g_variant_new_double(m_state.volume);
  }
  if (name == "Position") {
    return g_variant_new_int64(m_handlers.positionUs ? m_handlers.positionUs() : 0);
  }
  if (name == "CanGoNext") {
    return g_variant_new_boolean(m_state.canNext);
  }
  if (name == "CanGoPrevious") {
    return g_variant_new_boolean(m_state.canPrevious);
  }
  if (name == "CanPlay") {
    return g_variant_new_boolean(m_state.canPlay);
  }
  if (name == "CanPause") {
    return g_variant_new_boolean(m_state.trackId >= 0);
  }
  if (name == "CanSeek") {
    return g_variant_new_boolean(m_state.canSeek);
  }
  if (name == "CanControl") {
    return g_variant_new_boolean(true);
  }
  return nullptr;
}

GVariant* Mpris::getProperty(GDBusConnection*, const char*, const char*, const char* interface,
                             const char* property, GError** error, void* data) {
  const auto& self = *static_cast<Mpris*>(data);
  const std::string name = property;
  if (std::string_view(interface) == rootInterface) {
    if (name == "CanQuit" || name == "CanRaise") {
      return g_variant_new_boolean(true);
    }
    if (name == "HasTrackList") {
      return g_variant_new_boolean(false);
    }
    if (name == "Identity") {
      return g_variant_new_string("Rossignol");
    }
    if (name == "DesktopEntry") {
      return g_variant_new_string(ROSSIGNOL_APP_ID);
    }
    if (name == "SupportedUriSchemes") {
      return stringArray({"file"});
    }
    if (name == "SupportedMimeTypes") {
      return stringArray({std::begin(audioTypes), std::end(audioTypes)});
    }
  } else if (auto* value = self.playerProperty(name)) {
    return value;
  }
  g_set_error(error, G_DBUS_ERROR, G_DBUS_ERROR_UNKNOWN_PROPERTY, "Unknown property %s", property);
  return nullptr;
}

int Mpris::setProperty(GDBusConnection*, const char*, const char*, const char*, const char* property,
                       GVariant* value, GError** error, void* data) {
  const auto& h = static_cast<Mpris*>(data)->m_handlers;
  const std::string_view name = property;
  if (name == "Volume" && h.setVolume) {
    const double volume = g_variant_get_double(value);
    h.setVolume(std::isfinite(volume) ? std::clamp(volume, 0.0, 1.0) : 0.0);
    return TRUE;
  }
  if (name == "Shuffle" && h.setShuffle) {
    h.setShuffle(g_variant_get_boolean(value));
    return TRUE;
  }
  if (name == "LoopStatus" && h.setLoop) {
    h.setLoop(g_variant_get_string(value, nullptr));
    return TRUE;
  }
  if (name == "Rate") {
    return TRUE; // only 1.0 is supported; other rates are ignored as the spec allows
  }
  g_set_error(error, G_DBUS_ERROR, G_DBUS_ERROR_PROPERTY_READ_ONLY, "Property %s is read-only", property);
  return FALSE;
}

Mpris::Mpris(Handlers handlers) : m_handlers(std::move(handlers)) {
  GError* error = nullptr;
  m_connection = g_bus_get_sync(G_BUS_TYPE_SESSION, nullptr, &error);
  if (!m_connection) {
    g_printerr("rossignol: no session bus, media keys are unavailable: %s\n", error ? error->message : "");
    g_clear_error(&error);
    return;
  }
  auto* node = g_dbus_node_info_new_for_xml(introspection, nullptr);
  GDBusInterfaceVTable table{};
  table.method_call = &Mpris::methodCall;
  table.get_property = &Mpris::getProperty;
  table.set_property = &Mpris::setProperty;
  for (auto* const* info = node->interfaces; *info; ++info) {
    const bool app = std::string_view((*info)->name) == appInterface;
    const auto id = g_dbus_connection_register_object(m_connection, app ? appPath : objectPath, *info, &table, this,
                                                      nullptr, &error);
    if (id == 0) {
      g_printerr("rossignol: D-Bus registration failed: %s\n", error ? error->message : "");
      g_clear_error(&error);
    } else {
      m_registrations.push_back(id);
    }
  }
  g_dbus_node_info_unref(node);
  for (const char* name : {"org.mpris.MediaPlayer2.rossignol", appInterface}) {
    m_names.push_back(g_bus_own_name_on_connection(m_connection, name, G_BUS_NAME_OWNER_FLAGS_DO_NOT_QUEUE, nullptr,
                                                   nullptr, nullptr, nullptr));
  }
}

Mpris::~Mpris() {
  for (const auto name : m_names) {
    g_bus_unown_name(name);
  }
  if (m_connection) {
    for (const auto id : m_registrations) {
      g_dbus_connection_unregister_object(m_connection, id);
    }
    g_dbus_connection_flush_sync(m_connection, nullptr, nullptr);
    g_object_unref(m_connection);
  }
}

void Mpris::publish(const MprisState& state) {
  if (state == m_state) {
    return;
  }
  const auto previous = std::exchange(m_state, state);
  if (!m_connection) {
    return;
  }
  GVariantBuilder changed;
  g_variant_builder_init(&changed, G_VARIANT_TYPE("a{sv}"));
  const auto add = [&](const char* name, bool differs) {
    if (differs) {
      g_variant_builder_add(&changed, "{sv}", name, playerProperty(name));
    }
  };
  add("PlaybackStatus", previous.status != state.status);
  add("LoopStatus", previous.loop != state.loop);
  add("Shuffle", previous.shuffle != state.shuffle);
  add("Volume", std::abs(previous.volume - state.volume) > 1e-6);
  add("CanGoNext", previous.canNext != state.canNext);
  add("CanGoPrevious", previous.canPrevious != state.canPrevious);
  add("CanPlay", previous.canPlay != state.canPlay);
  add("CanPause", (previous.trackId >= 0) != (state.trackId >= 0));
  add("CanSeek", previous.canSeek != state.canSeek);
  const bool metadataChanged = previous.trackId != state.trackId || previous.title != state.title
                               || previous.artist != state.artist || previous.album != state.album
                               || previous.albumArtist != state.albumArtist || previous.genre != state.genre
                               || previous.url != state.url || previous.artUrl != state.artUrl
                               || previous.lengthUs != state.lengthUs || previous.trackNumber != state.trackNumber;
  add("Metadata", metadataChanged);
  g_dbus_connection_emit_signal(m_connection, nullptr, objectPath, "org.freedesktop.DBus.Properties",
                                "PropertiesChanged",
                                g_variant_new("(sa{sv}as)", playerInterface, &changed, nullptr), nullptr);
}

void Mpris::seeked(std::int64_t positionUs) {
  if (m_connection) {
    g_dbus_connection_emit_signal(m_connection, nullptr, objectPath, playerInterface, "Seeked",
                                  g_variant_new("(x)", static_cast<gint64>(positionUs)), nullptr);
  }
}

bool Mpris::forwardToRunning(const std::vector<std::string>& paths, bool play) {
  auto* connection = g_bus_get_sync(G_BUS_TYPE_SESSION, nullptr, nullptr);
  if (!connection) {
    return false;
  }
  auto* reply = g_dbus_connection_call_sync(connection, appInterface, appPath, appInterface, "Enqueue",
                                            g_variant_new("(@asb)", stringArray(paths), play), nullptr,
                                            G_DBUS_CALL_FLAGS_NO_AUTO_START, 3000, nullptr, nullptr);
  g_object_unref(connection);
  if (!reply) {
    return false;
  }
  g_variant_unref(reply);
  return true;
}

} // namespace rossignol
