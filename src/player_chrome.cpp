#include "player.h"

#include "ui/builders.h"
#include "ui/controls/context_menu.h"
#include "ui/controls/image.h"
#include "wayland/wayland_connection.h"

#include <algorithm>
#include <cmath>
#include <format>
#include <linux/input-event-codes.h>

namespace rossignol {
namespace {

constexpr float paneMaxCover = 360.0F;
constexpr float spectrumHeight = 44.0F;
constexpr float compactCover = 112.0F;
constexpr float barGap = 3.0F;
constexpr float barWidth = 6.0F;
constexpr float spectrumFloorDb = -72.0F;
constexpr float spectrumFall = 0.08F; // fraction of full height per frame

std::unique_ptr<Button> iconButton(std::string glyph, std::string tooltip, std::function<void()> action,
                                   Button** out = nullptr, float height = Style::controlHeightSm) {
  return ui::button({.out = out, .glyph = std::move(glyph), .glyphSize = height > Style::controlHeight ? 22.0F
                                                                                                         : Style::baseGlyphSize,
                     .controlHeight = height, .variant = ButtonVariant::Ghost, .tooltip = std::move(tooltip),
                     .minWidth = height, .onClick = std::move(action)});
}

std::unique_ptr<Label> caption(std::string text, Label** out = nullptr) {
  return ui::label({.out = out, .text = std::move(text), .fontSize = Style::fontSizeCaption,
                    .color = colorSpecFromRole(ColorRole::OnSurfaceVariant), .maxLines = 1,
                    .ellipsize = TextEllipsize::End});
}

// A container whose children are all placed by hand in prepareFrame(). It must not lay its
// children out on its own: an automatic pass sizes lists and scroll views to their full content
// height, which throws away their scroll position.
class ManualBox final : public Box {
protected:
  void doLayout(Renderer&) override {}
};
class ManualNode final : public Node {
protected:
  void doLayout(Renderer&) override {}
};

void place(Renderer& renderer, Node& node, float x, float y, float width, float height) {
  node.arrange(renderer, {x, y, width, height});
}

} // namespace

void Player::buildScene() {
  m_root = std::make_unique<ManualBox>();
  m_root->setFill(colorSpecFromRole(ColorRole::Surface));
  m_root->setAnimationManager(&m_animations);
  buildNowPlaying();
  buildPlaylist();
  buildHeader();
  m_root->addChild(ui::row(
      {.out = &m_notice, .align = FlexAlign::Center, .padding = Style::spaceMd,
       .fill = colorSpecFromRole(ColorRole::SurfaceContainerHigh), .styleRadius = Style::radiusLg, .visible = false},
      ui::label({.out = &m_noticeText, .fontSize = Style::fontSizeBody, .maxLines = 3,
                 .textAlign = TextAlign::Center})));
  m_notice->setZIndex(5);
  buildMenu();
  buildShortcuts();
}

void Player::buildHeader() {
  auto header = ui::box({.out = &m_header, .fill = colorSpecFromRole(ColorRole::SurfaceContainer)});
  header->addChild(ui::row({.out = &m_headerLeft, .align = FlexAlign::Center, .gap = Style::spaceXs},
                           iconButton("playlist-add", "Add files (Ctrl+O)", [this] { choose(false); }),
                           iconButton("folder-plus", "Add folder (Ctrl+Shift+O)", [this] { choose(true); })));
  header->addChild(ui::row(
      {.out = &m_headerRight, .align = FlexAlign::Center, .gap = Style::spaceXs},
      iconButton("search", "Filter playlist (Ctrl+F)", [this] { setFilter(!m_filterBar->visible()); },
                 &m_filterButton),
      iconButton("dots-vertical", "Main menu (F10)", [this] { setMenu(!m_menuFrame->visible()); }, &m_menuButton)));
  header->addChild(ui::label({.out = &m_title, .text = "", .fontSize = Style::fontSizeBody,
                             .fontWeight = FontWeight::SemiBold, .color = colorSpecFromRole(ColorRole::OnSurface),
                             .maxLines = 1, .textAlign = TextAlign::Center, .ellipsize = TextEllipsize::End}));
  m_root->addChild(std::move(header));
}

void Player::buildNowPlaying() {
  auto pane = ui::box({.out = &m_nowPane, .fill = colorSpecFromRole(ColorRole::SurfaceContainerLow)});
  pane->setClipChildren(true);

  auto frame = ui::box({.out = &m_coverFrame, .fill = colorSpecFromRole(ColorRole::SurfaceContainerHigh),
                        .styleRadius = Style::radiusXl});
  frame->setClipChildren(true);
  frame->addChild(ui::glyph({.out = &m_coverGlyph, .glyph = "vinyl", .glyphSize = 64.0F,
                             .color = colorSpecFromRole(ColorRole::OnSurfaceVariant, 0.6F)}));
  auto cover = ui::image({.out = &m_cover, .fit = ImageFit::Cover});
  cover->setStyleRadius(Style::radiusXl);
  cover->setVisible(false);
  frame->addChild(std::move(cover));
  pane->addChild(std::move(frame));

  pane->addChild(ui::column(
      {.out = &m_info, .align = FlexAlign::Stretch, .gap = 2.0F},
      ui::label({.out = &m_trackTitle, .text = "Nothing playing", .fontSize = Style::fontSizeHeader,
                 .fontWeight = FontWeight::SemiBold, .color = colorSpecFromRole(ColorRole::OnSurface), .maxLines = 2,
                 .ellipsize = TextEllipsize::End}),
      ui::label({.out = &m_trackArtist, .fontSize = Style::fontSizeTitle,
                 .color = colorSpecFromRole(ColorRole::Primary), .maxLines = 1, .ellipsize = TextEllipsize::End}),
      ui::label({.out = &m_trackAlbum, .fontSize = Style::fontSizeBody,
                 .color = colorSpecFromRole(ColorRole::OnSurfaceVariant), .maxLines = 1,
                 .ellipsize = TextEllipsize::End}),
      ui::label({.out = &m_trackFormat, .fontSize = Style::fontSizeMini,
                 .color = colorSpecFromRole(ColorRole::OnSurfaceVariant, 0.8F), .maxLines = 1,
                 .ellipsize = TextEllipsize::End})));

  auto spectrum = std::make_unique<Node>();
  m_spectrum = spectrum.get();
  spectrum->setHitTestVisible(false);
  spectrum->setClipChildren(true);
  pane->addChild(std::move(spectrum));

  pane->addChild(ui::slider({.out = &m_seek, .minValue = 0.0, .maxValue = 1.0, .step = 0.0, .value = 0.0,
                             .trackHeight = 6.0F, .thumbSize = 14.0F, .controlHeight = 24.0F,
                             .wheelAdjustEnabled = false,
                             .onDragEnd = [this] {
                               if (!m_syncing) {
                                 seekTo(static_cast<std::int64_t>(m_seek->value()));
                               }
                             }}));
  pane->addChild(caption("0:00", &m_elapsed));
  pane->addChild(caption("0:00", &m_remaining));
  m_elapsed->setFontFeatures("tnum");
  m_remaining->setFontFeatures("tnum");
  m_remaining->setTextAlign(TextAlign::End);

  pane->addChild(ui::row(
      {.out = &m_transport, .align = FlexAlign::Center, .gap = Style::spaceSm},
      iconButton("arrows-shuffle", "Shuffle (S)", [this] { setShuffle(!m_shuffle); }, &m_shuffleButton),
      iconButton("player-skip-back-filled", "Previous (Z, Ctrl+←)", [this] { previous(); }, &m_previousButton,
                 Style::controlHeight),
      ui::button({.out = &m_playButton, .glyph = "player-play-filled", .glyphSize = 24.0F,
                  .controlHeight = 52.0F, .variant = ButtonVariant::Primary, .tooltip = "Play / pause (Space)",
                  .minWidth = 52.0F, .styleRadius = 26.0F, .onClick = [this] { playPause(); }}),
      iconButton("player-skip-forward-filled", "Next (B, Ctrl+→)", [this] { next(); }, &m_nextButton,
                 Style::controlHeight),
      iconButton("repeat", "Repeat (R)", [this] {
        setRepeat(m_repeat == Repeat::Off ? Repeat::All : m_repeat == Repeat::All ? Repeat::One : Repeat::Off);
      }, &m_repeatButton)));

  pane->addChild(ui::row(
      {.out = &m_volumeRow, .align = FlexAlign::Center, .gap = Style::spaceXs},
      iconButton("volume", "Mute (M)", [this] { setMuted(!m_muted); }, &m_muteButton),
      ui::slider({.out = &m_volumeSlider, .minValue = 0.0, .maxValue = 100.0, .step = 1.0, .value = m_volume * 100.0,
                  .trackHeight = 6.0F, .thumbSize = 14.0F, .controlHeight = Style::controlHeightSm,
                  .width = 150.0F, .onValueChanged = [this](double value) {
                    if (!m_syncing) {
                      setVolume(value / 100.0);
                    }
                  }})));
  m_root->addChild(std::move(pane));
}

void Player::buildPlaylist() {
  auto pane = std::make_unique<ManualBox>();
  m_listPane = pane.get();
  pane->setFill(colorSpecFromRole(ColorRole::Surface));
  pane->setClipChildren(true);

  auto bar = ui::box({.out = &m_filterBar, .fill = colorSpecFromRole(ColorRole::SurfaceContainerLow),
                      .visible = false});
  bar->addChild(ui::row(
      {.out = &m_filterRow, .align = FlexAlign::Center, .gap = Style::spaceXs},
      ui::input({.out = &m_filterInput, .placeholder = "Filter by title, artist or album",
                 .controlHeight = Style::controlHeightSm, .clearButtonEnabled = true, .flexGrow = 1.0F,
                 .onChange = [this](const std::string& text) {
                   m_query = text;
                   rebuildView();
                 }}),
      ui::label({.out = &m_filterCount, .fontSize = Style::fontSizeCaption,
                 .color = colorSpecFromRole(ColorRole::OnSurfaceVariant), .minWidth = 64.0F,
                 .textAlign = TextAlign::Center}),
      iconButton("x", "Close (Esc)", [this] { setFilter(false); })));
  pane->addChild(std::move(bar));

  pane->addChild(ui::virtualListView({.out = &m_list, .itemGap = 2.0F, .overscanItems = 6, .adapter = &m_adapter}));

  pane->addChild(ui::column(
      {.out = &m_empty, .align = FlexAlign::Center, .gap = Style::spaceMd, .visible = false},
      ui::glyph({.glyph = "playlist", .glyphSize = 56.0F,
                 .color = colorSpecFromRole(ColorRole::OnSurfaceVariant, 0.7F)}),
      ui::label({.out = &m_emptyText, .fontSize = Style::fontSizeBody,
                 .color = colorSpecFromRole(ColorRole::OnSurfaceVariant), .maxLines = 4,
                 .textAlign = TextAlign::Center}),
      ui::row({.align = FlexAlign::Center, .gap = Style::spaceSm},
              ui::button({.text = "Add Files", .glyph = "playlist-add", .controlHeight = Style::controlHeightSm,
                          .variant = ButtonVariant::Primary, .onClick = [this] { choose(false); }}),
              ui::button({.text = "Add Folder", .glyph = "folder-plus", .controlHeight = Style::controlHeightSm,
                          .variant = ButtonVariant::Ghost, .onClick = [this] { choose(true); }}))));

  pane->addChild(ui::row({.out = &m_footer, .align = FlexAlign::Center, .gap = Style::spaceSm,
                          .paddingH = Style::spaceMd, .fill = colorSpecFromRole(ColorRole::SurfaceContainerLow)},
                         caption("", &m_footerText)));
  m_footerText->setFlexGrow(1.0F);

  // Outline shown around the playlist while files are dragged over the window.
  auto zone = ui::box({.out = &m_dropZone, .border = colorSpecFromRole(ColorRole::Primary), .borderWidth = 2.0F,
                       .styleRadius = Style::radiusXl, .visible = false});
  zone->setZIndex(4);
  zone->setHitTestVisible(false);
  pane->addChild(std::move(zone));
  m_root->addChild(std::move(pane));
}

void Player::buildMenu() {
  auto dismiss = ui::inputArea({.out = &m_menuDismiss, .acceptedButtons = InputArea::buttonMask(BTN_LEFT),
                                .visible = false, .onPress = [this](const InputArea::PointerData& event) {
                                  if (event.pressed) {
                                    setMenu(false);
                                  }
                                }});
  dismiss->setZIndex(10);
  m_root->addChild(std::move(dismiss));
  auto frame = ui::box({.out = &m_menuFrame, .fill = colorSpecFromRole(ColorRole::SurfaceContainerHigh),
                        .styleRadius = Style::radiusLg, .visible = false});
  frame->setZIndex(11);
  auto menu = std::make_unique<ContextMenuControl>();
  m_menu = menu.get();
  menu->setCompact(true);
  menu->setMenuWidth(280.0F);
  menu->setOnActivate([this](const ContextMenuControlEntry& entry) {
    setMenu(false);
    runMenuAction(static_cast<MenuAction>(entry.id));
  });
  frame->addChild(std::move(menu));
  m_root->addChild(std::move(frame));
}

void Player::buildShortcuts() {
  auto shade = ui::box({.out = &m_shortcutsShade, .fill = colorSpecFromRole(ColorRole::Scrim, 0.56F),
                        .visible = false});
  shade->setZIndex(20);
  shade->addChild(ui::inputArea({.acceptedButtons = InputArea::buttonMask(BTN_LEFT),
                                 .onPress = [this](const InputArea::PointerData& event) {
                                   if (event.pressed) {
                                     setShortcuts(false);
                                   }
                                 }}));
  auto dialog = ui::column({.out = &m_shortcuts, .align = FlexAlign::Stretch, .gap = Style::spaceMd,
                            .padding = Style::spaceLg, .fill = colorSpecFromRole(ColorRole::SurfaceContainerHigh),
                            .styleRadius = Style::radiusLg});
  dialog->addChild(ui::row({.align = FlexAlign::Center},
                           ui::label({.text = "Keyboard Shortcuts", .fontSize = Style::fontSizeTitle,
                                      .fontWeight = FontWeight::SemiBold, .flexGrow = 1.0F}),
                           iconButton("x", "Close (Esc)", [this] { setShortcuts(false); })));
  const auto group = [&dialog](std::initializer_list<std::pair<const char*, const char*>> rows) {
    auto card = ui::column({.align = FlexAlign::Stretch, .gap = Style::spaceXs, .padding = Style::spaceMd,
                            .fill = colorSpecFromRole(ColorRole::SurfaceContainer), .styleRadius = Style::radiusLg});
    for (const auto& [action, keys] : rows) {
      card->addChild(ui::row(
          {.align = FlexAlign::Center, .gap = Style::spaceMd},
          ui::label({.text = action, .fontSize = Style::fontSizeCaption, .flexGrow = 1.0F}),
          ui::label({.text = keys, .fontSize = Style::fontSizeCaption,
                     .color = colorSpecFromRole(ColorRole::OnSurfaceVariant), .textAlign = TextAlign::End})));
    }
    dialog->addChild(std::move(card));
  };
  group({{"Play / pause", "Space, X / C"},
         {"Previous / next track", "Z / B, Ctrl+← / Ctrl+→"},
         {"Stop", "V"},
         {"Seek 5 s / 30 s", "← / →, Shift+← / Shift+→"},
         {"Volume", "+ / −, Ctrl+↑ / Ctrl+↓"},
         {"Mute", "M"},
         {"Shuffle / repeat", "S / R"}});
  group({{"Select / play track", "↑ / ↓, Enter, double-click"},
         {"Move track", "Alt+↑ / Alt+↓"},
         {"Remove track", "Delete"},
         {"Show playing track", "Ctrl+L"},
         {"Filter", "Ctrl+F"}});
  group({{"Add files / folder", "Ctrl+O / Ctrl+Shift+O"},
         {"Main menu / fullscreen", "F10 / F11"},
         {"Close window", "Ctrl+W"}});
  shade->addChild(std::move(dialog));
  m_root->addChild(std::move(shade));
}

void Player::layoutHeader(float width) {
  auto& renderer = m_surface.renderTarget().renderer();
  place(renderer, *m_header, 0, 0, width, headerHeight);
  const float pad = Style::spaceSm;
  const float left = m_headerLeft->measure(renderer, {}).width;
  const float right = m_headerRight->measure(renderer, {}).width;
  place(renderer, *m_headerLeft, pad, 0, left, headerHeight);
  place(renderer, *m_headerRight, width - pad - right, 0, right, headerHeight);
  const float reserve = pad * 2 + std::max(left, right);
  m_title->setMaxWidth(std::max(1.0F, width - 2 * reserve));
  m_title->measure(renderer);
  place(renderer, *m_title, reserve, (headerHeight - m_title->height()) / 2, m_title->maxWidth(), m_title->height());
}

void Player::layoutNowPlaying(float x, float y, float width, float height, bool wide) {
  auto& renderer = m_surface.renderTarget().renderer();
  const float pad = wide ? Style::spaceLg + Style::spaceXs : Style::spaceMd;
  const float inner = std::max(1.0F, width - 2 * pad);
  const auto align = wide ? TextAlign::Center : TextAlign::Start;
  for (auto* label : {m_trackTitle, m_trackArtist, m_trackAlbum, m_trackFormat}) {
    label->setTextAlign(align);
  }

  const float transportHeight = m_transport->measure(renderer, {}).height;
  const float volumeWidth = m_volumeRow->measure(renderer, {}).width;
  const float volumeHeight = m_volumeRow->measure(renderer, {}).height;
  const float timeHeight = static_cast<Node*>(m_elapsed)->measure(renderer, {}).height;
  const float seekHeight = 24.0F;

  if (wide) {
    const float infoWidth = inner;
    m_info->setFlexGrow(0.0F);
    const float infoHeight = m_info->measure(renderer, {.minWidth = infoWidth, .maxWidth = infoWidth}).height;
    const float fixed = infoHeight + Style::spaceLg + spectrumHeight + Style::spaceMd + seekHeight + timeHeight
                        + Style::spaceMd + transportHeight + Style::spaceMd + volumeHeight;
    const float side = std::clamp(std::min(inner, height - 2 * pad - fixed - Style::spaceLg), 0.0F, paneMaxCover);
    const bool showCover = side >= 96.0F;
    const float total = (showCover ? side + Style::spaceLg : 0.0F) + fixed;
    float top = y + std::max(pad, (height - total) / 2);
    place(renderer, *m_nowPane, x, y, width, height);
    // Children of the pane use pane-local coordinates.
    top -= y;
    m_coverFrame->setVisible(showCover);
    if (showCover) {
      place(renderer, *m_coverFrame, (width - side) / 2, top, side, side);
      top += side + Style::spaceLg;
    }
    place(renderer, *m_info, pad, top, infoWidth, infoHeight);
    top += infoHeight + Style::spaceLg;
    layoutSpectrum(pad, top, inner, spectrumHeight);
    top += spectrumHeight + Style::spaceMd;
    place(renderer, *m_seek, pad, top, inner, seekHeight);
    top += seekHeight;
    place(renderer, *m_elapsed, pad, top, inner / 2, timeHeight);
    place(renderer, *m_remaining, pad + inner / 2, top, inner / 2, timeHeight);
    top += timeHeight + Style::spaceMd;
    const float transportWidth = m_transport->measure(renderer, {}).width;
    place(renderer, *m_transport, (width - transportWidth) / 2, top, transportWidth, transportHeight);
    top += transportHeight + Style::spaceMd;
    place(renderer, *m_volumeRow, (width - volumeWidth) / 2, top, volumeWidth, volumeHeight);
  } else {
    // Compact: cover and text side by side, then the spectrum, seek bar and controls.
    const float side = compactCover;
    const float textWidth = std::max(1.0F, inner - side - Style::spaceMd);
    const float infoHeight = m_info->measure(renderer, {.minWidth = textWidth, .maxWidth = textWidth}).height;
    const float headHeight = std::max(side, infoHeight);
    const float transportWidth = m_transport->measure(renderer, {}).width;
    const bool oneRow = transportWidth + volumeWidth + Style::spaceLg <= inner;
    const float controls = oneRow ? std::max(transportHeight, volumeHeight)
                                  : transportHeight + Style::spaceSm + volumeHeight;
    const float paneHeight = std::min(height, pad + headHeight + Style::spaceMd + spectrumHeight * 0.75F
                                                  + Style::spaceSm + seekHeight + timeHeight + Style::spaceSm
                                                  + controls + pad);
    place(renderer, *m_nowPane, x, y, width, paneHeight);
    float top = pad;
    m_coverFrame->setVisible(true);
    place(renderer, *m_coverFrame, pad, top, side, side);
    place(renderer, *m_info, pad + side + Style::spaceMd, top + (headHeight - infoHeight) / 2, textWidth, infoHeight);
    top += headHeight + Style::spaceMd;
    layoutSpectrum(pad, top, inner, spectrumHeight * 0.75F);
    top += spectrumHeight * 0.75F + Style::spaceSm;
    place(renderer, *m_seek, pad, top, inner, seekHeight);
    top += seekHeight;
    place(renderer, *m_elapsed, pad, top, inner / 2, timeHeight);
    place(renderer, *m_remaining, pad + inner / 2, top, inner / 2, timeHeight);
    top += timeHeight + Style::spaceSm;
    if (oneRow) {
      const float rowHeight = std::max(transportHeight, volumeHeight);
      place(renderer, *m_transport, pad, top + (rowHeight - transportHeight) / 2, transportWidth, transportHeight);
      place(renderer, *m_volumeRow, pad + inner - volumeWidth, top + (rowHeight - volumeHeight) / 2, volumeWidth,
            volumeHeight);
    } else {
      place(renderer, *m_transport, (width - transportWidth) / 2, top, transportWidth, transportHeight);
      place(renderer, *m_volumeRow, (width - volumeWidth) / 2, top + transportHeight + Style::spaceSm, volumeWidth,
            volumeHeight);
    }
  }
  if (m_coverFrame->visible()) {
    const float side = m_coverFrame->width();
    place(renderer, *m_cover, 0, 0, side, side);
    const auto glyph = static_cast<Node*>(m_coverGlyph)->measure(renderer, {});
    place(renderer, *m_coverGlyph, (side - glyph.width) / 2, (side - glyph.height) / 2, glyph.width, glyph.height);
  }
}

void Player::layoutSpectrum(float x, float y, float width, float height) {
  auto& renderer = m_surface.renderTarget().renderer();
  m_spectrum->setVisible(m_spectrumOn);
  place(renderer, *m_spectrum, x, y, width, height);
  if (!m_spectrumOn) {
    return;
  }
  const auto count = static_cast<std::size_t>(std::clamp((width + barGap) / (barWidth + barGap), 8.0F, 72.0F));
  const auto bar = colorSpecFromRole(ColorRole::Primary);
  while (m_barNodes.size() < count) {
    auto node = ui::box({.fill = bar, .radius = 2.0F});
    m_barNodes.push_back(static_cast<Box*>(m_spectrum->addChild(std::move(node))));
  }
  while (m_barNodes.size() > count) {
    m_spectrum->removeChild(m_barNodes.back());
    m_barNodes.pop_back();
  }
  m_bars.resize(count, 0.0F);
  const float step = width / static_cast<float>(count);
  const float w = std::max(1.0F, step - barGap);
  for (std::size_t i = 0; i < count; ++i) {
    // A small resting dot keeps the bar row visible while paused.
    const float h = std::max(3.0F, m_bars[i] * height);
    auto* node = m_barNodes[i];
    node->setOpacity(0.45F + 0.55F * m_bars[i]);
    place(renderer, *node, static_cast<float>(i) * step + barGap / 2, height - h, w, h);
  }
}

void Player::layoutPlaylist(float x, float y, float width, float height) {
  auto& renderer = m_surface.renderTarget().renderer();
  place(renderer, *m_listPane, x, y, width, height);
  float top = 0.0F;
  const float pad = Style::spaceSm;
  if (m_filterBar->visible()) {
    const float barHeight = Style::controlHeightSm + 2 * Style::spaceXs;
    place(renderer, *m_filterBar, 0, 0, width, barHeight);
    place(renderer, *m_filterRow, pad, Style::spaceXs, width - 2 * pad, Style::controlHeightSm);
    top += barHeight;
  }
  const float footerHeight = 30.0F;
  place(renderer, *m_footer, 0, height - footerHeight, width, footerHeight);
  const float listHeight = std::max(1.0F, height - top - footerHeight);
  place(renderer, *m_list, pad, top + Style::spaceXs, width - 2 * pad, listHeight - 2 * Style::spaceXs);
  if (m_dropZone->visible()) {
    const float inset = Style::spaceXs;
    place(renderer, *m_dropZone, inset, inset, width - 2 * inset, height - 2 * inset);
  }
  if (m_empty->visible()) {
    m_emptyText->setMaxWidth(std::min(width - 2 * Style::spaceLg, 360.0F));
    const auto size = m_empty->measure(renderer, {.maxWidth = width - 2 * Style::spaceLg});
    place(renderer, *m_empty, (width - size.width) / 2, top + (listHeight - size.height) / 2, size.width,
          size.height);
  }
}

void Player::setDropHover(bool hover) {
  m_dropZone->setVisible(hover);
  m_surface.requestLayout();
}

void Player::setMenu(bool open) {
  if (open) {
    const bool any = !m_tracks.empty();
    m_menu->setEntries({
        {.id = static_cast<int>(MenuAction::AddFiles), .label = "Add Files…", .glyph = "playlist-add",
         .shortcut = "Ctrl+O"},
        {.id = static_cast<int>(MenuAction::AddFolder), .label = "Add Folder…", .glyph = "folder-plus",
         .shortcut = "Ctrl+Shift+O"},
        {.label = "", .separator = true},
        {.id = static_cast<int>(MenuAction::SortAlbum), .label = "Sort by Album", .enabled = any,
         .glyph = "disc"},
        {.id = static_cast<int>(MenuAction::SortTitle), .label = "Sort by Title", .enabled = any,
         .glyph = "sort-ascending-letters"},
        {.id = static_cast<int>(MenuAction::SortPath), .label = "Sort by File Name", .enabled = any,
         .glyph = "file-music"},
        {.id = static_cast<int>(MenuAction::Reverse), .label = "Reverse Order", .enabled = any,
         .glyph = "arrows-sort"},
        {.id = static_cast<int>(MenuAction::RemoveMissing), .label = "Remove Missing Files", .enabled = any,
         .glyph = "playlist-x"},
        {.id = static_cast<int>(MenuAction::Clear), .label = "Clear Playlist", .enabled = any, .glyph = "clear-all"},
        {.label = "", .separator = true},
        {.id = static_cast<int>(MenuAction::Spectrum), .label = "Spectrum", .checkmark = true,
         .toggleState = m_spectrumOn ? 1 : 0, .glyph = "chart-bar"},
        {.id = static_cast<int>(MenuAction::Folder), .label = "Open Containing Folder", .enabled = m_current >= 0,
         .glyph = "folder"},
        {.id = static_cast<int>(MenuAction::Shortcuts), .label = "Keyboard Shortcuts", .glyph = "keyboard",
         .shortcut = "F1"},
    });
    m_input.setFocus(nullptr);
    m_menu->setHighlightedIndex(0);
  }
  m_menuDismiss->setVisible(open);
  m_menuFrame->setVisible(open);
  m_surface.requestLayout();
}

void Player::runMenuAction(MenuAction action) {
  switch (action) {
  case MenuAction::AddFiles: choose(false); break;
  case MenuAction::AddFolder: choose(true); break;
  case MenuAction::SortAlbum:
  case MenuAction::SortTitle:
  case MenuAction::SortPath:
  case MenuAction::Reverse: sortPlaylist(action); break;
  case MenuAction::RemoveMissing: removeMissing(); break;
  case MenuAction::Clear: clearPlaylist(); break;
  case MenuAction::Spectrum:
    m_spectrumOn = !m_spectrumOn;
    m_engine->setSpectrumEnabled(m_spectrumOn);
    std::ranges::fill(m_bars, 0.0F);
    updateSpectrumTimer();
    scheduleSave();
    m_surface.requestLayout();
    break;
  case MenuAction::Folder: openFolder(); break;
  case MenuAction::Shortcuts: setShortcuts(true); break;
  }
}

void Player::setShortcuts(bool open) {
  m_input.setFocus(nullptr);
  m_shortcutsShade->setVisible(open);
  m_surface.requestLayout();
}

void Player::syncTransport() {
  const bool playing = m_engine->state() == Engine::State::Playing;
  const bool any = !m_tracks.empty();
  m_playButton->setGlyph(playing ? "player-pause-filled" : "player-play-filled");
  m_playButton->setEnabled(any);
  m_previousButton->setEnabled(any);
  m_nextButton->setEnabled(any);
  m_shuffleButton->setSelected(m_shuffle);
  m_repeatButton->setGlyph(m_repeat == Repeat::One ? "repeat-once" : "repeat");
  m_repeatButton->setSelected(m_repeat != Repeat::Off);
  m_repeatButton->setTooltip(m_repeat == Repeat::Off   ? "Repeat: off (R)"
                             : m_repeat == Repeat::All ? "Repeat: playlist (R)"
                                                       : "Repeat: track (R)");
  m_muteButton->setGlyph(m_muted || m_volume <= 0.0 ? "volume-off" : m_volume < 0.5 ? "volume-2" : "volume");
  m_muteButton->setSelected(m_muted);
  m_syncing = true;
  m_volumeSlider->setValue(m_volume * 100.0);
  m_syncing = false;
  m_seek->setEnabled(m_engine->loaded());
  m_filterButton->setSelected(m_filterBar->visible());
}

void Player::syncNowPlaying() {
  const bool has = m_current >= 0 && m_current < static_cast<int>(m_tracks.size());
  if (!has) {
    m_trackTitle->setText(m_tracks.empty() ? "Nothing playing" : "Ready");
    m_trackArtist->setText(m_tracks.empty() ? "" : std::format("{} tracks in the playlist", m_tracks.size()));
    m_trackAlbum->setText("");
    m_trackFormat->setText("");
    m_title->setText(""); // the header names what is playing, never the app
    m_surface.setTitle("Rossignol");
    m_surface.requestLayout();
    return;
  }
  const auto& track = m_tracks[m_current];
  const auto title = track.displayTitle();
  const auto artist = track.displayArtist();
  m_trackTitle->setText(title);
  m_trackArtist->setText(artist.empty() ? "Unknown artist" : artist);
  std::string album = track.album;
  if (track.year > 0) {
    album += album.empty() ? std::to_string(track.year) : std::format(" · {}", track.year);
  }
  m_trackAlbum->setText(album);
  m_trackFormat->setText(track.formatLine());
  const auto heading = artist.empty() ? title : std::format("{} — {}", title, artist);
  m_title->setText(heading);
  m_surface.setTitle(std::format("{} · Rossignol", heading));
  m_surface.requestLayout();
}

void Player::syncPosition() {
  const bool has = m_current >= 0 && m_current < static_cast<int>(m_tracks.size());
  std::int64_t duration = has ? m_engine->durationMs() : 0;
  if (duration <= 0 && has) {
    duration = m_tracks[m_current].durationMs;
  }
  std::int64_t position = 0;
  if (has) {
    position = m_engine->loaded() ? m_engine->positionMs() : m_lastPositionMs;
    m_lastPositionMs = position;
  }
  if (!m_seek->dragging()) {
    m_syncing = true;
    m_seek->setRange(0.0, static_cast<double>(std::max<std::int64_t>(1, duration)));
    m_seek->setValue(static_cast<double>(std::clamp<std::int64_t>(position, 0, std::max<std::int64_t>(1, duration))));
    m_syncing = false;
  }
  const auto shown = m_seek->dragging() ? static_cast<std::int64_t>(m_seek->value()) : position;
  m_elapsed->setText(formatDuration(shown));
  m_remaining->setText(duration > 0 ? std::format("−{}", formatDuration(std::max<std::int64_t>(0, duration - shown)))
                                    : std::string("0:00"));
  m_surface.requestLayout();
}

void Player::updateSpectrumTimer() {
  const bool playing = m_engine->state() == Engine::State::Playing;
  const bool settling = std::ranges::any_of(m_bars, [](float bar) { return bar > 0.0F; });
  if (m_spectrumOn && (playing || settling)) {
    if (!m_spectrumTimer.active()) {
      m_spectrumTimer.startRepeating(std::chrono::milliseconds(33), [this] { tickSpectrum(); });
    }
  } else {
    m_spectrumTimer.stop();
  }
}

void Player::tickSpectrum() {
  const bool fresh = m_engine->takeSpectrum(m_magnitudes);
  const std::size_t count = m_bars.size();
  if (count == 0) {
    return;
  }
  const bool has = m_current >= 0 && m_current < static_cast<int>(m_tracks.size());
  const double rate = has && m_tracks[m_current].sampleRate > 0 ? m_tracks[m_current].sampleRate : 44100.0;
  const double bandWidth = rate / 2.0 / Engine::spectrumBands;
  const bool playing = m_engine->state() == Engine::State::Playing;
  // Bars are spaced logarithmically from 40 Hz to 16 kHz, like the ear hears them.
  constexpr double low = 40.0;
  const double high = std::min(16000.0, rate / 2.0);
  for (std::size_t i = 0; i < count; ++i) {
    float target = 0.0F;
    if (fresh && playing && !m_magnitudes.empty()) {
      const double f0 = low * std::pow(high / low, static_cast<double>(i) / count);
      const double f1 = low * std::pow(high / low, static_cast<double>(i + 1) / count);
      auto first = static_cast<std::size_t>(f0 / bandWidth);
      auto last = std::max(first + 1, static_cast<std::size_t>(std::ceil(f1 / bandWidth)));
      first = std::min(first, m_magnitudes.size() - 1);
      last = std::min(last, m_magnitudes.size());
      float peak = spectrumFloorDb;
      for (auto band = first; band < last; ++band) {
        peak = std::max(peak, m_magnitudes[band]);
      }
      // Treble carries less energy; tilt it up a little so the right side moves too.
      peak += static_cast<float>(3.0 * std::log2(std::max(1.0, f0 / 1000.0)));
      target = std::clamp((peak - spectrumFloorDb) / -spectrumFloorDb, 0.0F, 1.0F);
    }
    auto& bar = m_bars[i];
    if (fresh && playing) {
      bar = std::max(target, bar - spectrumFall);
    } else if (!playing || !fresh) {
      bar = std::max(fresh ? target : 0.0F, bar - spectrumFall * (playing ? 0.5F : 1.0F));
    }
  }
  updateSpectrumTimer();
  m_surface.requestLayout();
}

} // namespace rossignol
