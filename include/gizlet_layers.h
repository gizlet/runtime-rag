/*
 * include/gizlet_layers.h — Optional libretro PPU layer export extension for RAG (Retro Again).
 *
 * Cores call environment(RETRO_ENVIRONMENT_GIZLET_SET_LAYER_CALLBACK, &cb) once
 * (e.g. during retro_load_game or retro_set_environment) to query whether the
 * frontend supports HD-2D layered rendering. When cb is non-NULL, the core may
 * invoke cb(slices, slice_count, fallback_2d_hint) once per frame right before
 * or alongside video_cb. When cb is NULL, the core runs its stock 2D path with
 * zero extra allocation or work.
 */
#ifndef GIZLET_LAYERS_H
#define GIZLET_LAYERS_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Custom libretro environment command ID ("GZ\x00\x01"). */
#define RETRO_ENVIRONMENT_GIZLET_SET_LAYER_CALLBACK (0x475A0001u)

typedef enum {
    GIZLET_LAYER_BG_FAR    = 0, /* Far background (sky / bottom BG)          */
    GIZLET_LAYER_BG_MID    = 1, /* Midground scrolling terrain / buildings   */
    GIZLET_LAYER_BG_NEAR   = 2, /* Near foreground occlusion BG              */
    GIZLET_LAYER_SPR_BACK  = 3, /* Low-priority sprites (behind midground)   */
    GIZLET_LAYER_SPR_FRONT = 4, /* Hero and enemy foreground sprites         */
    GIZLET_LAYER_HUD       = 5, /* Locked flat HUD (Window / status bar)     */
} gizlet_layer_kind_t;

typedef struct {
    gizlet_layer_kind_t kind;
    const uint32_t     *rgba;        /* Premultiplied RGBA8888 (0xAABBGGRR little-endian) */
    uint16_t            width;
    uint16_t            height;
    uint16_t            stride_px;
    float               depth_hint;  /* Suggested Z depth in [-1.0, +1.0]         */
    uint8_t             cast_shadow; /* 1 = cast soft shadow onto lower layers    */
} gizlet_layer_slice_t;

typedef void (*gizlet_layer_frame_cb_t)(
    const gizlet_layer_slice_t *slices,
    size_t slice_count,
    uint8_t fallback_2d_hint
);

#ifdef __cplusplus
}
#endif

#endif /* GIZLET_LAYERS_H */
