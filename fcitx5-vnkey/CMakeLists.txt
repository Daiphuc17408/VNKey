cmake_minimum_required(VERSION 3.20)
project(fcitx5-vnkey VERSION 0.1.0 LANGUAGES CXX)

include(GNUInstallDirs)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

find_package(Fcitx5Core 5.0 REQUIRED)

set(VNKEY_FFI_INCLUDE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../crates/vnkey-ffi/include")
if(NOT DEFINED VNKEY_FFI_LIB)
    set(VNKEY_FFI_LIB "${CMAKE_CURRENT_SOURCE_DIR}/../target/release/libvnkey_ffi.a")
endif()

add_library(fcitx5-vnkey MODULE
    src/vnkey_input_context.cpp
    src/vnkey_engine.cpp
    src/main.cpp
)

set_target_properties(fcitx5-vnkey PROPERTIES
    PREFIX ""
    OUTPUT_NAME "fcitx5-vnkey"
)

target_compile_definitions(fcitx5-vnkey PRIVATE VNKEY_HAVE_FCITX5=1)
target_include_directories(fcitx5-vnkey PRIVATE
    "${CMAKE_CURRENT_SOURCE_DIR}/src"
    "${VNKEY_FFI_INCLUDE_DIR}"
)

target_link_libraries(fcitx5-vnkey PRIVATE
    Fcitx5::Core
    "${VNKEY_FFI_LIB}"
    pthread
    dl
    m
)

configure_file(
    "${CMAKE_CURRENT_SOURCE_DIR}/data/vnkey-addon.conf.in"
    "${CMAKE_CURRENT_BINARY_DIR}/vnkey-addon.conf"
    @ONLY
)
configure_file(
    "${CMAKE_CURRENT_SOURCE_DIR}/data/vnkey.conf.in"
    "${CMAKE_CURRENT_BINARY_DIR}/vnkey.conf"
    @ONLY
)
configure_file(
    "${CMAKE_CURRENT_SOURCE_DIR}/data/org.fcitx.Fcitx5.Addon.Vnkey.metainfo.xml.in"
    "${CMAKE_CURRENT_BINARY_DIR}/org.fcitx.Fcitx5.Addon.Vnkey.metainfo.xml"
    @ONLY
)

install(TARGETS fcitx5-vnkey
    DESTINATION "${CMAKE_INSTALL_LIBDIR}/fcitx5"
)
install(FILES "${CMAKE_CURRENT_BINARY_DIR}/vnkey-addon.conf"
    DESTINATION "${CMAKE_INSTALL_DATADIR}/fcitx5/addon"
    RENAME "vnkey.conf"
)
install(FILES "${CMAKE_CURRENT_BINARY_DIR}/vnkey.conf"
    DESTINATION "${CMAKE_INSTALL_DATADIR}/fcitx5/inputmethod"
    RENAME "vnkey.conf"
)
install(FILES "${CMAKE_CURRENT_BINARY_DIR}/org.fcitx.Fcitx5.Addon.Vnkey.metainfo.xml"
    DESTINATION "${CMAKE_INSTALL_DATADIR}/metainfo"
)
