cmake_minimum_required(VERSION 3.16)
project(rag_cores LANGUAGES C CXX)

option(RAG_CORE_STATIC "Build static libretro archives (.a) for WASM" OFF)
set(GIZLET_INCLUDE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../include" CACHE PATH "Path to gizlet_layers.h")
set(NESTOPIA_SRC_DIR "" CACHE PATH "Patched Nestopia source directory")
set(GAMBATTE_SRC_DIR "" CACHE PATH "Patched Gambatte source directory")
set(BSNES_SRC_DIR "" CACHE PATH "Patched bsnes-mercury source directory")
set(PCE_SRC_DIR "" CACHE PATH "Patched beetle-pce-fast source directory")
set(WSWAN_SRC_DIR "" CACHE PATH "Patched beetle-wswan source directory")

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
            $<$<COMPILE_LANGUAGE:C>:-O3 -std=gnu99>
            $<$<COMPILE_LANGUAGE:CXX>:-O3 -std=c++98 -fno-rtti>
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
            $<$<COMPILE_LANGUAGE:C>:-O3>
            $<$<COMPILE_LANGUAGE:CXX>:-O3 -std=c++98 -fno-rtti>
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

# ---------------------------------------------------------------------------
# 3. bsnes-mercury Performance (SNES / SFC) — GPL-3.0-or-later
# ---------------------------------------------------------------------------
if(BSNES_SRC_DIR AND EXISTS "${BSNES_SRC_DIR}/target-libretro/libretro.cpp")
    set(BS_SFC "${BSNES_SRC_DIR}/sfc")
    set(BS_GB "${BSNES_SRC_DIR}/gb")
    set(BS_PROC "${BSNES_SRC_DIR}/processor")
    set(BS_CXX
        "${BS_PROC}/arm/arm.cpp"
        "${BS_PROC}/gsu/gsu.cpp"
        "${BS_PROC}/hg51b/hg51b.cpp"
        "${BS_PROC}/lr35902/lr35902.cpp"
        "${BS_PROC}/r65816/r65816.cpp"
        "${BS_PROC}/spc700/spc700.cpp"
        "${BS_PROC}/upd96050/upd96050.cpp"
        "${BS_GB}/interface/interface.cpp"
        "${BS_GB}/system/system.cpp"
        "${BS_GB}/scheduler/scheduler.cpp"
        "${BS_GB}/memory/memory.cpp"
        "${BS_GB}/cartridge/cartridge.cpp"
        "${BS_GB}/cpu/cpu.cpp"
        "${BS_GB}/ppu/ppu.cpp"
        "${BS_GB}/apu/apu.cpp"
        "${BS_GB}/cheat/cheat.cpp"
        "${BS_GB}/video/video.cpp"
        "${BS_SFC}/interface/interface.cpp"
        "${BS_SFC}/base/satellaview/satellaview.cpp"
        "${BS_SFC}/system/system.cpp"
        "${BS_SFC}/controller/controller.cpp"
        "${BS_SFC}/cartridge/cartridge.cpp"
        "${BS_SFC}/cheat/cheat.cpp"
        "${BS_SFC}/memory/memory.cpp"
        "${BS_SFC}/chip/icd2/icd2.cpp"
        "${BS_SFC}/chip/bsx/bsx.cpp"
        "${BS_SFC}/chip/nss/nss.cpp"
        "${BS_SFC}/chip/event/event.cpp"
        "${BS_SFC}/chip/sa1/sa1.cpp"
        "${BS_SFC}/chip/superfx/superfx.cpp"
        "${BS_SFC}/chip/armdsp/armdsp.cpp"
        "${BS_SFC}/chip/hitachidsp/hitachidsp.cpp"
        "${BS_SFC}/chip/necdsp/necdsp.cpp"
        "${BS_SFC}/chip/epsonrtc/epsonrtc.cpp"
        "${BS_SFC}/chip/sharprtc/sharprtc.cpp"
        "${BS_SFC}/chip/spc7110/spc7110.cpp"
        "${BS_SFC}/chip/sdd1/sdd1.cpp"
        "${BS_SFC}/chip/obc1/obc1.cpp"
        "${BS_SFC}/chip/hsu1/hsu1.cpp"
        "${BS_SFC}/chip/msu1/msu1.cpp"
        "${BS_SFC}/slot/satellaview/satellaview.cpp"
        "${BS_SFC}/slot/sufamiturbo/sufamiturbo.cpp"
        "${BS_SFC}/chip/dsp1/dsp1.cpp"
        "${BS_SFC}/chip/dsp2/dsp2.cpp"
        "${BS_SFC}/chip/dsp3/dsp3.cpp"
        "${BS_SFC}/chip/dsp4/dsp4.cpp"
        "${BS_SFC}/chip/cx4/cx4.cpp"
        "${BS_SFC}/chip/st0010/st0010.cpp"
        "${BS_SFC}/chip/sgb-external/sgb-external.cpp"
        "${BS_SFC}/alt/cpu/cpu.cpp"
        "${BS_SFC}/alt/smp/smp.cpp"
        "${BS_SFC}/alt/dsp/dsp.cpp"
        "${BS_SFC}/alt/ppu-performance/ppu.cpp"
        "${BSNES_SRC_DIR}/target-libretro/libretro.cpp"
    )
    add_library(bsnes_mercury_performance_libretro ${RAG_LIB_TYPE}
        "${BSNES_SRC_DIR}/libco/libco.c"
        ${BS_CXX}
    )
    target_include_directories(bsnes_mercury_performance_libretro PRIVATE
        "${GIZLET_INCLUDE_DIR}"
        "${BSNES_SRC_DIR}"
        "${BSNES_SRC_DIR}/libco"
        "${BS_SFC}"
    )
    target_compile_definitions(bsnes_mercury_performance_libretro PRIVATE
        __LIBRETRO__
        PROFILE_PERFORMANCE
        SFC_LAGFIX
        STDC_HEADERS
        __STDC_LIMIT_MACROS
        NDEBUG
        GIT_VERSION="-rag"
    )
    if(RAG_CORE_STATIC)
        target_compile_definitions(bsnes_mercury_performance_libretro PRIVATE STATIC_LINKING)
    else()
        set_target_properties(bsnes_mercury_performance_libretro PROPERTIES PREFIX "")
    endif()
    if(APPLE)
        target_compile_definitions(bsnes_mercury_performance_libretro PRIVATE HAVE_POSIX_MEMALIGN)
    endif()
    if(WIN32)
        target_compile_definitions(bsnes_mercury_performance_libretro PRIVATE NOMINMAX)
        target_link_libraries(bsnes_mercury_performance_libretro PRIVATE ws2_32)
    elseif(UNIX AND NOT APPLE AND NOT EMSCRIPTEN)
        target_link_libraries(bsnes_mercury_performance_libretro PRIVATE dl)
    endif()
    if(NOT MSVC)
        target_compile_options(bsnes_mercury_performance_libretro PRIVATE
            $<$<COMPILE_LANGUAGE:C>:-O3>
            $<$<COMPILE_LANGUAGE:CXX>:-O3 -std=c++11 -Wno-sign-compare -Wno-unused-variable -Wno-unused-function -Wno-uninitialized -Wno-strict-aliasing>
        )
    else()
        target_compile_options(bsnes_mercury_performance_libretro PRIVATE
            $<$<COMPILE_LANGUAGE:C>:/O2 /std:c11 /utf-8 /wd4244 /wd4267 /wd4996 /wd4146>
            $<$<COMPILE_LANGUAGE:CXX>:/O2 /utf-8 /EHsc /wd4244 /wd4267 /wd4996 /wd4146 /wd4566>
        )
    endif()
    if(UNIX AND NOT APPLE AND NOT EMSCRIPTEN AND NOT RAG_CORE_STATIC)
        target_link_options(bsnes_mercury_performance_libretro PRIVATE
            "-Wl,-version-script=${BSNES_SRC_DIR}/target-libretro/link.T"
            "-Wl,--no-undefined"
        )
    endif()
endif()

# ---------------------------------------------------------------------------
# 4. Beetle PCE Fast (PC Engine / TurboGrafx-16) — GPL-2.0-or-later
# ---------------------------------------------------------------------------
if(PCE_SRC_DIR AND EXISTS "${PCE_SRC_DIR}/libretro.cpp")
    set(PCE_MDFN "${PCE_SRC_DIR}/mednafen")
    set(PCE_EMU "${PCE_MDFN}/pce_fast")
    set(PCE_COMM "${PCE_SRC_DIR}/libretro-common")
    file(GLOB PCE_TREMOR_C "${PCE_MDFN}/tremor/*.c")
    list(SORT PCE_TREMOR_C)
    set(PCE_CXX
        "${PCE_EMU}/huc6280.cpp"
        "${PCE_EMU}/input.cpp"
        "${PCE_EMU}/pcecd.cpp"
        "${PCE_EMU}/pcecd_drive.cpp"
        "${PCE_EMU}/psg.cpp"
        "${PCE_EMU}/vdc.cpp"
        "${PCE_MDFN}/hw_misc/arcade_card/arcade_card.cpp"
        "${PCE_MDFN}/sound/Blip_Buffer.cpp"
        "${PCE_MDFN}/cdrom/CDAccess.cpp"
        "${PCE_MDFN}/cdrom/CDAccess_Image.cpp"
        "${PCE_MDFN}/cdrom/CDAccess_CCD.cpp"
        "${PCE_MDFN}/cdrom/CDUtility.cpp"
        "${PCE_MDFN}/cdrom/lec.cpp"
        "${PCE_MDFN}/cdrom/SimpleFIFO.cpp"
        "${PCE_MDFN}/cdrom/audioreader.cpp"
        "${PCE_MDFN}/cdrom/galois.cpp"
        "${PCE_MDFN}/cdrom/recover-raw.cpp"
        "${PCE_MDFN}/cdrom/l-ec.cpp"
        "${PCE_MDFN}/cdrom/crc32.cpp"
        "${PCE_MDFN}/cdrom/cdromif.cpp"
        "${PCE_MDFN}/error.cpp"
        "${PCE_MDFN}/settings.cpp"
        "${PCE_MDFN}/general.cpp"
        "${PCE_MDFN}/file.cpp"
        "${PCE_MDFN}/FileStream.cpp"
        "${PCE_MDFN}/MemoryStream.cpp"
        "${PCE_MDFN}/Stream.cpp"
        "${PCE_MDFN}/state.cpp"
        "${PCE_MDFN}/mempatcher.cpp"
        "${PCE_MDFN}/okiadpcm.cpp"
        "${PCE_SRC_DIR}/libretro.cpp"
    )
    set(PCE_C
        "${PCE_SRC_DIR}/scrc32.c"
        "${PCE_MDFN}/mednafen-endian.c"
        ${PCE_TREMOR_C}
        "${PCE_COMM}/streams/file_stream.c"
        "${PCE_COMM}/file/retro_stat.c"
        "${PCE_COMM}/string/stdstring.c"
        "${PCE_COMM}/rthreads/rthreads.c"
    )
    add_library(mednafen_pce_fast_libretro ${RAG_LIB_TYPE}
        ${PCE_CXX}
        ${PCE_C}
    )
    target_include_directories(mednafen_pce_fast_libretro PRIVATE
        "${GIZLET_INCLUDE_DIR}"
        "${PCE_SRC_DIR}"
        "${PCE_MDFN}"
        "${PCE_MDFN}/include"
        "${PCE_MDFN}/intl"
        "${PCE_MDFN}/hw_sound"
        "${PCE_MDFN}/hw_cpu"
        "${PCE_MDFN}/hw_misc"
        "${PCE_COMM}/include"
    )
    target_compile_definitions(mednafen_pce_fast_libretro PRIVATE
        __LIBRETRO__
        WANT_PCE_FAST_EMU
        WANT_STEREO_SOUND
        WANT_THREADING
        WANT_CRC32
        WANT_NEW_API
        WANT_32BPP
        NEED_CD
        NEED_TREMOR
        FRONTEND_SUPPORTS_RGB565
        SIZEOF_DOUBLE=8
        MEDNAFEN_VERSION="0.9.31"
        PACKAGE="mednafen"
        MEDNAFEN_VERSION_NUMERIC=931
        MPC_FIXED_POINT
        STDC_HEADERS
        __STDC_LIMIT_MACROS
        _LOW_ACCURACY_
        NDEBUG
    )
    if(RAG_CORE_STATIC)
        target_compile_definitions(mednafen_pce_fast_libretro PRIVATE STATIC_LINKING)
    else()
        set_target_properties(mednafen_pce_fast_libretro PROPERTIES PREFIX "")
    endif()
    if(WIN32)
        target_compile_definitions(mednafen_pce_fast_libretro PRIVATE PSS_STYLE=2 HAVE__MKDIR LSB_FIRST NOMINMAX strcasecmp=_stricmp strncasecmp=_strnicmp)
        target_link_libraries(mednafen_pce_fast_libretro PRIVATE winmm)
    else()
        target_compile_definitions(mednafen_pce_fast_libretro PRIVATE PSS_STYLE=1 HAVE_MKDIR)
        if(NOT APPLE)
            target_link_libraries(mednafen_pce_fast_libretro PRIVATE pthread rt)
        endif()
    endif()
    if(NOT MSVC)
        target_compile_options(mednafen_pce_fast_libretro PRIVATE
            $<$<COMPILE_LANGUAGE:C>:-O2 -Wno-sign-compare -Wno-unused-variable -Wno-unused-function -Wno-strict-aliasing>
            $<$<COMPILE_LANGUAGE:CXX>:-O2 -Wno-sign-compare -Wno-unused-variable -Wno-unused-function -Wno-uninitialized -Wno-strict-aliasing>
        )
        if(NOT APPLE AND NOT EMSCRIPTEN)
            target_compile_options(mednafen_pce_fast_libretro PRIVATE -pthread)
        endif()
    else()
        target_compile_definitions(mednafen_pce_fast_libretro PRIVATE NO_COMPUTED_GOTO)
        target_compile_options(mednafen_pce_fast_libretro PRIVATE /O2 /utf-8 /EHsc /wd4244 /wd4267 /wd4996 /wd4146 /wd4566)
    endif()
    if(UNIX AND NOT APPLE AND NOT EMSCRIPTEN AND NOT RAG_CORE_STATIC)
        target_link_options(mednafen_pce_fast_libretro PRIVATE
            "-Wl,-version-script=${PCE_SRC_DIR}/link.T"
            "-Wl,--no-undefined"
        )
    endif()
endif()

# ---------------------------------------------------------------------------
# 5. Beetle WonderSwan (WS / WSC) — GPL-2.0-or-later
# ---------------------------------------------------------------------------
if(WSWAN_SRC_DIR AND EXISTS "${WSWAN_SRC_DIR}/libretro.c")
    set(WS_MDFN "${WSWAN_SRC_DIR}/mednafen")
    set(WS_EMU "${WS_MDFN}/wswan")
    set(WS_COMM "${WSWAN_SRC_DIR}/libretro-common")
    set(WS_C
        "${WS_EMU}/sound.c"
        "${WS_EMU}/interrupt.c"
        "${WS_EMU}/rtc.c"
        "${WS_EMU}/tcache.c"
        "${WS_EMU}/gfx.c"
        "${WS_EMU}/wswan-memory.c"
        "${WS_EMU}/v30mz.c"
        "${WS_EMU}/eeprom.c"
        "${WS_MDFN}/sound/Blip_Buffer.c"
        "${WS_MDFN}/state.c"
        "${WS_MDFN}/settings.c"
        "${WSWAN_SRC_DIR}/libretro.c"
        "${WS_COMM}/compat/compat_strl.c"
        "${WS_COMM}/compat/compat_snprintf.c"
    )
    set(WS_CXX
        "${WS_MDFN}/mempatcher.cpp"
    )
    add_library(mednafen_wswan_libretro ${RAG_LIB_TYPE}
        ${WS_C}
        ${WS_CXX}
    )
    target_include_directories(mednafen_wswan_libretro PRIVATE
        "${GIZLET_INCLUDE_DIR}"
        "${WSWAN_SRC_DIR}"
        "${WS_MDFN}"
        "${WS_MDFN}/include"
        "${WS_MDFN}/hw_sound"
        "${WS_MDFN}/hw_cpu"
        "${WS_MDFN}/hw_misc"
        "${WS_COMM}/include"
    )
    target_compile_definitions(mednafen_wswan_libretro PRIVATE
        __LIBRETRO__
        WANT_16BPP
        WANT_STEREO_SOUND
        FRONTEND_SUPPORTS_RGB565
        LSB_FIRST
        SIZEOF_DOUBLE=8
        MEDNAFEN_VERSION_NUMERIC=931
        MPC_FIXED_POINT
        STDC_HEADERS
        __STDC_LIMIT_MACROS
        _LOW_ACCURACY_
        NDEBUG
        GIT_VERSION="-rag"
    )
    if(RAG_CORE_STATIC)
        target_compile_definitions(mednafen_wswan_libretro PRIVATE STATIC_LINKING)
    else()
        set_target_properties(mednafen_wswan_libretro PROPERTIES PREFIX "")
    endif()
    if(NOT MSVC)
        target_compile_definitions(mednafen_wswan_libretro PRIVATE INLINE=inline)
        target_compile_options(mednafen_wswan_libretro PRIVATE
            $<$<COMPILE_LANGUAGE:C>:-O2 -Wno-sign-compare -Wno-unused-variable -Wno-unused-function -Wno-strict-aliasing>
            $<$<COMPILE_LANGUAGE:CXX>:-O2 -Wno-sign-compare -Wno-unused-variable -Wno-unused-function -Wno-strict-aliasing>
        )
    else()
        target_include_directories(mednafen_wswan_libretro PRIVATE "${WS_COMM}/include/compat/msvc")
        target_compile_definitions(mednafen_wswan_libretro PRIVATE INLINE=_inline NO_COMPUTED_GOTO)
        target_compile_options(mednafen_wswan_libretro PRIVATE /O2 /utf-8 /wd4244 /wd4267 /wd4996 /wd4146 /wd4566)
    endif()
    if(UNIX AND NOT APPLE AND NOT EMSCRIPTEN AND NOT RAG_CORE_STATIC)
        target_link_options(mednafen_wswan_libretro PRIVATE
            "-Wl,-version-script=${WSWAN_SRC_DIR}/link.T"
            "-Wl,--no-undefined"
        )
    endif()
endif()
