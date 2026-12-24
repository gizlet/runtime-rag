cmake_minimum_required(VERSION 3.16)
project(rag_cores LANGUAGES C CXX)

option(RAG_CORE_STATIC "Build static libretro archives (.a) for WASM" OFF)
set(GIZLET_INCLUDE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../include" CACHE PATH "Path to gizlet_layers.h")
set(NESTOPIA_SRC_DIR "" CACHE PATH "Patched Nestopia source directory")
set(GAMBATTE_SRC_DIR "" CACHE PATH "Patched Gambatte source directory")
set(BSNES_SRC_DIR "" CACHE PATH "Patched bsnes-mercury source directory")
set(PCE_SRC_DIR "" CACHE PATH "Patched beetle-pce-fast source directory")
set(WSWAN_SRC_DIR "" CACHE PATH "Patched beetle-wswan source directory")
set(GPGX_SRC_DIR "" CACHE PATH "Genesis Plus GX source directory")
set(PICODRIVE_SRC_DIR "" CACHE PATH "PicoDrive source directory")
set(STELLA2014_SRC_DIR "" CACHE PATH "Stella 2014 source directory")
set(NGP_SRC_DIR "" CACHE PATH "Beetle NeoPop source directory")
set(HANDY_SRC_DIR "" CACHE PATH "Handy source directory")
set(VB_SRC_DIR "" CACHE PATH "Beetle VB source directory")
set(GW_SRC_DIR "" CACHE PATH "GW (Game & Watch) source directory")
set(BLUEMSX_SRC_DIR "" CACHE PATH "blueMSX source directory")
set(FAKE08_SRC_DIR "" CACHE PATH "FAKE-08 source directory")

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

# ---------------------------------------------------------------------------
# 6. Genesis Plus GX (MD / Genesis / SMS / GG / Sega CD) — Non-commercial
# ---------------------------------------------------------------------------
if(GPGX_SRC_DIR AND EXISTS "${GPGX_SRC_DIR}/libretro/libretro.c")
    set(GPGX_COMM "${GPGX_SRC_DIR}/libretro/libretro-common")
    set(GPGX_DEPS "${GPGX_SRC_DIR}/libretro/deps")
    set(GPGX_DIRS
        "${GPGX_SRC_DIR}/core"
        "${GPGX_SRC_DIR}/core/z80"
        "${GPGX_SRC_DIR}/core/m68k"
        "${GPGX_SRC_DIR}/core/ntsc"
        "${GPGX_SRC_DIR}/core/sound"
        "${GPGX_SRC_DIR}/core/sound/minimp3"
        "${GPGX_SRC_DIR}/core/input_hw"
        "${GPGX_SRC_DIR}/core/cd_hw"
        "${GPGX_SRC_DIR}/core/cart_hw"
        "${GPGX_SRC_DIR}/core/cart_hw/svp"
    )
    set(GPGX_C)
    foreach(d ${GPGX_DIRS})
        file(GLOB _gpgx_dir_c "${d}/*.c")
        list(SORT _gpgx_dir_c)
        list(APPEND GPGX_C ${_gpgx_dir_c})
    endforeach()
    file(GLOB GPGX_TREMOR_C "${GPGX_SRC_DIR}/core/sound/tremor/*.c")
    list(SORT GPGX_TREMOR_C)
    list(APPEND GPGX_C ${GPGX_TREMOR_C})
    list(APPEND GPGX_C
        "${GPGX_SRC_DIR}/libretro/libretro.c"
        "${GPGX_COMM}/streams/file_stream.c"
        "${GPGX_COMM}/streams/file_stream_transforms.c"
        "${GPGX_COMM}/compat/fopen_utf8.c"
        "${GPGX_COMM}/compat/compat_snprintf.c"
        "${GPGX_COMM}/compat/compat_strl.c"
        "${GPGX_COMM}/compat/compat_strcasestr.c"
        "${GPGX_COMM}/compat/compat_posix_string.c"
        "${GPGX_COMM}/encodings/encoding_utf.c"
        "${GPGX_COMM}/file/file_path.c"
        "${GPGX_COMM}/file/retro_dirent.c"
        "${GPGX_COMM}/lists/string_list.c"
        "${GPGX_COMM}/lists/dir_list.c"
        "${GPGX_COMM}/memmap/memalign.c"
        "${GPGX_COMM}/string/stdstring.c"
        "${GPGX_COMM}/vfs/vfs_implementation.c"
        "${GPGX_DEPS}/zlib-1.2.11/adler32.c"
        "${GPGX_DEPS}/zlib-1.2.11/crc32.c"
        "${GPGX_DEPS}/zlib-1.2.11/inffast.c"
        "${GPGX_DEPS}/zlib-1.2.11/inflate.c"
        "${GPGX_DEPS}/zlib-1.2.11/inftrees.c"
        "${GPGX_DEPS}/zlib-1.2.11/zutil.c"
        "${GPGX_DEPS}/lzma-19.00/src/Alloc.c"
        "${GPGX_DEPS}/lzma-19.00/src/Bra86.c"
        "${GPGX_DEPS}/lzma-19.00/src/BraIA64.c"
        "${GPGX_DEPS}/lzma-19.00/src/CpuArch.c"
        "${GPGX_DEPS}/lzma-19.00/src/Delta.c"
        "${GPGX_DEPS}/lzma-19.00/src/LzFind.c"
        "${GPGX_DEPS}/lzma-19.00/src/Lzma86Dec.c"
        "${GPGX_DEPS}/lzma-19.00/src/LzmaDec.c"
        "${GPGX_DEPS}/lzma-19.00/src/LzmaEnc.c"
        "${GPGX_DEPS}/lzma-19.00/src/Sort.c"
        "${GPGX_DEPS}/libchdr/src/libchdr_bitstream.c"
        "${GPGX_DEPS}/libchdr/src/libchdr_cdrom.c"
        "${GPGX_DEPS}/libchdr/src/libchdr_chd.c"
        "${GPGX_DEPS}/libchdr/src/libchdr_flac.c"
        "${GPGX_DEPS}/libchdr/src/libchdr_huffman.c"
        "${GPGX_DEPS}/zstd/lib/common/entropy_common.c"
        "${GPGX_DEPS}/zstd/lib/common/error_private.c"
        "${GPGX_DEPS}/zstd/lib/common/fse_decompress.c"
        "${GPGX_DEPS}/zstd/lib/common/zstd_common.c"
        "${GPGX_DEPS}/zstd/lib/common/xxhash.c"
        "${GPGX_DEPS}/zstd/lib/decompress/huf_decompress.c"
        "${GPGX_DEPS}/zstd/lib/decompress/zstd_ddict.c"
        "${GPGX_DEPS}/zstd/lib/decompress/zstd_decompress.c"
        "${GPGX_DEPS}/zstd/lib/decompress/zstd_decompress_block.c"
    )
    add_library(genesis_plus_gx_libretro ${RAG_LIB_TYPE} ${GPGX_C})
    target_include_directories(genesis_plus_gx_libretro PRIVATE
        ${GPGX_DIRS}
        "${GPGX_SRC_DIR}/libretro"
        "${GPGX_COMM}/include"
        "${GPGX_DEPS}/libchdr/include"
        "${GPGX_DEPS}/lzma-19.00/include"
        "${GPGX_DEPS}/zlib-1.2.11"
        "${GPGX_DEPS}/zstd/lib"
    )
    target_compile_definitions(genesis_plus_gx_libretro PRIVATE
        __LIBRETRO__
        USE_LIBRETRO_VFS
        USE_16BPP_RENDERING
        FRONTEND_SUPPORTS_RGB565
        LSB_FIRST
        HAVE_ZLIB
        USE_LIBTREMOR
        USE_LIBCHDR
        USE_PER_SOUND_CHANNELS_CONFIG
        _7ZIP_ST
        ZSTD_DISABLE_ASM
        M68K_OVERCLOCK_SHIFT=20
        Z80_OVERCLOCK_SHIFT=20
        HAVE_YM3438_CORE
        HAVE_OPLL_CORE
        MAXROMSIZE=33554432
        NDEBUG
        GIT_VERSION="-rag"
    )
    if(RAG_CORE_STATIC)
        target_compile_definitions(genesis_plus_gx_libretro PRIVATE STATIC_LINKING)
    else()
        set_target_properties(genesis_plus_gx_libretro PROPERTIES PREFIX "")
    endif()
    if(NOT MSVC)
        target_compile_definitions(genesis_plus_gx_libretro PRIVATE BYTE_ORDER=LITTLE_ENDIAN "INLINE=static inline")
        target_compile_options(genesis_plus_gx_libretro PRIVATE -O3 -Wno-sign-compare -Wno-unused-variable -Wno-unused-function -Wno-strict-aliasing)
        if(UNIX AND NOT APPLE AND NOT EMSCRIPTEN)
            target_link_libraries(genesis_plus_gx_libretro PRIVATE m)
        endif()
    else()
        target_compile_definitions(genesis_plus_gx_libretro PRIVATE LITTLE_ENDIAN=1234 BIG_ENDIAN=4321 BYTE_ORDER=1234 "INLINE=static __inline")
        target_compile_options(genesis_plus_gx_libretro PRIVATE /O2 /utf-8 /wd4244 /wd4267 /wd4996 /wd4146 /wd4018 /wd4334)
    endif()
    if(UNIX AND NOT APPLE AND NOT EMSCRIPTEN AND NOT RAG_CORE_STATIC)
        target_link_options(genesis_plus_gx_libretro PRIVATE
            "-Wl,--version-script=${GPGX_SRC_DIR}/libretro/link.T"
            "-Wl,--no-undefined"
        )
    endif()
endif()

# ---------------------------------------------------------------------------
# 7. PicoDrive (Sega 32X / MD / CD) — Non-commercial (portable C build)
# ---------------------------------------------------------------------------
if(PICODRIVE_SRC_DIR AND EXISTS "${PICODRIVE_SRC_DIR}/platform/libretro/libretro.c")
    set(PD_COMM "${PICODRIVE_SRC_DIR}/platform/libretro/libretro-common")
    set(PD_CHDR "${PICODRIVE_SRC_DIR}/pico/cd/libchdr")
    set(PD_LZMA "${PD_CHDR}/deps/lzma-24.05")
    set(PD_ZSTD "${PD_CHDR}/deps/zstd-1.5.6/lib")
    set(PD_TREMOR "${PICODRIVE_SRC_DIR}/platform/common/tremor")
    set(PD_C
        "${PICODRIVE_SRC_DIR}/platform/libretro/libretro.c"
        "${PD_COMM}/compat/compat_strcasestr.c"
        "${PD_COMM}/formats/png/rpng.c"
        "${PD_COMM}/streams/trans_stream.c"
        "${PD_COMM}/streams/trans_stream_pipe.c"
        "${PD_COMM}/streams/trans_stream_zlib.c"
        "${PD_COMM}/file/file_path_io.c"
        "${PD_COMM}/file/file_path.c"
        "${PD_COMM}/vfs/vfs_implementation.c"
        "${PD_COMM}/time/rtime.c"
        "${PD_COMM}/string/stdstring.c"
        "${PD_COMM}/encodings/encoding_utf.c"
        "${PD_COMM}/compat/compat_strl.c"
        "${PD_COMM}/compat/compat_posix_string.c"
        "${PD_COMM}/compat/fopen_utf8.c"
        "${PD_COMM}/streams/file_stream.c"
        "${PD_COMM}/streams/file_stream_transforms.c"
        "${PD_COMM}/memmap/memmap.c"
        "${PICODRIVE_SRC_DIR}/pico/pico.c"
        "${PICODRIVE_SRC_DIR}/pico/cart.c"
        "${PICODRIVE_SRC_DIR}/pico/memory.c"
        "${PICODRIVE_SRC_DIR}/pico/state.c"
        "${PICODRIVE_SRC_DIR}/pico/sek.c"
        "${PICODRIVE_SRC_DIR}/pico/z80if.c"
        "${PICODRIVE_SRC_DIR}/pico/videoport.c"
        "${PICODRIVE_SRC_DIR}/pico/draw2.c"
        "${PICODRIVE_SRC_DIR}/pico/draw.c"
        "${PICODRIVE_SRC_DIR}/pico/mode4.c"
        "${PICODRIVE_SRC_DIR}/pico/misc.c"
        "${PICODRIVE_SRC_DIR}/pico/eeprom.c"
        "${PICODRIVE_SRC_DIR}/pico/patch.c"
        "${PICODRIVE_SRC_DIR}/pico/debug.c"
        "${PICODRIVE_SRC_DIR}/pico/media.c"
        "${PICODRIVE_SRC_DIR}/pico/sms.c"
        "${PICODRIVE_SRC_DIR}/pico/cd/mcd.c"
        "${PICODRIVE_SRC_DIR}/pico/cd/memory.c"
        "${PICODRIVE_SRC_DIR}/pico/cd/sek.c"
        "${PICODRIVE_SRC_DIR}/pico/cd/cdc.c"
        "${PICODRIVE_SRC_DIR}/pico/cd/cdd.c"
        "${PICODRIVE_SRC_DIR}/pico/cd/cd_image.c"
        "${PICODRIVE_SRC_DIR}/pico/cd/cd_parse.c"
        "${PICODRIVE_SRC_DIR}/pico/cd/gfx.c"
        "${PICODRIVE_SRC_DIR}/pico/cd/gfx_dma.c"
        "${PICODRIVE_SRC_DIR}/pico/cd/misc.c"
        "${PICODRIVE_SRC_DIR}/pico/cd/pcm.c"
        "${PICODRIVE_SRC_DIR}/pico/cd/megasd.c"
        "${PICODRIVE_SRC_DIR}/pico/32x/32x.c"
        "${PICODRIVE_SRC_DIR}/pico/32x/memory.c"
        "${PICODRIVE_SRC_DIR}/pico/32x/draw.c"
        "${PICODRIVE_SRC_DIR}/pico/32x/sh2soc.c"
        "${PICODRIVE_SRC_DIR}/pico/32x/pwm.c"
        "${PICODRIVE_SRC_DIR}/pico/pico/pico.c"
        "${PICODRIVE_SRC_DIR}/pico/pico/memory.c"
        "${PICODRIVE_SRC_DIR}/pico/pico/xpcm.c"
        "${PICODRIVE_SRC_DIR}/pico/carthw/carthw.c"
        "${PICODRIVE_SRC_DIR}/pico/carthw/eeprom_spi.c"
        "${PICODRIVE_SRC_DIR}/pico/carthw/svp/svp.c"
        "${PICODRIVE_SRC_DIR}/pico/carthw/svp/memory.c"
        "${PICODRIVE_SRC_DIR}/pico/carthw/svp/ssp16.c"
        "${PICODRIVE_SRC_DIR}/pico/sound/sound.c"
        "${PICODRIVE_SRC_DIR}/pico/sound/resampler.c"
        "${PICODRIVE_SRC_DIR}/pico/sound/sn76496.c"
        "${PICODRIVE_SRC_DIR}/pico/sound/ym2612.c"
        "${PICODRIVE_SRC_DIR}/pico/sound/ym2413.c"
        "${PICODRIVE_SRC_DIR}/pico/sound/vgm.c"
        "${PICODRIVE_SRC_DIR}/pico/sound/mix.c"
        "${PICODRIVE_SRC_DIR}/cpu/fame/famec.c"
        "${PICODRIVE_SRC_DIR}/cpu/cz80/cz80.c"
        "${PICODRIVE_SRC_DIR}/cpu/drc/cmn.c"
        "${PICODRIVE_SRC_DIR}/cpu/sh2/sh2.c"
        "${PICODRIVE_SRC_DIR}/cpu/sh2/mame/sh2pico.c"
        "${PICODRIVE_SRC_DIR}/platform/common/mp3.c"
        "${PICODRIVE_SRC_DIR}/platform/common/mp3_sync.c"
        "${PICODRIVE_SRC_DIR}/platform/common/mp3_drmp3.c"
        "${PICODRIVE_SRC_DIR}/platform/common/ogg.c"
        "${PD_TREMOR}/block.c"
        "${PD_TREMOR}/codebook.c"
        "${PD_TREMOR}/floor0.c"
        "${PD_TREMOR}/floor1.c"
        "${PD_TREMOR}/info.c"
        "${PD_TREMOR}/mapping0.c"
        "${PD_TREMOR}/mdct.c"
        "${PD_TREMOR}/registry.c"
        "${PD_TREMOR}/res012.c"
        "${PD_TREMOR}/sharedbook.c"
        "${PD_TREMOR}/synthesis.c"
        "${PD_TREMOR}/window.c"
        "${PD_TREMOR}/vorbisfile.c"
        "${PD_TREMOR}/framing.c"
        "${PD_TREMOR}/bitwise.c"
        "${PD_CHDR}/src/libchdr_chd.c"
        "${PD_CHDR}/src/libchdr_cdrom.c"
        "${PD_CHDR}/src/libchdr_flac.c"
        "${PD_CHDR}/src/libchdr_bitstream.c"
        "${PD_CHDR}/src/libchdr_huffman.c"
        "${PD_LZMA}/src/CpuArch.c"
        "${PD_LZMA}/src/Alloc.c"
        "${PD_LZMA}/src/LzmaEnc.c"
        "${PD_LZMA}/src/Sort.c"
        "${PD_LZMA}/src/LzmaDec.c"
        "${PD_LZMA}/src/LzFind.c"
        "${PD_LZMA}/src/Delta.c"
        "${PD_ZSTD}/common/entropy_common.c"
        "${PD_ZSTD}/common/error_private.c"
        "${PD_ZSTD}/common/fse_decompress.c"
        "${PD_ZSTD}/common/xxhash.c"
        "${PD_ZSTD}/common/zstd_common.c"
        "${PD_ZSTD}/decompress/huf_decompress.c"
        "${PD_ZSTD}/decompress/zstd_ddict.c"
        "${PD_ZSTD}/decompress/zstd_decompress_block.c"
        "${PD_ZSTD}/decompress/zstd_decompress.c"
        "${PICODRIVE_SRC_DIR}/zlib/gzio.c"
        "${PICODRIVE_SRC_DIR}/zlib/inffast.c"
        "${PICODRIVE_SRC_DIR}/zlib/inflate.c"
        "${PICODRIVE_SRC_DIR}/zlib/inftrees.c"
        "${PICODRIVE_SRC_DIR}/zlib/trees.c"
        "${PICODRIVE_SRC_DIR}/zlib/deflate.c"
        "${PICODRIVE_SRC_DIR}/zlib/crc32.c"
        "${PICODRIVE_SRC_DIR}/zlib/adler32.c"
        "${PICODRIVE_SRC_DIR}/zlib/zutil.c"
        "${PICODRIVE_SRC_DIR}/zlib/compress.c"
        "${PICODRIVE_SRC_DIR}/zlib/uncompr.c"
        "${PICODRIVE_SRC_DIR}/unzip/unzip.c"
    )
    add_library(picodrive_libretro ${RAG_LIB_TYPE} ${PD_C})
    target_include_directories(picodrive_libretro PRIVATE
        "${PD_LZMA}/include"
        "${PD_CHDR}/include"
        "${PD_ZSTD}"
        "${PICODRIVE_SRC_DIR}"
        "${PD_COMM}/include"
        "${PD_COMM}/include/compat"
        "${PD_COMM}/include/encodings"
        "${PD_COMM}/include/formats"
        "${PD_COMM}/include/streams"
        "${PD_COMM}/include/string"
        "${PD_COMM}/include/vfs"
        "${PICODRIVE_SRC_DIR}/zlib"
    )
    set_source_files_properties(
        "${PICODRIVE_SRC_DIR}/platform/common/ogg.c"
        "${PD_TREMOR}/block.c"
        "${PD_TREMOR}/codebook.c"
        "${PD_TREMOR}/floor0.c"
        "${PD_TREMOR}/floor1.c"
        "${PD_TREMOR}/info.c"
        "${PD_TREMOR}/mapping0.c"
        "${PD_TREMOR}/mdct.c"
        "${PD_TREMOR}/registry.c"
        "${PD_TREMOR}/res012.c"
        "${PD_TREMOR}/sharedbook.c"
        "${PD_TREMOR}/synthesis.c"
        "${PD_TREMOR}/window.c"
        "${PD_TREMOR}/vorbisfile.c"
        "${PD_TREMOR}/framing.c"
        "${PD_TREMOR}/bitwise.c"
        PROPERTIES INCLUDE_DIRECTORIES "${PD_TREMOR}"
    )
    target_compile_definitions(picodrive_libretro PRIVATE
        __LIBRETRO__
        USE_LIBRETRO_VFS
        HAVE_ZLIB
        USE_LIBCHDR
        USE_TREMOR
        EMU_F68K
        _USE_CZ80
        FAMEC_NO_GOTOS
        Z7_ST
        ZSTD_DISABLE_ASM
        REVISION="-rag"
        NDEBUG
    )
    if(APPLE)
        target_compile_definitions(picodrive_libretro PRIVATE
            UINT8=uint8_t UINT16=uint16_t UINT32=uint32_t
            INT8=int8_t INT16=int16_t INT32=int32_t
        )
        set_source_files_properties(
            "${PD_CHDR}/src/libchdr_chd.c"
            PROPERTIES COMPILE_DEFINITIONS "__MACTYPES__=1"
        )
    endif()
    if(RAG_CORE_STATIC)
        target_compile_definitions(picodrive_libretro PRIVATE STATIC_LINKING)
    else()
        set_target_properties(picodrive_libretro PROPERTIES PREFIX "")
    endif()
    if(NOT MSVC)
        target_compile_options(picodrive_libretro PRIVATE -O2 -fno-strict-aliasing -Wno-unused -Wno-sign-compare)
        if(UNIX AND NOT APPLE AND NOT EMSCRIPTEN)
            target_link_libraries(picodrive_libretro PRIVATE m)
        endif()
    else()
        target_compile_definitions(picodrive_libretro PRIVATE _USE_MATH_DEFINES _CRT_SECURE_NO_WARNINGS)
        target_compile_options(picodrive_libretro PRIVATE /O2 /utf-8 /wd4244 /wd4267 /wd4996 /wd4146 /wd4702 /wd4711 /wd4202 /wd4101)
        set_source_files_properties("${PICODRIVE_SRC_DIR}/cpu/fame/famec.c" PROPERTIES COMPILE_OPTIONS "/Od")
    endif()
endif()

# ---------------------------------------------------------------------------
# 8. Stella 2014 (Atari 2600) — GPL-2.0-or-later
# ---------------------------------------------------------------------------
if(STELLA2014_SRC_DIR AND EXISTS "${STELLA2014_SRC_DIR}/libretro.cxx")
    set(ST_CORE "${STELLA2014_SRC_DIR}/stella")
    set(ST_COMM "${STELLA2014_SRC_DIR}/libretro-common")
    set(ST_CXX
        "${ST_CORE}/src/common/Base.cxx"
        "${ST_CORE}/src/common/Sound.cxx"
        "${ST_CORE}/src/emucore/AtariVox.cxx"
        "${ST_CORE}/src/emucore/Booster.cxx"
        "${ST_CORE}/src/emucore/Cart.cxx"
        "${ST_CORE}/src/emucore/CartARM.cxx"
        "${ST_CORE}/src/emucore/Cart0840.cxx"
        "${ST_CORE}/src/emucore/Cart0FA0.cxx"
        "${ST_CORE}/src/emucore/Cart03E0.cxx"
        "${ST_CORE}/src/emucore/CartWD.cxx"
        "${ST_CORE}/src/emucore/Cart2K.cxx"
        "${ST_CORE}/src/emucore/Cart3E.cxx"
        "${ST_CORE}/src/emucore/Cart3EX.cxx"
        "${ST_CORE}/src/emucore/Cart3EPlus.cxx"
        "${ST_CORE}/src/emucore/Cart3F.cxx"
        "${ST_CORE}/src/emucore/Cart4A50.cxx"
        "${ST_CORE}/src/emucore/Cart4K.cxx"
        "${ST_CORE}/src/emucore/Cart4KSC.cxx"
        "${ST_CORE}/src/emucore/CartAR.cxx"
        "${ST_CORE}/src/emucore/CartBF.cxx"
        "${ST_CORE}/src/emucore/CartBFSC.cxx"
        "${ST_CORE}/src/emucore/CartBUS.cxx"
        "${ST_CORE}/src/emucore/CartCDF.cxx"
        "${ST_CORE}/src/emucore/CartCM.cxx"
        "${ST_CORE}/src/emucore/CartCTY.cxx"
        "${ST_CORE}/src/emucore/CartCV.cxx"
        "${ST_CORE}/src/emucore/CartDF.cxx"
        "${ST_CORE}/src/emucore/CartDFSC.cxx"
        "${ST_CORE}/src/emucore/CartDPC.cxx"
        "${ST_CORE}/src/emucore/CartDPCPlus.cxx"
        "${ST_CORE}/src/emucore/CartE0.cxx"
        "${ST_CORE}/src/emucore/CartE7.cxx"
        "${ST_CORE}/src/emucore/CartEF.cxx"
        "${ST_CORE}/src/emucore/CartEnhanced.cxx"
        "${ST_CORE}/src/emucore/CartEFSC.cxx"
        "${ST_CORE}/src/emucore/CartF0.cxx"
        "${ST_CORE}/src/emucore/CartF4.cxx"
        "${ST_CORE}/src/emucore/CartF4SC.cxx"
        "${ST_CORE}/src/emucore/CartF6.cxx"
        "${ST_CORE}/src/emucore/CartF6SC.cxx"
        "${ST_CORE}/src/emucore/CartF8.cxx"
        "${ST_CORE}/src/emucore/CartF8SC.cxx"
        "${ST_CORE}/src/emucore/CartFA.cxx"
        "${ST_CORE}/src/emucore/CartFA2.cxx"
        "${ST_CORE}/src/emucore/CartFC.cxx"
        "${ST_CORE}/src/emucore/CartFE.cxx"
        "${ST_CORE}/src/emucore/CartGL.cxx"
        "${ST_CORE}/src/emucore/CartMC.cxx"
        "${ST_CORE}/src/emucore/CartMDM.cxx"
        "${ST_CORE}/src/emucore/CartMVC.cxx"
        "${ST_CORE}/src/emucore/CartSB.cxx"
        "${ST_CORE}/src/emucore/CartTVBoy.cxx"
        "${ST_CORE}/src/emucore/CartUA.cxx"
        "${ST_CORE}/src/emucore/CartX07.cxx"
        "${ST_CORE}/src/emucore/CompuMate.cxx"
        "${ST_CORE}/src/emucore/Console.cxx"
        "${ST_CORE}/src/emucore/Control.cxx"
        "${ST_CORE}/src/emucore/Driving.cxx"
        "${ST_CORE}/src/emucore/Genesis.cxx"
        "${ST_CORE}/src/emucore/Joystick.cxx"
        "${ST_CORE}/src/emucore/Keyboard.cxx"
        "${ST_CORE}/src/emucore/KidVid.cxx"
        "${ST_CORE}/src/emucore/M6502.cxx"
        "${ST_CORE}/src/emucore/M6532.cxx"
        "${ST_CORE}/src/emucore/MD5.cxx"
        "${ST_CORE}/src/emucore/MindLink.cxx"
        "${ST_CORE}/src/emucore/MT24LC256.cxx"
        "${ST_CORE}/src/emucore/NullDev.cxx"
        "${ST_CORE}/src/emucore/Paddles.cxx"
        "${ST_CORE}/src/emucore/QuadTari.cxx"
        "${ST_CORE}/src/emucore/Props.cxx"
        "${ST_CORE}/src/emucore/PropsSet.cxx"
        "${ST_CORE}/src/emucore/Random.cxx"
        "${ST_CORE}/src/emucore/SaveKey.cxx"
        "${ST_CORE}/src/emucore/Serializer.cxx"
        "${ST_CORE}/src/emucore/Settings.cxx"
        "${ST_CORE}/src/emucore/StateManager.cxx"
        "${ST_CORE}/src/emucore/Switches.cxx"
        "${ST_CORE}/src/emucore/System.cxx"
        "${ST_CORE}/src/emucore/TIA.cxx"
        "${ST_CORE}/src/emucore/TIASnd.cxx"
        "${ST_CORE}/src/emucore/TIATables.cxx"
        "${ST_CORE}/src/emucore/TrackBall.cxx"
        "${STELLA2014_SRC_DIR}/libretro.cxx"
    )
    set(ST_C
        "${ST_CORE}/src/emucore/Thumbulator.c"
        "${ST_COMM}/compat/compat_posix_string.c"
        "${ST_COMM}/compat/compat_strcasestr.c"
        "${ST_COMM}/compat/compat_snprintf.c"
        "${ST_COMM}/compat/compat_strl.c"
        "${ST_COMM}/compat/fopen_utf8.c"
        "${ST_COMM}/encodings/encoding_utf.c"
        "${ST_COMM}/file/file_path.c"
        "${ST_COMM}/file/file_path_io.c"
        "${ST_COMM}/time/rtime.c"
        "${ST_COMM}/streams/file_stream.c"
        "${ST_COMM}/streams/file_stream_transforms.c"
        "${ST_COMM}/string/stdstring.c"
        "${ST_COMM}/vfs/vfs_implementation.c"
    )
    add_library(stella2014_libretro ${RAG_LIB_TYPE} ${ST_CXX} ${ST_C})
    target_include_directories(stella2014_libretro PRIVATE
        "${STELLA2014_SRC_DIR}"
        "${ST_CORE}"
        "${ST_CORE}/src"
        "${ST_CORE}/stubs"
        "${ST_CORE}/src/emucore"
        "${ST_CORE}/src/common"
        "${ST_CORE}/src/gui"
        "${ST_COMM}/include"
    )
    target_compile_definitions(stella2014_libretro PRIVATE
        __LIBRETRO__
        THUMB_SUPPORT
        NDEBUG
        GIT_VERSION="-rag"
    )
    if(RAG_CORE_STATIC)
        target_compile_definitions(stella2014_libretro PRIVATE STATIC_LINKING)
    else()
        set_target_properties(stella2014_libretro PROPERTIES PREFIX "")
    endif()
    if(NOT MSVC)
        target_compile_options(stella2014_libretro PRIVATE
            -O2 -fno-strict-overflow -Wno-sign-compare -Wno-unused-variable -Wno-unused-function -Wno-uninitialized -Wno-strict-aliasing
        )
    else()
        target_compile_definitions(stella2014_libretro PRIVATE NOMINMAX)
        target_compile_options(stella2014_libretro PRIVATE /O2 /utf-8 /EHsc /wd4244 /wd4267 /wd4996 /wd4146 /wd4566)
    endif()
    if(UNIX AND NOT APPLE AND NOT EMSCRIPTEN AND NOT RAG_CORE_STATIC)
        target_link_options(stella2014_libretro PRIVATE
            "-Wl,--version-script=${STELLA2014_SRC_DIR}/link.T"
            "-Wl,--no-undefined"
        )
    endif()
endif()

# ---------------------------------------------------------------------------
# 9. Beetle NeoPop (Neo Geo Pocket / Color) — GPL-2.0-or-later
# ---------------------------------------------------------------------------
if(NGP_SRC_DIR AND EXISTS "${NGP_SRC_DIR}/libretro.c")
    set(NGP_MDFN "${NGP_SRC_DIR}/mednafen")
    set(NGP_EMU "${NGP_MDFN}/ngp")
    set(NGP_COMM "${NGP_SRC_DIR}/libretro-common")
    set(NGP_CXX
        "${NGP_EMU}/sound.cpp"
        "${NGP_EMU}/T6W28_Apu.cpp"
        "${NGP_MDFN}/sound/Blip_Buffer.cpp"
        "${NGP_MDFN}/mempatcher.cpp"
        "${NGP_MDFN}/sound/Stereo_Buffer.cpp"
    )
    set(NGP_C
        "${NGP_EMU}/biosHLE.c"
        "${NGP_EMU}/bios.c"
        "${NGP_EMU}/flash.c"
        "${NGP_EMU}/dma.c"
        "${NGP_EMU}/gfx.c"
        "${NGP_EMU}/interrupt.c"
        "${NGP_EMU}/mem.c"
        "${NGP_EMU}/rom.c"
        "${NGP_EMU}/system.c"
        "${NGP_EMU}/TLCS-900h/TLCS900h_interpret.c"
        "${NGP_EMU}/TLCS-900h/TLCS900h_interpret_dst.c"
        "${NGP_EMU}/TLCS-900h/TLCS900h_interpret_reg.c"
        "${NGP_EMU}/TLCS-900h/TLCS900h_interpret_single.c"
        "${NGP_EMU}/TLCS-900h/TLCS900h_interpret_src.c"
        "${NGP_EMU}/TLCS-900h/TLCS900h_registers.c"
        "${NGP_MDFN}/hw_cpu/z80-fuse/z80_ops.c"
        "${NGP_MDFN}/hw_cpu/z80-fuse/z80.c"
        "${NGP_EMU}/rtc.c"
        "${NGP_EMU}/Z80_interface.c"
        "${NGP_MDFN}/state.c"
        "${NGP_MDFN}/settings.c"
        "${NGP_SRC_DIR}/libretro.c"
        "${NGP_COMM}/streams/file_stream.c"
        "${NGP_COMM}/compat/fopen_utf8.c"
        "${NGP_COMM}/compat/compat_strl.c"
        "${NGP_COMM}/compat/compat_snprintf.c"
        "${NGP_COMM}/encodings/encoding_utf.c"
        "${NGP_COMM}/vfs/vfs_implementation.c"
        "${NGP_COMM}/file/file_path.c"
        "${NGP_COMM}/time/rtime.c"
        "${NGP_COMM}/string/stdstring.c"
        "${NGP_COMM}/compat/compat_posix_string.c"
    )
    add_library(mednafen_ngp_libretro ${RAG_LIB_TYPE} ${NGP_CXX} ${NGP_C})
    target_include_directories(mednafen_ngp_libretro PRIVATE
        "${NGP_SRC_DIR}"
        "${NGP_MDFN}"
        "${NGP_MDFN}/include"
        "${NGP_MDFN}/intl"
        "${NGP_MDFN}/hw_sound"
        "${NGP_MDFN}/hw_cpu"
        "${NGP_MDFN}/hw_misc"
        "${NGP_COMM}/include"
    )
    target_compile_definitions(mednafen_ngp_libretro PRIVATE
        __LIBRETRO__
        WANT_16BPP
        FRONTEND_SUPPORTS_RGB565
        LOAD_FROM_MEMORY
        LSB_FIRST
        MEDNAFEN_VERSION_NUMERIC=931
        STDC_HEADERS
        __STDC_LIMIT_MACROS
        NDEBUG
        GIT_VERSION="-rag"
    )
    if(RAG_CORE_STATIC)
        target_compile_definitions(mednafen_ngp_libretro PRIVATE STATIC_LINKING)
    else()
        set_target_properties(mednafen_ngp_libretro PROPERTIES PREFIX "")
    endif()
    if(NOT MSVC)
        target_compile_definitions(mednafen_ngp_libretro PRIVATE INLINE=inline)
        target_compile_options(mednafen_ngp_libretro PRIVATE -O2 -Wno-sign-compare -Wno-unused-variable -Wno-unused-function -Wno-strict-aliasing)
    else()
        target_compile_definitions(mednafen_ngp_libretro PRIVATE INLINE=_inline NO_COMPUTED_GOTO)
        target_compile_options(mednafen_ngp_libretro PRIVATE /O2 /utf-8 /EHsc /wd4244 /wd4267 /wd4996 /wd4146)
    endif()
    if(UNIX AND NOT APPLE AND NOT EMSCRIPTEN AND NOT RAG_CORE_STATIC)
        target_link_options(mednafen_ngp_libretro PRIVATE
            "-Wl,--version-script=${NGP_SRC_DIR}/link.T"
            "-Wl,--no-undefined"
        )
    endif()
endif()

# ---------------------------------------------------------------------------
# 10. Handy (Atari Lynx) — Zlib
# ---------------------------------------------------------------------------
if(HANDY_SRC_DIR AND EXISTS "${HANDY_SRC_DIR}/libretro/libretro.cpp")
    set(HD_COMM "${HANDY_SRC_DIR}/libretro-common")
    set(HD_CXX
        "${HANDY_SRC_DIR}/lynx/lynxdec.cpp"
        "${HANDY_SRC_DIR}/lynx/cart.cpp"
        "${HANDY_SRC_DIR}/lynx/memmap.cpp"
        "${HANDY_SRC_DIR}/lynx/mikie.cpp"
        "${HANDY_SRC_DIR}/lynx/ram.cpp"
        "${HANDY_SRC_DIR}/lynx/rom.cpp"
        "${HANDY_SRC_DIR}/lynx/susie.cpp"
        "${HANDY_SRC_DIR}/lynx/system.cpp"
        "${HANDY_SRC_DIR}/lynx/eeprom.cpp"
        "${HANDY_SRC_DIR}/libretro/libretro.cpp"
        "${HANDY_SRC_DIR}/blip/Blip_Buffer.cpp"
        "${HANDY_SRC_DIR}/blip/Stereo_Buffer.cpp"
    )
    set(HD_C
        "${HD_COMM}/compat/compat_posix_string.c"
        "${HD_COMM}/compat/compat_snprintf.c"
        "${HD_COMM}/compat/compat_strcasestr.c"
        "${HD_COMM}/compat/compat_strl.c"
        "${HD_COMM}/compat/fopen_utf8.c"
        "${HD_COMM}/encodings/encoding_utf.c"
        "${HD_COMM}/file/file_path.c"
        "${HD_COMM}/file/file_path_io.c"
        "${HD_COMM}/streams/file_stream.c"
        "${HD_COMM}/streams/file_stream_transforms.c"
        "${HD_COMM}/string/stdstring.c"
        "${HD_COMM}/time/rtime.c"
        "${HD_COMM}/vfs/vfs_implementation.c"
    )
    add_library(handy_libretro ${RAG_LIB_TYPE} ${HD_CXX} ${HD_C})
    target_include_directories(handy_libretro PRIVATE
        "${HANDY_SRC_DIR}"
        "${HANDY_SRC_DIR}/lynx"
        "${HANDY_SRC_DIR}/libretro"
        "${HD_COMM}/include"
    )
    target_compile_definitions(handy_libretro PRIVATE
        __LIBRETRO__
        FRONTEND_SUPPORTS_RGB565
        FRONTEND_SUPPORTS_XRGB8888
        WANT_CRC32
        NDEBUG
        GIT_VERSION="-rag"
    )
    if(RAG_CORE_STATIC)
        target_compile_definitions(handy_libretro PRIVATE STATIC_LINKING)
    else()
        set_target_properties(handy_libretro PROPERTIES PREFIX "")
    endif()
    if(NOT MSVC)
        target_compile_options(handy_libretro PRIVATE -O2 -Wno-sign-compare -Wno-unused-variable -Wno-unused-function)
    else()
        target_compile_definitions(handy_libretro PRIVATE NOMINMAX)
        target_compile_options(handy_libretro PRIVATE /O2 /utf-8 /EHsc /wd4244 /wd4267 /wd4996 /wd4146)
    endif()
    if(UNIX AND NOT APPLE AND NOT EMSCRIPTEN AND NOT RAG_CORE_STATIC)
        target_link_options(handy_libretro PRIVATE
            "-Wl,-version-script=${HANDY_SRC_DIR}/libretro/link.T"
            "-Wl,-no-undefined"
        )
    endif()
endif()

# ---------------------------------------------------------------------------
# 11. Beetle VB (Virtual Boy) — GPL-2.0-or-later
# ---------------------------------------------------------------------------
if(VB_SRC_DIR AND EXISTS "${VB_SRC_DIR}/libretro.cpp")
    set(VB_MDFN "${VB_SRC_DIR}/mednafen")
    set(VB_EMU "${VB_MDFN}/vb")
    set(VB_COMM "${VB_SRC_DIR}/libretro-common")
    set(VB_CXX
        "${VB_MDFN}/hw_cpu/v810/v810_cpu.cpp"
        "${VB_MDFN}/mempatcher.cpp"
        "${VB_SRC_DIR}/libretro.cpp"
        "${VB_SRC_DIR}/libretro_vr.cpp"
    )
    set(VB_C
        "${VB_EMU}/vsu.c"
        "${VB_EMU}/input.c"
        "${VB_EMU}/timer.c"
        "${VB_EMU}/vip.c"
        "${VB_MDFN}/hw_cpu/v810/fpu-new/softfloat.c"
        "${VB_MDFN}/sound/Blip_Buffer.c"
        "${VB_MDFN}/state.c"
        "${VB_MDFN}/settings.c"
        "${VB_COMM}/compat/compat_strl.c"
        "${VB_COMM}/compat/compat_snprintf.c"
    )
    add_library(mednafen_vb_libretro ${RAG_LIB_TYPE} ${VB_CXX} ${VB_C})
    target_include_directories(mednafen_vb_libretro PRIVATE
        "${VB_SRC_DIR}"
        "${VB_MDFN}"
        "${VB_MDFN}/include"
        "${VB_MDFN}/hw_sound"
        "${VB_MDFN}/hw_cpu"
        "${VB_MDFN}/hw_misc"
        "${VB_COMM}/include"
    )
    target_compile_definitions(mednafen_vb_libretro PRIVATE
        __LIBRETRO__
        WANT_32BPP
        FRONTEND_SUPPORTS_RGB565
        LSB_FIRST
        MEDNAFEN_VERSION="0.9.31"
        MEDNAFEN_VERSION_NUMERIC=931
        STDC_HEADERS
        __STDC_LIMIT_MACROS
        NDEBUG
        GIT_VERSION="-rag"
    )
    if(RAG_CORE_STATIC)
        target_compile_definitions(mednafen_vb_libretro PRIVATE STATIC_LINKING)
    else()
        set_target_properties(mednafen_vb_libretro PROPERTIES PREFIX "")
    endif()
    if(NOT MSVC)
        target_compile_definitions(mednafen_vb_libretro PRIVATE INLINE=inline)
        target_compile_options(mednafen_vb_libretro PRIVATE -O2 -Wno-sign-compare -Wno-unused-variable -Wno-unused-function -Wno-strict-aliasing)
    else()
        target_compile_definitions(mednafen_vb_libretro PRIVATE INLINE=_inline NO_COMPUTED_GOTO NOMINMAX)
        target_compile_options(mednafen_vb_libretro PRIVATE /O2 /utf-8 /EHsc /wd4244 /wd4267 /wd4996 /wd4146)
    endif()
    if(UNIX AND NOT APPLE AND NOT EMSCRIPTEN AND NOT RAG_CORE_STATIC)
        target_link_options(mednafen_vb_libretro PRIVATE
            "-Wl,--version-script=${VB_SRC_DIR}/link.T"
            "-Wl,--no-undefined"
        )
    endif()
endif()

# ---------------------------------------------------------------------------
# 12. GW (Game & Watch) — Zlib
# ---------------------------------------------------------------------------
if(GW_SRC_DIR AND EXISTS "${GW_SRC_DIR}/src/libretro.c")
    set(GW_C
        "${GW_SRC_DIR}/src/libretro.c"
        "${GW_SRC_DIR}/src/libretro_version.c"
        "${GW_SRC_DIR}/src/missing.c"
        "${GW_SRC_DIR}/gwrom/gwrom.c"
        "${GW_SRC_DIR}/gwlua/bsreader.c"
        "${GW_SRC_DIR}/gwlua/functions.c"
        "${GW_SRC_DIR}/gwlua/gwlua.c"
        "${GW_SRC_DIR}/gwlua/image.c"
        "${GW_SRC_DIR}/gwlua/ref.c"
        "${GW_SRC_DIR}/gwlua/sound.c"
        "${GW_SRC_DIR}/gwlua/timer.c"
        "${GW_SRC_DIR}/retroluxury/src/rl_backgrnd.c"
        "${GW_SRC_DIR}/retroluxury/src/rl_image.c"
        "${GW_SRC_DIR}/retroluxury/src/rl_map.c"
        "${GW_SRC_DIR}/retroluxury/src/rl_rand.c"
        "${GW_SRC_DIR}/retroluxury/src/rl_sound.c"
        "${GW_SRC_DIR}/retroluxury/src/rl_sprite.c"
        "${GW_SRC_DIR}/retroluxury/src/rl_tile.c"
        "${GW_SRC_DIR}/retroluxury/src/rl_version.c"
        "${GW_SRC_DIR}/bzip2/blocksort.c"
        "${GW_SRC_DIR}/bzip2/huffman.c"
        "${GW_SRC_DIR}/bzip2/crctable.c"
        "${GW_SRC_DIR}/bzip2/randtable.c"
        "${GW_SRC_DIR}/bzip2/compress.c"
        "${GW_SRC_DIR}/bzip2/decompress.c"
        "${GW_SRC_DIR}/bzip2/bzlib.c"
        "${GW_SRC_DIR}/lua/src/lapi.c"
        "${GW_SRC_DIR}/lua/src/lcode.c"
        "${GW_SRC_DIR}/lua/src/lctype.c"
        "${GW_SRC_DIR}/lua/src/ldebug.c"
        "${GW_SRC_DIR}/lua/src/ldo.c"
        "${GW_SRC_DIR}/lua/src/ldump.c"
        "${GW_SRC_DIR}/lua/src/lfunc.c"
        "${GW_SRC_DIR}/lua/src/lgc.c"
        "${GW_SRC_DIR}/lua/src/llex.c"
        "${GW_SRC_DIR}/lua/src/lmem.c"
        "${GW_SRC_DIR}/lua/src/lobject.c"
        "${GW_SRC_DIR}/lua/src/lopcodes.c"
        "${GW_SRC_DIR}/lua/src/lparser.c"
        "${GW_SRC_DIR}/lua/src/lstate.c"
        "${GW_SRC_DIR}/lua/src/lstring.c"
        "${GW_SRC_DIR}/lua/src/ltable.c"
        "${GW_SRC_DIR}/lua/src/ltm.c"
        "${GW_SRC_DIR}/lua/src/lundump.c"
        "${GW_SRC_DIR}/lua/src/lvm.c"
        "${GW_SRC_DIR}/lua/src/lzio.c"
        "${GW_SRC_DIR}/lua/src/lauxlib.c"
        "${GW_SRC_DIR}/lua/src/lbaselib.c"
        "${GW_SRC_DIR}/lua/src/lbitlib.c"
        "${GW_SRC_DIR}/lua/src/lcorolib.c"
        "${GW_SRC_DIR}/lua/src/ldblib.c"
        "${GW_SRC_DIR}/lua/src/lmathlib.c"
        "${GW_SRC_DIR}/lua/src/lstrlib.c"
        "${GW_SRC_DIR}/lua/src/ltablib.c"
        "${GW_SRC_DIR}/lua/src/lutf8lib.c"
        "${GW_SRC_DIR}/lua/src/loadlib.c"
    )
    add_library(gw_libretro ${RAG_LIB_TYPE} ${GW_C})
    target_include_directories(gw_libretro PRIVATE
        "${GW_SRC_DIR}"
        "${GW_SRC_DIR}/src"
        "${GW_SRC_DIR}/gwrom"
        "${GW_SRC_DIR}/gwlua"
        "${GW_SRC_DIR}/bzip2"
        "${GW_SRC_DIR}/lua/src"
        "${GW_SRC_DIR}/retroluxury/src"
    )
    target_compile_definitions(gw_libretro PRIVATE
        __LIBRETRO__
        rl_malloc=malloc
        rl_free=free
        gwlua_malloc=malloc
        gwlua_realloc=realloc
        gwlua_free=free
        gwrom_malloc=malloc
        gwrom_free=free
        BZ_NO_STDIO
        NDEBUG
    )
    if(RAG_CORE_STATIC)
        target_compile_definitions(gw_libretro PRIVATE STATIC_LINKING)
    else()
        set_target_properties(gw_libretro PROPERTIES PREFIX "")
    endif()
    if(NOT MSVC)
        target_compile_options(gw_libretro PRIVATE -O3 -std=c99 -Wno-unused)
        if(UNIX AND NOT APPLE AND NOT EMSCRIPTEN)
            target_link_libraries(gw_libretro PRIVATE m)
        endif()
    else()
        target_compile_definitions(gw_libretro PRIVATE _USE_MATH_DEFINES _CRT_SECURE_NO_WARNINGS)
        target_compile_options(gw_libretro PRIVATE /O2 /utf-8 /wd4244 /wd4267 /wd4996 /wd4146)
    endif()
    if(UNIX AND NOT APPLE AND NOT EMSCRIPTEN AND NOT RAG_CORE_STATIC)
        target_link_options(gw_libretro PRIVATE
            "-Wl,-version-script=${GW_SRC_DIR}/build/link.T"
            "-Wl,-no-undefined"
        )
    endif()
endif()

# ---------------------------------------------------------------------------
# 13. blueMSX (MSX / MSX2 / ColecoVision / SG-1000) — GPL-2.0-or-later
# ---------------------------------------------------------------------------
if(BLUEMSX_SRC_DIR AND EXISTS "${BLUEMSX_SRC_DIR}/libretro.c")
    set(BM_COMM "${BLUEMSX_SRC_DIR}/libretro-common")
    set(BM_DEPS "${BLUEMSX_SRC_DIR}/deps")
    set(BM_SRC "${BLUEMSX_SRC_DIR}/Src")
    set(BM_C
        "${BLUEMSX_SRC_DIR}/libretro.c"
        "${BM_SRC}/Libretro/Dialog.c"
        "${BM_SRC}/Libretro/Event.c"
        "${BM_SRC}/Libretro/File.c"
        "${BM_SRC}/Libretro/Glob.c"
        "${BM_SRC}/Libretro/Input.c"
        "${BM_SRC}/Libretro/Menu.c"
        "${BM_SRC}/Libretro/Midi.c"
        "${BM_SRC}/Libretro/Notifications.c"
        "${BM_SRC}/Libretro/Printer.c"
        "${BM_SRC}/Libretro/Sound.c"
        "${BM_SRC}/Libretro/Timer.c"
        "${BM_SRC}/Libretro/Uart.c"
        "${BM_SRC}/Libretro/VideoIn.c"
        "${BM_SRC}/Libretro/Eth.c"
        "${BM_SRC}/Libretro/Cdrom.c"
        "${BM_SRC}/Libretro/Mouse.c"
        "${BM_SRC}/Libretro/Emulator.c"
        "${BM_SRC}/Libretro/libretro-graph.c"
        "${BM_SRC}/Libretro/libretro-vkbd.c"
        "${BM_SRC}/Common/ArrayList.c"
        "${BM_SRC}/Bios/Patch.c"
        "${BM_SRC}/Unzip/unzip.c"
        "${BM_SRC}/Unzip/ioapi.c"
        "${BM_SRC}/Unzip/zip.c"
        "${BM_SRC}/Memory/AtmelPerom.c"
        "${BM_SRC}/Memory/AmdFlash.c"
        "${BM_SRC}/Memory/DeviceManager.c"
        "${BM_SRC}/Memory/IoPort.c"
        "${BM_SRC}/Memory/MegaromCartridge.c"
        "${BM_SRC}/Memory/MegaSCSIsub.c"
        "${BM_SRC}/Memory/ram1kBMirrored.c"
        "${BM_SRC}/Memory/ramMapper.c"
        "${BM_SRC}/Memory/ramMapperIo.c"
        "${BM_SRC}/Memory/ramNormal.c"
        "${BM_SRC}/Memory/RomLoader.c"
        "${BM_SRC}/Memory/romMapperA1FM.c"
        "${BM_SRC}/Memory/romMapperA1FMModem.c"
        "${BM_SRC}/Memory/romMapperActivisionPcb.c"
        "${BM_SRC}/Memory/romMapperArc.c"
        "${BM_SRC}/Memory/romMapperASCII16.c"
        "${BM_SRC}/Memory/romMapperASCII16nf.c"
        "${BM_SRC}/Memory/romMapperASCII16sram.c"
        "${BM_SRC}/Memory/romMapperASCII8.c"
        "${BM_SRC}/Memory/romMapperASCII8sram.c"
        "${BM_SRC}/Memory/romMapperBasic.c"
        "${BM_SRC}/Memory/romMapperBeerIDE.c"
        "${BM_SRC}/Memory/romMapperBunsetu.c"
        "${BM_SRC}/Memory/romMapperCasette.c"
        "${BM_SRC}/Memory/romMapperCrossBlaim.c"
        "${BM_SRC}/Memory/romMapperCvMegaCart.c"
        "${BM_SRC}/Memory/romMapperDisk.c"
        "${BM_SRC}/Memory/romMapperDooly.c"
        "${BM_SRC}/Memory/romMapperDRAM.c"
        "${BM_SRC}/Memory/romMapperDumas.c"
        "${BM_SRC}/Memory/romMapperF4device.c"
        "${BM_SRC}/Memory/romMapperFMPAC.c"
        "${BM_SRC}/Memory/romMapperFMPAK.c"
        "${BM_SRC}/Memory/romMapperPAC.c"
        "${BM_SRC}/Memory/romMapperFmDas.c"
        "${BM_SRC}/Memory/romMapperForteII.c"
        "${BM_SRC}/Memory/romMapperGIDE.c"
        "${BM_SRC}/Memory/romMapperGoudaSCSI.c"
        "${BM_SRC}/Memory/romMapperGameMaster2.c"
        "${BM_SRC}/Memory/romMapperGameReader.c"
        "${BM_SRC}/Memory/romMapperHalnote.c"
        "${BM_SRC}/Memory/romMapperHarryFox.c"
        "${BM_SRC}/Memory/romMapperHolyQuran.c"
        "${BM_SRC}/Memory/romMapperJoyrexPsg.c"
        "${BM_SRC}/Memory/romMapperKanji.c"
        "${BM_SRC}/Memory/romMapperKanji12.c"
        "${BM_SRC}/Memory/romMapperKoei.c"
        "${BM_SRC}/Memory/romMapperKonami4.c"
        "${BM_SRC}/Memory/romMapperKonami4nf.c"
        "${BM_SRC}/Memory/romMapperKonami5.c"
        "${BM_SRC}/Memory/romMapperKonamiKeyboardMaster.c"
        "${BM_SRC}/Memory/romMapperKonamiSynth.c"
        "${BM_SRC}/Memory/romMapperKonamiWordPro.c"
        "${BM_SRC}/Memory/romMapperKorean126.c"
        "${BM_SRC}/Memory/romMapperKorean80.c"
        "${BM_SRC}/Memory/romMapperKorean90.c"
        "${BM_SRC}/Memory/romMapperLodeRunner.c"
        "${BM_SRC}/Memory/romMapperMajutsushi.c"
        "${BM_SRC}/Memory/romMapperMatraINK.c"
        "${BM_SRC}/Memory/romMapperMegaRAM.c"
        "${BM_SRC}/Memory/romMapperMegaFlashRomScc.c"
        "${BM_SRC}/Memory/romMapperMicrosol.c"
        "${BM_SRC}/Memory/romMapperMicrosolVmx80.c"
        "${BM_SRC}/Memory/romMapperMoonsound.c"
        "${BM_SRC}/Memory/romMapperMsxAudio.c"
        "${BM_SRC}/Memory/romMapperMsxDos2.c"
        "${BM_SRC}/Memory/romMapperMsxMusic.c"
        "${BM_SRC}/Memory/romMapperMsxPrn.c"
        "${BM_SRC}/Memory/romMapperMsxRs232.c"
        "${BM_SRC}/Memory/romMapperMuPack.c"
        "${BM_SRC}/Memory/romMapperNational.c"
        "${BM_SRC}/Memory/romMapperNationalFdc.c"
        "${BM_SRC}/Memory/romMapperNet.c"
        "${BM_SRC}/Memory/romMapperNettouYakyuu.c"
        "${BM_SRC}/Memory/romMapperNms1210Rs232.c"
        "${BM_SRC}/Memory/romMapperNms8280VideoDa.c"
        "${BM_SRC}/Memory/romMapperNormal.c"
        "${BM_SRC}/Memory/romMapperObsonet.c"
        "${BM_SRC}/Memory/romMapperOpcodeBios.c"
        "${BM_SRC}/Memory/romMapperOpcodeMegaRam.c"
        "${BM_SRC}/Memory/romMapperOpcodeModule.c"
        "${BM_SRC}/Memory/romMapperOpcodePsg.c"
        "${BM_SRC}/Memory/romMapperOpcodeSaveRam.c"
        "${BM_SRC}/Memory/romMapperOpcodeSlotManager.c"
        "${BM_SRC}/Memory/romMapperPanasonic.c"
        "${BM_SRC}/Memory/romMapperPhilipsFdc.c"
        "${BM_SRC}/Memory/romMapperPlain.c"
        "${BM_SRC}/Memory/romMapperPlayBall.c"
        "${BM_SRC}/Memory/romMapperRType.c"
        "${BM_SRC}/Memory/romMapperS1990.c"
        "${BM_SRC}/Memory/romMapperSCCplus.c"
        "${BM_SRC}/Memory/romMapperSegaBasic.c"
        "${BM_SRC}/Memory/romMapperSf7000Ipl.c"
        "${BM_SRC}/Memory/romMapperSfg05.c"
        "${BM_SRC}/Memory/romMapperSg1000.c"
        "${BM_SRC}/Memory/romMapperSg1000Castle.c"
        "${BM_SRC}/Memory/romMapperSg1000RamExpander.c"
        "${BM_SRC}/Memory/romMapperSC3000MultiCart.c"
        "${BM_SRC}/Memory/romMapperSonyHBI55.c"
        "${BM_SRC}/Memory/romMapperSonyHBIV1.c"
        "${BM_SRC}/Memory/romMapperStandard.c"
        "${BM_SRC}/Memory/romMapperSunriseIDE.c"
        "${BM_SRC}/Memory/romMapperSvi328Fdc.c"
        "${BM_SRC}/Memory/romMapperSvi328Prn.c"
        "${BM_SRC}/Memory/romMapperSvi328Rs232.c"
        "${BM_SRC}/Memory/romMapperSvi328RsIDE.c"
        "${BM_SRC}/Memory/romMapperSvi727.c"
        "${BM_SRC}/Memory/romMapperSvi707Fdc.c"
        "${BM_SRC}/Memory/romMapperSvi738Fdc.c"
        "${BM_SRC}/Memory/romMapperSvi80Col.c"
        "${BM_SRC}/Memory/romMapperTC8566AF.c"
        "${BM_SRC}/Memory/romMapperTurboRPcm.c"
        "${BM_SRC}/Memory/romMapperTurboRTimer.c"
        "${BM_SRC}/Memory/SlotManager.c"
        "${BM_SRC}/Memory/sramMapperMatsuchita.c"
        "${BM_SRC}/Memory/sramMapperS1985.c"
        "${BM_SRC}/Memory/sramMapperEseSCC.c"
        "${BM_SRC}/Memory/sramMapperMegaSCSI.c"
        "${BM_SRC}/Memory/sramLoader.c"
        "${BM_SRC}/Debugger/DebugDeviceManager.c"
        "${BM_SRC}/Debugger/Debugger.c"
        "${BM_SRC}/Media/Crc32Calc.c"
        "${BM_SRC}/VideoChips/CRTC6845.c"
        "${BM_SRC}/VideoChips/VDP.c"
        "${BM_SRC}/VideoChips/V9938.c"
        "${BM_SRC}/VideoChips/VideoManager.c"
        "${BM_SRC}/Z80/R800.c"
        "${BM_SRC}/Z80/R800SaveState.c"
        "${BM_SRC}/Z80/R800Debug.c"
        "${BM_SRC}/IoDevice/Casette.c"
        "${BM_SRC}/IoDevice/DiskOverlay.c"
        "${BM_SRC}/IoDevice/DirAsDisk.c"
        "${BM_SRC}/IoDevice/Disk.c"
        "${BM_SRC}/IoDevice/FdcAudio.c"
        "${BM_SRC}/IoDevice/ft245.c"
        "${BM_SRC}/IoDevice/HarddiskIDE.c"
        "${BM_SRC}/IoDevice/I8250.c"
        "${BM_SRC}/IoDevice/I8251.c"
        "${BM_SRC}/IoDevice/I8254.c"
        "${BM_SRC}/IoDevice/I8255.c"
        "${BM_SRC}/IoDevice/Led.c"
        "${BM_SRC}/IoDevice/MB89352.c"
        "${BM_SRC}/IoDevice/Microchip24x00.c"
        "${BM_SRC}/IoDevice/Microwire93Cx6.c"
        "${BM_SRC}/IoDevice/MidiIO.c"
        "${BM_SRC}/IoDevice/MSXMidi.c"
        "${BM_SRC}/IoDevice/MsxPPI.c"
        "${BM_SRC}/IoDevice/NEC765.c"
        "${BM_SRC}/IoDevice/PrinterIO.c"
        "${BM_SRC}/IoDevice/RTC.c"
        "${BM_SRC}/IoDevice/rtl8019.c"
        "${BM_SRC}/IoDevice/Sc3000PPI.c"
        "${BM_SRC}/IoDevice/ScsiDevice.c"
        "${BM_SRC}/IoDevice/Sf7000PPI.c"
        "${BM_SRC}/IoDevice/sl811hs.c"
        "${BM_SRC}/IoDevice/SunriseIDE.c"
        "${BM_SRC}/IoDevice/SviPPI.c"
        "${BM_SRC}/IoDevice/Switches.c"
        "${BM_SRC}/IoDevice/TC8566AF.c"
        "${BM_SRC}/IoDevice/TurboRIO.c"
        "${BM_SRC}/IoDevice/UartIO.c"
        "${BM_SRC}/IoDevice/WD2793.c"
        "${BM_SRC}/IoDevice/wd33c93.c"
        "${BM_SRC}/IoDevice/WDCRC.c"
        "${BM_SRC}/IoDevice/Z8530.c"
        "${BM_SRC}/Language/LanguageMinimal.c"
        "${BM_SRC}/SoundChips/AudioMixer.c"
        "${BM_SRC}/SoundChips/AY8910.c"
        "${BM_SRC}/SoundChips/DAC.c"
        "${BM_SRC}/SoundChips/Fmopl.c"
        "${BM_SRC}/SoundChips/KeyClick.c"
        "${BM_SRC}/SoundChips/MameVLM5030.c"
        "${BM_SRC}/SoundChips/SamplePlayer.c"
        "${BM_SRC}/SoundChips/SCC.c"
        "${BM_SRC}/SoundChips/VLM5030.c"
        "${BM_SRC}/SoundChips/Y8950.c"
        "${BM_SRC}/SoundChips/Ymdeltat.c"
        "${BM_SRC}/SoundChips/SN76489.c"
        "${BM_SRC}/SoundChips/ym2151.c"
        "${BM_SRC}/SoundChips/MameYM2151.c"
        "${BM_SRC}/SoundChips/MsxPsg.c"
        "${BM_SRC}/Emulator/Actions.c"
        "${BM_SRC}/Emulator/AppConfig.c"
        "${BM_SRC}/Emulator/FileHistory.c"
        "${BM_SRC}/Emulator/LaunchFile.c"
        "${BM_SRC}/Emulator/Properties.c"
        "${BM_SRC}/Utils/IsFileExtension.c"
        "${BM_SRC}/Utils/SaveState.c"
        "${BM_SRC}/Utils/StrcmpNoCase.c"
        "${BM_SRC}/Utils/ScanParse.c"
        "${BM_SRC}/Utils/TokenExtract.c"
        "${BM_SRC}/Utils/IniFileParser.c"
        "${BM_SRC}/Utils/ZipFromMem.c"
        "${BM_SRC}/Board/Board.c"
        "${BM_SRC}/Board/Machine.c"
        "${BM_SRC}/Board/MSX.c"
        "${BM_SRC}/Board/SVI.c"
        "${BM_SRC}/Board/Coleco.c"
        "${BM_SRC}/Board/SG1000.c"
        "${BM_SRC}/Board/Adam.c"
        "${BM_SRC}/Input/CoinDevice.c"
        "${BM_SRC}/Input/ColecoJoystick.c"
        "${BM_SRC}/Input/ColecoSteeringWheel.c"
        "${BM_SRC}/Input/ColecoSuperAction.c"
        "${BM_SRC}/Input/InputEvent.c"
        "${BM_SRC}/Input/JoystickPort.c"
        "${BM_SRC}/Input/MagicKeyDongle.c"
        "${BM_SRC}/Input/MsxArkanoidPad.c"
        "${BM_SRC}/Input/MsxAsciiLaser.c"
        "${BM_SRC}/Input/MsxGunstick.c"
        "${BM_SRC}/Input/MsxJoystick.c"
        "${BM_SRC}/Input/MsxMouse.c"
        "${BM_SRC}/Input/MsxTetrisDongle.c"
        "${BM_SRC}/Input/Sg1000JoyIo.c"
        "${BM_SRC}/Input/Sg1000Joystick.c"
        "${BM_SRC}/Input/SviJoyIo.c"
        "${BM_SRC}/Input/SviJoystick.c"
        "${BM_COMM}/formats/xml/rxml.c"
        "${BM_COMM}/file/retro_dirent.c"
        "${BM_COMM}/file/file_path.c"
        "${BM_COMM}/file/file_path_io.c"
        "${BM_COMM}/streams/file_stream.c"
        "${BM_COMM}/streams/file_stream_transforms.c"
        "${BM_COMM}/vfs/vfs_implementation.c"
        "${BM_COMM}/string/stdstring.c"
        "${BM_COMM}/time/rtime.c"
        "${BM_COMM}/encodings/encoding_utf.c"
        "${BM_COMM}/compat/compat_posix_string.c"
        "${BM_COMM}/compat/compat_snprintf.c"
        "${BM_COMM}/compat/compat_strcasestr.c"
        "${BM_COMM}/compat/compat_strl.c"
        "${BM_COMM}/compat/fopen_utf8.c"
        "${BM_DEPS}/zlib/adler32.c"
        "${BM_DEPS}/zlib/compress.c"
        "${BM_DEPS}/zlib/crc32.c"
        "${BM_DEPS}/zlib/deflate.c"
        "${BM_DEPS}/zlib/inffast.c"
        "${BM_DEPS}/zlib/inflate.c"
        "${BM_DEPS}/zlib/inftrees.c"
        "${BM_DEPS}/zlib/trees.c"
        "${BM_DEPS}/zlib/uncompr.c"
        "${BM_DEPS}/zlib/zutil.c"
    )
    set(BM_CXX
        "${BM_SRC}/SoundChips/Moonsound.cpp"
        "${BM_SRC}/Memory/romMapperNoWind.cpp"
        "${BM_SRC}/Media/MediaDb.cpp"
        "${BM_SRC}/Media/Sha1.cpp"
        "${BM_SRC}/IoDevice/GameReader.cpp"
        "${BM_SRC}/SoundChips/OpenMsxYM2413.cpp"
        "${BM_SRC}/SoundChips/OpenMsxYM2413_2.cpp"
        "${BM_SRC}/SoundChips/OpenMsxYMF262.cpp"
        "${BM_SRC}/SoundChips/OpenMsxYMF278.cpp"
        "${BM_SRC}/SoundChips/YM2413.cpp"
    )
    add_library(bluemsx_libretro ${RAG_LIB_TYPE} ${BM_C} ${BM_CXX})
    target_include_directories(bluemsx_libretro PRIVATE
        "${BLUEMSX_SRC_DIR}"
        "${BM_COMM}/include"
        "${BM_SRC}/Arch"
        "${BM_SRC}/Bios"
        "${BM_SRC}/Board"
        "${BM_SRC}/BuildInfo"
        "${BM_SRC}/Common"
        "${BM_SRC}/Debugger"
        "${BM_SRC}/Emulator"
        "${BM_SRC}/IoDevice"
        "${BM_SRC}/Language"
        "${BM_SRC}/Media"
        "${BM_SRC}/Memory"
        "${BM_SRC}/Resources"
        "${BM_SRC}/SoundChips"
        "${BM_SRC}/Unzip"
        "${BM_SRC}/Utils"
        "${BM_SRC}/VideoChips"
        "${BM_SRC}/VideoRender"
        "${BM_SRC}/Z80"
        "${BM_SRC}/Input"
        "${BM_SRC}/Libretro"
        "${BM_DEPS}/zlib"
    )
    target_compile_definitions(bluemsx_libretro PRIVATE
        __LIBRETRO__
        SINGLE_THREADED
        VIDEO_COLOR_TYPE_RGB565
        Z80_CUSTOM_CONFIGURATION
        LSB_FIRST
        HAVE_STDINT_H
        NDEBUG
        GIT_VERSION="-rag"
    )
    if(RAG_CORE_STATIC)
        target_compile_definitions(bluemsx_libretro PRIVATE STATIC_LINKING)
    else()
        set_target_properties(bluemsx_libretro PROPERTIES PREFIX "")
    endif()
    if(WIN32)
        target_compile_definitions(bluemsx_libretro PRIVATE PSS_STYLE=2 NOMINMAX)
    else()
        target_compile_definitions(bluemsx_libretro PRIVATE PSS_STYLE=1)
        if(APPLE)
            set_source_files_properties("${BM_DEPS}/zlib/zutil.c" PROPERTIES COMPILE_DEFINITIONS "fdopen=fdopen")
        endif()
    endif()
    if(NOT MSVC)
        target_compile_options(bluemsx_libretro PRIVATE
            $<$<COMPILE_LANGUAGE:C>:-O2 -w -Wno-incompatible-function-pointer-types -Wno-incompatible-pointer-types -Wno-int-conversion -Wno-implicit-function-declaration>
            $<$<COMPILE_LANGUAGE:CXX>:-O2 -w -fno-exceptions -fno-rtti>
        )
        if(UNIX AND NOT APPLE AND NOT EMSCRIPTEN)
            target_link_libraries(bluemsx_libretro PRIVATE m)
        endif()
    else()
        target_compile_definitions(bluemsx_libretro PRIVATE _CRT_SECURE_NO_WARNINGS NOMINMAX)
        target_compile_options(bluemsx_libretro PRIVATE /O2 /w /utf-8 /EHsc)
    endif()
    if(UNIX AND NOT APPLE AND NOT EMSCRIPTEN AND NOT RAG_CORE_STATIC)
        target_link_options(bluemsx_libretro PRIVATE
            "-Wl,-version-script=${BLUEMSX_SRC_DIR}/link.T"
            "-Wl,-no-undefined"
        )
    endif()
endif()

# ---------------------------------------------------------------------------
# 14. FAKE-08 (PICO-8) — MIT
# ---------------------------------------------------------------------------
if(FAKE08_SRC_DIR AND EXISTS "${FAKE08_SRC_DIR}/platform/libretro/libretro.cpp")
    set(F8_C_AS_CXX
        "${FAKE08_SRC_DIR}/libs/z8lua/eris.c"
        "${FAKE08_SRC_DIR}/libs/z8lua/lapi.c"
        "${FAKE08_SRC_DIR}/libs/z8lua/lauxlib.c"
        "${FAKE08_SRC_DIR}/libs/z8lua/lbaselib.c"
        "${FAKE08_SRC_DIR}/libs/z8lua/lbitlib.c"
        "${FAKE08_SRC_DIR}/libs/z8lua/lcode.c"
        "${FAKE08_SRC_DIR}/libs/z8lua/lcorolib.c"
        "${FAKE08_SRC_DIR}/libs/z8lua/lctype.c"
        "${FAKE08_SRC_DIR}/libs/z8lua/ldblib.c"
        "${FAKE08_SRC_DIR}/libs/z8lua/ldebug.c"
        "${FAKE08_SRC_DIR}/libs/z8lua/ldo.c"
        "${FAKE08_SRC_DIR}/libs/z8lua/ldump.c"
        "${FAKE08_SRC_DIR}/libs/z8lua/lfunc.c"
        "${FAKE08_SRC_DIR}/libs/z8lua/lgc.c"
        "${FAKE08_SRC_DIR}/libs/z8lua/linit.c"
        "${FAKE08_SRC_DIR}/libs/z8lua/liolib.c"
        "${FAKE08_SRC_DIR}/libs/z8lua/llex.c"
        "${FAKE08_SRC_DIR}/libs/z8lua/lmem.c"
        "${FAKE08_SRC_DIR}/libs/z8lua/loadlib.c"
        "${FAKE08_SRC_DIR}/libs/z8lua/lobject.c"
        "${FAKE08_SRC_DIR}/libs/z8lua/lopcodes.c"
        "${FAKE08_SRC_DIR}/libs/z8lua/loslib.c"
        "${FAKE08_SRC_DIR}/libs/z8lua/lparser.c"
        "${FAKE08_SRC_DIR}/libs/z8lua/lpico8lib.c"
        "${FAKE08_SRC_DIR}/libs/z8lua/lstate.c"
        "${FAKE08_SRC_DIR}/libs/z8lua/lstring.c"
        "${FAKE08_SRC_DIR}/libs/z8lua/lstrlib.c"
        "${FAKE08_SRC_DIR}/libs/z8lua/ltable.c"
        "${FAKE08_SRC_DIR}/libs/z8lua/ltablib.c"
        "${FAKE08_SRC_DIR}/libs/z8lua/ltests.c"
        "${FAKE08_SRC_DIR}/libs/z8lua/ltm.c"
        "${FAKE08_SRC_DIR}/libs/z8lua/lundump.c"
        "${FAKE08_SRC_DIR}/libs/z8lua/lvm.c"
        "${FAKE08_SRC_DIR}/libs/z8lua/lzio.c"
        "${FAKE08_SRC_DIR}/libs/simpleini/ConvertUTF.c"
        "${FAKE08_SRC_DIR}/libs/miniz/miniz.c"
    )
    set_source_files_properties(${F8_C_AS_CXX} PROPERTIES LANGUAGE CXX)
    set(F8_CXX
        "${FAKE08_SRC_DIR}/platform/libretro/libretro.cpp"
        "${FAKE08_SRC_DIR}/platform/libretro/libretrohost.cpp"
        "${FAKE08_SRC_DIR}/libs/lodepng/lodepng.cpp"
        "${FAKE08_SRC_DIR}/source/Audio.cpp"
        "${FAKE08_SRC_DIR}/source/Input.cpp"
        "${FAKE08_SRC_DIR}/source/cart.cpp"
        "${FAKE08_SRC_DIR}/source/emojiconversion.cpp"
        "${FAKE08_SRC_DIR}/source/filehelpers.cpp"
        "${FAKE08_SRC_DIR}/source/filter.cpp"
        "${FAKE08_SRC_DIR}/source/fontdata.cpp"
        "${FAKE08_SRC_DIR}/source/graphics.cpp"
        "${FAKE08_SRC_DIR}/source/hostCommonFunctions.cpp"
        "${FAKE08_SRC_DIR}/source/logger.cpp"
        "${FAKE08_SRC_DIR}/source/mathhelpers.cpp"
        "${FAKE08_SRC_DIR}/source/nibblehelpers.cpp"
        "${FAKE08_SRC_DIR}/source/picoluaapi.cpp"
        "${FAKE08_SRC_DIR}/source/printHelper.cpp"
        "${FAKE08_SRC_DIR}/source/stringToDataHelpers.cpp"
        "${FAKE08_SRC_DIR}/source/synth.cpp"
        "${FAKE08_SRC_DIR}/source/vm.cpp"
    )
    add_library(fake08_libretro ${RAG_LIB_TYPE} ${F8_C_AS_CXX} ${F8_CXX})
    target_include_directories(fake08_libretro PRIVATE
        "${FAKE08_SRC_DIR}/source"
        "${FAKE08_SRC_DIR}/libs/z8lua"
        "${FAKE08_SRC_DIR}/libs/lodepng"
        "${FAKE08_SRC_DIR}/libs/miniz"
        "${FAKE08_SRC_DIR}/libs/simpleini"
        "${FAKE08_SRC_DIR}/platform/libretro"
    )
    target_compile_definitions(fake08_libretro PRIVATE
        __LIBRETRO__
        MINIZ_NO_TIME
        NDEBUG
    )
    if(RAG_CORE_STATIC)
        target_compile_definitions(fake08_libretro PRIVATE STATIC_LINKING)
    else()
        set_target_properties(fake08_libretro PROPERTIES PREFIX "")
    endif()
    if(NOT MSVC)
        target_compile_options(fake08_libretro PRIVATE -O2 -std=gnu++17 -fno-rtti -Wno-unused)
        if(UNIX AND NOT APPLE AND NOT EMSCRIPTEN)
            target_link_libraries(fake08_libretro PRIVATE m)
        endif()
    else()
        target_compile_definitions(fake08_libretro PRIVATE NOMINMAX)
        target_compile_options(fake08_libretro PRIVATE /O2 /std:c++17 /utf-8 /EHsc /wd4244 /wd4267 /wd4996 /wd4146)
    endif()
    if(UNIX AND NOT APPLE AND NOT EMSCRIPTEN AND NOT RAG_CORE_STATIC)
        target_link_options(fake08_libretro PRIVATE
            "-Wl,--version-script=${FAKE08_SRC_DIR}/platform/libretro/link.T"
            "-Wl,--no-undefined"
        )
    endif()
endif()
