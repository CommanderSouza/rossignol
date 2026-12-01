#pragma once

#include "wayland/wayland_extension.h"

#include <filesystem>
#include <functional>
#include <map>
#include <memory>
#include <string>
#include <vector>
#include <wayland-client.h>

class WaylandConnection;

namespace rossignol {

// Accepts files dragged onto the window (text/uri-list), for example from Luciole.
class DropTarget final : public WaylandExtension {
public:
  struct Callbacks {
    std::function<void(bool)> hover;                                   // a usable drag entered or left
    std::function<void(std::vector<std::filesystem::path>)> dropped;   // local files and folders
  };

  explicit DropTarget(WaylandConnection& connection) : m_connection(connection) {}
  ~DropTarget() override;
  void start(Callbacks callbacks);
  void onGlobal(wl_registry*, std::uint32_t name, std::string_view interface, std::uint32_t version) override;
  void releaseGlobals() override;

private:
  void forgetOffer(wl_data_offer* offer);
  void setHover(bool hover);
  void receive();

  WaylandConnection& m_connection;
  Callbacks m_callbacks;
  wl_data_device_manager* m_manager = nullptr;
  std::uint32_t m_version = 0;
  wl_data_device* m_device = nullptr;
  std::map<wl_data_offer*, bool> m_offers; // offer -> carries text/uri-list
  wl_data_offer* m_current = nullptr;      // the drag over our surface
  bool m_hover = false;
  std::shared_ptr<int> m_lifetime = std::make_shared<int>(0);
};

} // namespace rossignol
