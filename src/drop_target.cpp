#include "drop_target.h"

#include "wayland/wayland_connection.h"

#include <algorithm>
#include <array>
#include <chrono>
#include <fcntl.h>
#include <gio/gio.h>
#include <poll.h>
#include <unistd.h>

namespace rossignol {
namespace {

constexpr const char* uriList = "text/uri-list";
constexpr std::size_t maxBytes = 4U * 1024U * 1024U;
using Clock = std::chrono::steady_clock;

struct Transfer {
  int fd;
  std::string text;
  ~Transfer() { close(fd); }
};

struct Pending {
  DropTarget* target;
  std::weak_ptr<int> lifetime;
  wl_data_offer* offer;
};

void readAll(GTask* task, gpointer, gpointer data, GCancellable*) {
  auto& transfer = *static_cast<Transfer*>(data);
  const auto deadline = Clock::now() + std::chrono::seconds(5);
  std::array<char, 4096> buffer;
  while (Clock::now() < deadline) {
    pollfd event{transfer.fd, POLLIN, 0};
    const int ready = poll(&event, 1, 200);
    if (ready < 0 && errno != EINTR) {
      break;
    }
    if (ready <= 0) {
      continue;
    }
    const auto count = read(transfer.fd, buffer.data(), buffer.size());
    if (count < 0 && (errno == EINTR || errno == EAGAIN)) {
      continue;
    }
    if (count <= 0 || transfer.text.size() + static_cast<std::size_t>(count) > maxBytes) {
      g_task_return_boolean(task, count == 0);
      return;
    }
    transfer.text.append(buffer.data(), static_cast<std::size_t>(count));
  }
  g_task_return_boolean(task, false);
}

std::vector<std::filesystem::path> parseUriList(const std::string& text) {
  std::vector<std::filesystem::path> paths;
  std::size_t start = 0;
  while (start < text.size()) {
    auto end = text.find('\n', start);
    if (end == std::string::npos) {
      end = text.size();
    }
    std::string line = text.substr(start, end - start);
    start = end + 1;
    while (!line.empty() && (line.back() == '\r' || line.back() == ' ' || line.back() == '\0')) {
      line.pop_back();
    }
    if (line.empty() || line.front() == '#') {
      continue;
    }
    const std::unique_ptr<char, decltype(&g_free)> path(g_filename_from_uri(line.c_str(), nullptr, nullptr), g_free);
    if (path) {
      paths.emplace_back(path.get());
    }
  }
  return paths;
}

} // namespace

DropTarget::~DropTarget() = default;

void DropTarget::onGlobal(wl_registry* registry, std::uint32_t name, std::string_view interface,
                          std::uint32_t version) {
  if (interface == wl_data_device_manager_interface.name && !m_manager) {
    m_version = std::min<std::uint32_t>(version, 3);
    m_manager = static_cast<wl_data_device_manager*>(
        wl_registry_bind(registry, name, &wl_data_device_manager_interface, m_version));
  }
}

void DropTarget::start(Callbacks callbacks) {
  m_callbacks = std::move(callbacks);
  if (!m_manager || !m_connection.seat()) {
    return;
  }
  static constexpr wl_data_offer_listener offerListener{
      .offer = +[](void* data, wl_data_offer* offer, const char* mime) {
        auto& self = *static_cast<DropTarget*>(data);
        if (std::string_view(mime) == uriList) {
          self.m_offers[offer] = true;
        }
      },
      .source_actions = +[](void*, wl_data_offer*, std::uint32_t) {},
      .action = +[](void*, wl_data_offer*, std::uint32_t) {},
  };
  static constexpr wl_data_device_listener deviceListener{
      .data_offer = +[](void* data, wl_data_device*, wl_data_offer* offer) {
        auto* self = static_cast<DropTarget*>(data);
        self->m_offers.emplace(offer, false);
        wl_data_offer_add_listener(offer, &offerListener, self);
      },
      .enter = +[](void* data, wl_data_device*, std::uint32_t serial, wl_surface*, wl_fixed_t, wl_fixed_t,
                   wl_data_offer* offer) {
        auto& self = *static_cast<DropTarget*>(data);
        if (self.m_current && self.m_current != offer) {
          self.forgetOffer(self.m_current);
        }
        self.m_current = offer;
        const auto it = self.m_offers.find(offer);
        const bool usable = offer && it != self.m_offers.end() && it->second;
        wl_data_offer_accept(offer, serial, usable ? uriList : nullptr);
        if (usable && self.m_version >= 3) {
          wl_data_offer_set_actions(offer, WL_DATA_DEVICE_MANAGER_DND_ACTION_COPY,
                                    WL_DATA_DEVICE_MANAGER_DND_ACTION_COPY);
        }
        self.setHover(usable);
      },
      .leave = +[](void* data, wl_data_device*) {
        auto& self = *static_cast<DropTarget*>(data);
        self.forgetOffer(std::exchange(self.m_current, nullptr));
        self.setHover(false);
      },
      .motion = +[](void*, wl_data_device*, std::uint32_t, wl_fixed_t, wl_fixed_t) {},
      .drop = +[](void* data, wl_data_device*) {
        auto& self = *static_cast<DropTarget*>(data);
        self.setHover(false);
        self.receive();
      },
      .selection = +[](void* data, wl_data_device*, wl_data_offer* offer) {
        // Rossignol has no paste; drop clipboard offers right away.
        static_cast<DropTarget*>(data)->forgetOffer(offer);
      },
  };
  m_device = wl_data_device_manager_get_data_device(m_manager, m_connection.seat());
  wl_data_device_add_listener(m_device, &deviceListener, this);
}

void DropTarget::setHover(bool hover) {
  if (m_hover != hover) {
    m_hover = hover;
    if (m_callbacks.hover) {
      m_callbacks.hover(hover);
    }
  }
}

void DropTarget::receive() {
  auto* offer = std::exchange(m_current, nullptr);
  const auto it = m_offers.find(offer);
  int fds[2];
  if (!offer || it == m_offers.end() || !it->second || pipe2(fds, O_CLOEXEC | O_NONBLOCK) < 0) {
    forgetOffer(offer);
    return;
  }
  wl_data_offer_receive(offer, uriList, fds[1]);
  close(fds[1]);
  wl_display_flush(m_connection.display());
  auto* pending = new Pending{this, m_lifetime, offer};
  auto* task = g_task_new(nullptr, nullptr, +[](GObject*, GAsyncResult* result, gpointer data) {
    const std::unique_ptr<Pending> pending(static_cast<Pending*>(data));
    auto* task = G_TASK(result);
    const bool ok = g_task_propagate_boolean(task, nullptr);
    if (pending->lifetime.expired()) {
      return;
    }
    auto& self = *pending->target;
    auto& transfer = *static_cast<Transfer*>(g_task_get_task_data(task));
    if (self.m_offers.contains(pending->offer)) {
      if (ok && self.m_version >= 3) {
        wl_data_offer_finish(pending->offer);
      }
      self.forgetOffer(pending->offer);
    }
    if (ok && self.m_callbacks.dropped) {
      if (auto paths = parseUriList(transfer.text); !paths.empty()) {
        self.m_callbacks.dropped(std::move(paths));
      }
    }
  }, pending);
  g_task_set_task_data(task, new Transfer{fds[0], {}}, +[](gpointer ptr) { delete static_cast<Transfer*>(ptr); });
  g_task_run_in_thread(task, readAll);
  g_object_unref(task);
}

void DropTarget::forgetOffer(wl_data_offer* offer) {
  if (offer && m_offers.erase(offer)) {
    wl_data_offer_destroy(offer);
  }
}

void DropTarget::releaseGlobals() {
  m_lifetime.reset();
  m_current = nullptr;
  while (!m_offers.empty()) {
    forgetOffer(m_offers.begin()->first);
  }
  if (m_device) {
    if (m_version >= 2) {
      wl_data_device_release(m_device);
    } else {
      wl_data_device_destroy(m_device);
    }
    m_device = nullptr;
  }
  if (m_manager) {
    wl_data_device_manager_destroy(m_manager);
    m_manager = nullptr;
  }
}

} // namespace rossignol
