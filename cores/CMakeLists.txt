cmake_minimum_required(VERSION 3.16)
project(rag_cores LANGUAGES C CXX)

option(RAG_CORE_STATIC "Build static libretro archives (.a) for WASM" OFF)
set(GIZLET_INCLUDE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../include" CACHE PATH "Path to gizlet_layers.h")
set(NESTOPIA_SRC_DIR "" CACHE PATH "Patched Nestopia source directory")
set(GAMBATTE_SRC_DIR "" CACHE PATH "Patched Gambatte source directory")

set(CMAKE_POSITION_INDEPENDENT_CODE ON)
if(MSVC)
    set(CMAKE_WINDOWS_EXPORT_ALL_SYMBOLS ON)
    add_compile_definitions(_CRT_SECURE_NO_WARNINGS _CRT_SECURE_NO_DEPRECATE)
endif()

if(RAG_CORE_STATIC)
    set(RAG_LIB_TYPE STATIC)
else()
    set(RAG_LIB_TYPE SHARED)
endif()

# ---------------------------------------------------------------------------
# 1. Nestopia (NES / FC) — GPL-2.0-or-later
# ---------------------------------------------------------------------------
if(NESTOPIA_SRC_DIR AND EXISTS "${NESTOPIA_SRC_DIR}/libretro/libretro.cpp")
    file(GLOB_RECURSE NST_CORE_CXX "${NESTOPIA_SRC_DIR}/source/core/*.cpp")
    set(NST_COMMON_C
        "${NESTOPIA_SRC_DIR}/libretro/libretro-common/compat/compat_posix_string.c"
        "${NESTOPIA_SRC_DIR}/libretro/libretro-common/compat/compat_strcasestr.c"
        "${NESTOPIA_SRC_DIR}/libretro/libretro-common/compat/compat_snprintf.c"
        "${NESTOPIA_SRC_DIR}/libretro/libretro-common/compat/compat_strl.c"
        "${NESTOPIA_SRC_DIR}/libretro/libretro-common/compat/fopen_utf8.c"
        "${NESTOPIA_SRC_DIR}/libretro/libretro-common/encodings/encoding_utf.c"
        "${NESTOPIA_SRC_DIR}/libretro/libretro-common/file/file_path.c"
        "${NESTOPIA_SRC_DIR}/libretro/libretro-common/file/file_path_io.c"
        "${NESTOPIA_SRC_DIR}/libretro/libretro-common/streams/file_stream.c"
        "${NESTOPIA_SRC_DIR}/libretro/libretro-common/time/rtime.c"
        "${NESTOPIA_SRC_DIR}/libretro/libretro-common/vfs/vfs_implementation.c"
    )
    add_library(nestopia_libretro ${RAG_LIB_TYPE}
        ${NST_CORE_CXX}
        "${NESTOPIA_SRC_DIR}/libretro/libretro.cpp"
        ${NST_COMMON_C}
    )
    target_include_directories(nestopia_libretro PRIVATE
        "${GIZLET_INCLUDE_DIR}"
        "${NESTOPIA_SRC_DIR}/libretro"
        "${NESTOPIA_SRC_DIR}"
        "${NESTOPIA_SRC_DIR}/source"
        "${NESTOPIA_SRC_DIR}/libretro/libretro-common/include"
    )
    target_compile_definitions(nestopia_libretro PRIVATE
        __LIBRETRO__
        NST_NO_ZLIB
        NDEBUG
        GIT_VERSION="-rag"
    )
    if(RAG_CORE_STATIC)
        target_compile_definitions(nestopia_libretro PRIVATE STATIC_LINKING)
    else()
        set_target_properties(nestopia_libretro PROPERTIES PREFIX "")
    endif()
    if(NOT MSVC)
        target_compile_options(nestopia_libretro PRIVATE
            $<$<COMPILE_LANGUAGE:C>:-O2 -std=gnu99>
            $<$<COMPILE_LANGUAGE:CXX>:-O2 -std=c++98 -fno-rtti>
        )
        if(EMSCRIPTEN)
            target_compile_options(nestopia_libretro PRIVATE
                $<$<COMPILE_LANGUAGE:CXX>:-fwasm-exceptions>
            )
        endif()
    else()
        target_compile_options(nestopia_libretro PRIVATE /O2 /utf-8 /wd4244 /wd4267 /wd4996 /wd4146 /wd4566)
    endif()
    if(UNIX AND NOT APPLE AND NOT EMSCRIPTEN AND NOT RAG_CORE_STATIC)
        target_link_options(nestopia_libretro PRIVATE
            "-Wl,-version-script=${NESTOPIA_SRC_DIR}/libretro/link.T"
            "-Wl,--no-undefined"
        )
    endif()
endif()

# ---------------------------------------------------------------------------
# 2. Gambatte (GB / GBC) — GPL-2.0-or-later
# ---------------------------------------------------------------------------
if(GAMBATTE_SRC_DIR AND EXISTS "${GAMBATTE_SRC_DIR}/libgambatte/libretro/libretro.cpp")
    set(GB_CORE_DIR "${GAMBATTE_SRC_DIR}/libgambatte/src")
    set(GB_COMM_DIR "${GAMBATTE_SRC_DIR}/libgambatte/libretro-common")
    set(GB_SOURCES_C
        "${GAMBATTE_SRC_DIR}/libgambatte/libretro/gambatte_log.c"
        "${GAMBATTE_SRC_DIR}/libgambatte/libretro/blipper.c"
        "${GAMBATTE_SRC_DIR}/libgambatte/libretro/cc_resampler.c"
        "${GB_COMM_DIR}/compat/compat_posix_string.c"
        "${GB_COMM_DIR}/compat/compat_snprintf.c"
        "${GB_COMM_DIR}/compat/compat_strcasestr.c"
        "${GB_COMM_DIR}/compat/compat_strl.c"
        "${GB_COMM_DIR}/compat/fopen_utf8.c"
        "${GB_COMM_DIR}/encodings/encoding_utf.c"
        "${GB_COMM_DIR}/file/file_path.c"
        "${GB_COMM_DIR}/file/file_path_io.c"
        "${GB_COMM_DIR}/streams/file_stream.c"
        "${GB_COMM_DIR}/streams/file_stream_transforms.c"
        "${GB_COMM_DIR}/string/stdstring.c"
        "${GB_COMM_DIR}/time/rtime.c"
        "${GB_COMM_DIR}/vfs/vfs_implementation.c"
    )
    set(GB_SOURCES_CXX
        "${GB_CORE_DIR}/bootloader.cpp"
        "${GB_CORE_DIR}/cpu.cpp"
        "${GB_CORE_DIR}/gambatte.cpp"
        "${GB_CORE_DIR}/initstate.cpp"
        "${GB_CORE_DIR}/interrupter.cpp"
        "${GB_CORE_DIR}/interruptrequester.cpp"
        "${GB_CORE_DIR}/gambatte-memory.cpp"
        "${GB_CORE_DIR}/sound.cpp"
        "${GB_CORE_DIR}/statesaver.cpp"
        "${GB_CORE_DIR}/tima.cpp"
        "${GB_CORE_DIR}/video.cpp"
        "${GB_CORE_DIR}/video_libretro.cpp"
        "${GB_CORE_DIR}/mem/cartridge.cpp"
        "${GB_CORE_DIR}/mem/cartridge_libretro.cpp"
        "${GB_CORE_DIR}/mem/huc3.cpp"
        "${GB_CORE_DIR}/mem/memptrs.cpp"
        "${GB_CORE_DIR}/mem/rtc.cpp"
        "${GB_CORE_DIR}/sound/channel1.cpp"
        "${GB_CORE_DIR}/sound/channel2.cpp"
        "${GB_CORE_DIR}/sound/channel3.cpp"
        "${GB_CORE_DIR}/sound/channel4.cpp"
        "${GB_CORE_DIR}/sound/duty_unit.cpp"
        "${GB_CORE_DIR}/sound/envelope_unit.cpp"
        "${GB_CORE_DIR}/sound/length_counter.cpp"
        "${GB_CORE_DIR}/video/ly_counter.cpp"
        "${GB_CORE_DIR}/video/lyc_irq.cpp"
        "${GB_CORE_DIR}/video/next_m0_time.cpp"
        "${GB_CORE_DIR}/video/ppu.cpp"
        "${GB_CORE_DIR}/video/sprite_mapper.cpp"
        "${GAMBATTE_SRC_DIR}/libgambatte/libretro/libretro.cpp"
    )
    add_library(gambatte_libretro ${RAG_LIB_TYPE}
        ${GB_SOURCES_C}
        ${GB_SOURCES_CXX}
    )
    target_include_directories(gambatte_libretro PRIVATE
        "${GIZLET_INCLUDE_DIR}"
        "${GB_CORE_DIR}"
        "${GAMBATTE_SRC_DIR}/libgambatte/include"
        "${GAMBATTE_SRC_DIR}/common"
        "${GAMBATTE_SRC_DIR}/common/resample"
        "${GAMBATTE_SRC_DIR}/libgambatte/libretro"
        "${GB_COMM_DIR}/include"
    )
    target_compile_definitions(gambatte_libretro PRIVATE
        __LIBRETRO__
        HAVE_STDINT_H
        HAVE_INTTYPES_H
        CC_RESAMPLER_NO_HIGHPASS
        VIDEO_RGB565
        NDEBUG
        GIT_VERSION="-rag"
    )
    if(RAG_CORE_STATIC)
        target_compile_definitions(gambatte_libretro PRIVATE STATIC_LINKING)
    else()
        set_target_properties(gambatte_libretro PROPERTIES PREFIX "")
    endif()
    if(NOT MSVC)
        target_compile_options(gambatte_libretro PRIVATE
            $<$<COMPILE_LANGUAGE:C>:-O2>
            $<$<COMPILE_LANGUAGE:CXX>:-O2 -std=c++98 -fno-rtti>
        )
        if(EMSCRIPTEN)
            target_compile_options(gambatte_libretro PRIVATE
                $<$<COMPILE_LANGUAGE:CXX>:-fwasm-exceptions>
            )
        endif()
    else()
        target_compile_options(gambatte_libretro PRIVATE /O2 /utf-8 /wd4244 /wd4267 /wd4996 /wd4146 /wd4566)
    endif()
    if(UNIX AND NOT APPLE AND NOT EMSCRIPTEN AND NOT RAG_CORE_STATIC)
        target_link_options(gambatte_libretro PRIVATE
            "-Wl,-version-script=${GAMBATTE_SRC_DIR}/libgambatte/libretro/link.T"
            "-Wl,--no-undefined"
        )
    endif()
endif()
