project('rossignol', 'c', 'cpp',
  version: '0.1.0',
  meson_version: '>=1.3',
  default_options: ['cpp_std=c++23', 'warning_level=2', 'buildtype=release'],
)

add_project_arguments('-Wno-missing-field-initializers', language: 'cpp')

toolkit = subproject('luciole')
asset_install_dir = get_option('datadir') / 'rossignol' / 'assets'
subdir('assets/fonts')

app_id = 'local.rossignol.Player'

# Audio types GStreamer plays with the usual Arch plugin set (base, good, libav).
audio_types = [
  'audio/aac', 'audio/flac', 'audio/mp4', 'audio/mpeg', 'audio/ogg', 'audio/opus', 'audio/vnd.wave',
  'audio/wav', 'audio/webm', 'audio/x-aiff', 'audio/x-ape', 'audio/x-flac', 'audio/x-m4a', 'audio/x-matroska',
  'audio/x-musepack', 'audio/x-opus+ogg', 'audio/x-vorbis+ogg', 'audio/x-wav',
  'audio/x-wavpack', 'audio/x-ms-wma',
]

conf = configuration_data()
conf.set_quoted('ROSSIGNOL_VERSION', meson.project_version())
conf.set_quoted('ROSSIGNOL_APP_ID', app_id)
conf.set_quoted('ROSSIGNOL_INSTALL_ASSETS_DIR', get_option('prefix') / asset_install_dir)
conf.set('ROSSIGNOL_AUDIO_TYPES', '"' + '", "'.join(audio_types) + '"')
configure_file(output: 'rossignol_config.h', configuration: conf)

gio = dependency('gio-2.0')
gst = dependency('gstreamer-1.0', version: '>=1.24')
gst_audio = dependency('gstreamer-audio-1.0')
taglib = dependency('taglib', version: '>=2.0')
json = dependency('nlohmann_json')
threads = dependency('threads')

core_lib = static_library('rossignol-core',
  ['src/library.cpp', 'src/session.cpp', 'src/cover.cpp'],
  dependencies: [gio, taglib, json, threads],
)
core_dep = declare_dependency(
  link_with: core_lib,
  include_directories: include_directories('src'),
  dependencies: [gio, taglib, json, threads],
)

executable('rossignol',
  [
    'src/main.cpp',
    'src/drop_target.cpp',
    'src/engine.cpp',
    'src/mpris.cpp',
    'src/player.cpp',
    'src/player_chrome.cpp',
    'src/player_files.cpp',
    'src/player_list.cpp',
  ],
  dependencies: [
    toolkit.get_variable('rossignol_ui_dep'),
    core_dep,
    gst,
    gst_audio,
    dependency('gio-unix-2.0'),
    dependency('libportal'),
  ],
  install: true,
)

configure_file(
  input: 'assets/' + app_id + '.desktop.in',
  output: app_id + '.desktop',
  configuration: {'mime_types': ';'.join(audio_types) + ';'},
  install_dir: get_option('datadir') / 'applications',
)
install_data('assets/' + app_id + '.svg', install_dir: get_option('datadir') / 'icons/hicolor/scalable/apps')
install_data('LICENSE', toolkit.get_variable('luciole_license'),
  rename: ['LICENSE', 'LICENSE.luciole'],
  install_dir: get_option('datadir') / 'licenses/rossignol',
)

test('session round-trip and limits', executable('session-test', 'tests/session.cpp', dependencies: [core_dep]))
test('library scan, sort and tags', executable('library-test', 'tests/library.cpp', dependencies: [core_dep]))
