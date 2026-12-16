//! Cross-platform GLSL shader library for raylib 6.0:
//! - OpenGL 3.3 (macOS / Windows desktop): `#version 330`
//! - OpenGL ES 3.0 (Gizlet OS Mali-G31) & WebGL 2.0 (Emscripten): `#version 300 es` + `precision mediump float;`
//!
//! All fragment shaders keep ALU & texture taps tightly bounded for RK3326 Mali-G31 60 FPS.

use raylib_sys as ffi;
use std::ffi::CString;

fn glsl_frag_prefix() -> Option<&'static str> {
    let ver = unsafe { ffi::rlGetVersion() };
    if ver == ffi::rlGlVersion::RL_OPENGL_33 as i32 {
        Some(
            "#version 330\n\
             in vec2 fragTexCoord;\n\
             in vec4 fragColor;\n\
             out vec4 finalColor;\n\
             #define TEX(s, uv) texture(s, uv)\n\
             #define OUT_COLOR finalColor\n",
        )
    } else if ver == ffi::rlGlVersion::RL_OPENGL_ES_30 as i32 {
        Some(
            "#version 300 es\n\
             precision mediump float;\n\
             in vec2 fragTexCoord;\n\
             in vec4 fragColor;\n\
             out vec4 finalColor;\n\
             #define TEX(s, uv) texture(s, uv)\n\
             #define OUT_COLOR finalColor\n",
        )
    } else if ver == ffi::rlGlVersion::RL_OPENGL_ES_20 as i32 {
        Some(
            "#version 100\n\
             precision mediump float;\n\
             varying vec2 fragTexCoord;\n\
             varying vec4 fragColor;\n\
             #define TEX(s, uv) texture2D(s, uv)\n\
             #define OUT_COLOR gl_FragColor\n",
        )
    } else if ver == ffi::rlGlVersion::RL_OPENGL_21 as i32 {
        Some(
            "#version 120\n\
             varying vec2 fragTexCoord;\n\
             varying vec4 fragColor;\n\
             #define TEX(s, uv) texture2D(s, uv)\n\
             #define OUT_COLOR gl_FragColor\n",
        )
    } else {
        None
    }
}

fn compile_frag(body: &str) -> ffi::Shader {
    let empty = ffi::Shader { id: 0, locs: std::ptr::null_mut() };
    if !unsafe { ffi::IsWindowReady() } {
        return empty;
    }
    let Some(prefix) = glsl_frag_prefix() else {
        return empty;
    };
    let full = format!("{prefix}{body}");
    let Ok(cstr) = CString::new(full) else {
        return empty;
    };
    unsafe { ffi::LoadShaderFromMemory(std::ptr::null(), cstr.as_ptr()) }
}

/// L1 Anti-Shimmer Sharp-Bilinear shader:
/// Keeps source pixels razor-sharp at every integer scale (2x, 3x, 4x) and adds a clean
/// 1-screen-pixel anti-aliased edge transition at non-integer scales (e.g. 256x240 -> 640x480)
/// to eliminate brick-width shimmering during horizontal/vertical scrolling. Single bilinear tap!
const SHARP_BODY: &str = r#"
uniform sampler2D texture0;
uniform vec4 colDiffuse;
uniform vec2 uSrcSize;
uniform vec2 uDstSize;

void main() {
    vec2 src = max(uSrcSize, vec2(1.0));
    vec2 texel = fragTexCoord * src;
    vec2 scale = max(uDstSize / src, vec2(1.0));
    vec2 p = texel - 0.5;
    vec2 fl = floor(p);
    vec2 fr = p - fl;
    vec2 w = clamp((fr - 0.5) * scale + 0.5, 0.0, 1.0);
    vec2 uv = (fl + w + 0.5) / src;
    OUT_COLOR = TEX(texture0, uv) * colDiffuse * fragColor;
}
"#;

/// L1 Light CRT shader: subtle barrel curve, scanlines locked to source height,
/// gentle phosphor bloom halo, aperture micro-mask, and warm corner vignette.
const CRT_BODY: &str = r#"
uniform sampler2D texture0;
uniform vec4 colDiffuse;
uniform vec2 uSrcSize;
uniform vec2 uDstSize;

vec2 curveUv(vec2 uv) {
    vec2 c = uv * 2.0 - 1.0;
    vec2 off = c.yx * 0.16;
    c = c + c * off * off;
    return c * 0.5 + 0.5;
}

void main() {
    vec2 uv = curveUv(fragTexCoord);
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
        OUT_COLOR = vec4(0.02, 0.025, 0.035, 1.0);
        return;
    }
    vec2 px = 1.0 / max(uSrcSize, vec2(1.0));
    vec3 col = TEX(texture0, uv).rgb;
    // Lightweight 4-tap phosphor glow
    vec3 glow = (
        TEX(texture0, uv + vec2(px.x, 0.0)).rgb +
        TEX(texture0, uv - vec2(px.x, 0.0)).rgb +
        TEX(texture0, uv + vec2(0.0, px.y)).rgb +
        TEX(texture0, uv - vec2(0.0, px.y)).rgb
    ) * 0.25;
    col = col * 0.88 + glow * 0.18;

    // Scanline synchronized to source vertical pixels
    float scan = sin(uv.y * uSrcSize.y * 3.14159265 * 2.0);
    float scanMul = 0.89 + 0.11 * scan;
    col *= scanMul;

    // Subtle aperture grille mask on destination horizontal pixels
    float grille = sin(fragTexCoord.x * uDstSize.x * 3.14159265);
    col *= (0.965 + 0.035 * grille);

    // Warm edge vignette + rounded corner fade (fast sqrt instead of pow on Mali-G31)
    vec2 edge = uv * (1.0 - uv);
    float vig = sqrt(clamp(edge.x * edge.y * 18.0, 0.0, 1.0));
    col *= mix(0.70, 1.05, vig);

    OUT_COLOR = vec4(col, 1.0) * colDiffuse * fragColor;
}
"#;

/// L1 GB Micro-Relief Optical Glass shader:
/// - Live palette mapping for 4-shade DMG frames (passes GBC saturated color frames through)
/// - 1px directional drop shadow cast by opaque LCD segments onto the reflective glass substrate
/// - Crisp physical LCD dot-matrix pixel grid + inner glass bezel depth
/// - Optional inter-frame LCD ghosting blend via `uPrevTex`
const GB_GLASS_BODY: &str = r#"
uniform sampler2D texture0;
uniform sampler2D uPrevTex;
uniform vec4 colDiffuse;
uniform vec2 uSrcSize;
uniform vec4 uPal0;
uniform vec4 uPal1;
uniform vec4 uPal2;
uniform vec4 uPal3;
uniform float uGhostMix;
uniform float uApplyDmgPal;

vec3 mapDmg(vec3 rgb) {
    if (uApplyDmgPal < 0.5) {
        return rgb;
    }
    float lum = dot(rgb, vec3(0.299, 0.587, 0.114));
    if (lum < 0.22) return uPal0.rgb;
    if (lum < 0.52) return uPal1.rgb;
    if (lum < 0.80) return uPal2.rgb;
    return uPal3.rgb;
}

float pixelInk(vec3 rgb) {
    float lum = dot(rgb, vec3(0.299, 0.587, 0.114));
    return clamp(1.0 - lum, 0.0, 1.0);
}

void main() {
    vec2 uv = fragTexCoord;
    vec2 px = 1.0 / max(uSrcSize, vec2(1.0));

    vec3 curRaw = TEX(texture0, uv).rgb;
    vec3 prevRaw = TEX(uPrevTex, uv).rgb;
    vec3 raw = mix(curRaw, prevRaw, uGhostMix);

    vec3 col = mapDmg(raw);

    // Optical substrate shadow: sample pixel 1 native cell up-left (top-left ambient light)
    vec2 shadowUv = clamp(uv - vec2(px.x * 0.72, px.y * 0.85), vec2(0.0), vec2(1.0));
    vec3 upLeftRaw = mix(TEX(texture0, shadowUv).rgb, TEX(uPrevTex, shadowUv).rgb, uGhostMix);
    float caster = pixelInk(upLeftRaw);
    float selfInk = pixelInk(raw);
    // Cast soft shadow only onto lighter substrate beneath darker floating segments
    float shadowAmt = max(0.0, caster - selfInk * 0.65) * 0.34;
    vec3 shadowTint = uApplyDmgPal > 0.5 ? (uPal0.rgb * 0.65) : vec3(0.05, 0.06, 0.08);
    col = mix(col, shadowTint, shadowAmt);

    // Subtle LCD dot-matrix cell gap
    vec2 cell = fract(uv * uSrcSize);
    float gridX = smoothstep(0.0, 0.08, cell.x) * smoothstep(1.0, 0.92, cell.x);
    float gridY = smoothstep(0.0, 0.08, cell.y) * smoothstep(1.0, 0.92, cell.y);
    float grid = mix(0.86, 1.0, gridX * gridY);
    col *= grid;

    // Gentle reflective glass top-left highlight & recessed glass bezel shadow
    vec2 edge = uv * (1.0 - uv);
    float recess = clamp(pow(max(edge.x * edge.y * 22.0, 1e-5), 0.18), 0.0, 1.0);
    col *= mix(0.76, 1.02, recess);

    OUT_COLOR = vec4(col, 1.0) * colDiffuse * fragColor;
}
"#;

/// L1 GBA LCD Color Correction shader:
/// - Authentic GBA color-space correction (removes oversaturated raw-RGB glare)
/// - Inter-frame blending (eliminates 30 Hz transparency flicker)
/// - Crisp LCD subpixel grid
const GBA_LCD_BODY: &str = r#"
uniform sampler2D texture0;
uniform sampler2D uPrevTex;
uniform vec4 colDiffuse;
uniform vec2 uSrcSize;
uniform float uGhostMix;

vec3 gbaColorCorrect(vec3 c) {
    // Convert to gamma-expanded space, apply authentic AGB/SP reflective LCD gamut matrix, re-encode.
    vec3 lin = pow(clamp(c, vec3(1e-5), vec3(1.0)), vec3(2.35));
    vec3 corr = vec3(
        lin.r * 0.84 + lin.g * 0.12 + lin.b * 0.04,
        lin.r * 0.05 + lin.g * 0.78 + lin.b * 0.17,
        lin.r * 0.04 + lin.g * 0.14 + lin.b * 0.82
    );
    return pow(clamp(corr, vec3(1e-5), vec3(1.0)), vec3(1.0 / 2.10)) * 1.02;
}

void main() {
    vec2 uv = fragTexCoord;
    vec3 cur = TEX(texture0, uv).rgb;
    vec3 prev = TEX(uPrevTex, uv).rgb;
    vec3 blended = mix(cur, prev, uGhostMix);
    vec3 col = gbaColorCorrect(blended);

    // Subtle GBA LCD pixel grid
    vec2 cell = fract(uv * uSrcSize);
    float gx = smoothstep(0.0, 0.07, cell.x) * smoothstep(1.0, 0.93, cell.x);
    float gy = smoothstep(0.0, 0.07, cell.y) * smoothstep(1.0, 0.93, cell.y);
    col *= mix(0.90, 1.0, gx * gy);

    OUT_COLOR = vec4(col, 1.0) * colDiffuse * fragColor;
}
"#;

/// L2 HD-2D Layered Diorama Stage shader (single shader handling all passes:
/// - `uPassMode == 0`: Background Far layer (hardware bilinear DOF soft focus + warm atmospheric vignette)
/// - `uPassMode == 1`: Cast Shadow pass (soft hardware-bilinear single-tap drop shadow along `uShadowOffset`)
/// - `uPassMode == 2`: Foreground / Midground / Sprite layer (anti-shimmer sharp-bilinear + smooth Z parallax + light pop)
/// - `uPassMode == 3`: Flat Locked HUD layer (zero parallax, razor-sharp screen plane)
/// ).
const HD2D_LAYER_BODY: &str = r#"
uniform sampler2D texture0;
uniform vec4 colDiffuse;
uniform vec2 uSrcSize;
uniform vec2 uDstSize;
uniform vec2 uTilt;         // (tiltX, tiltY) camera parallax offset
uniform vec2 uShadowOffset; // UV offset for soft cast shadow
uniform float uDepth;       // Signed Z depth in [-1.0, +1.0]
uniform float uPassMode;    // 0=BG_FAR+DOF, 1=Shadow, 2=Sharp Layer, 3=Flat HUD
uniform float uColorMode;   // 0=normal, 1=GBA color correct, 2=DMG 4-shade palette
uniform vec4 uPal0;
uniform vec4 uPal1;
uniform vec4 uPal2;
uniform vec4 uPal3;

vec3 mapDmgHd2d(vec3 rgb) {
    float lum = dot(rgb, vec3(0.299, 0.587, 0.114));
    if (lum < 0.22) return uPal0.rgb;
    if (lum < 0.52) return uPal1.rgb;
    if (lum < 0.80) return uPal2.rgb;
    return uPal3.rgb;
}

vec3 gbaCorrect(vec3 c) {
    vec3 lin = pow(clamp(c, vec3(1e-5), vec3(1.0)), vec3(2.35));
    vec3 corr = vec3(
        lin.r * 0.85 + lin.g * 0.11 + lin.b * 0.04,
        lin.r * 0.05 + lin.g * 0.79 + lin.b * 0.16,
        lin.r * 0.04 + lin.g * 0.13 + lin.b * 0.83
    );
    return pow(clamp(corr, vec3(1e-5), vec3(1.0)), vec3(1.0 / 2.12));
}

// Project UV with crisp orthographic Z-depth zoom and smooth sub-pixel parallax shift.
// Avoids trapezoidal keystone skew so straight pixel-art horizons and bricks never stair-step.
vec2 projectLayerUv(vec2 uv) {
    if (uPassMode > 2.5) {
        return uv; // Flat HUD locked to screen plane!
    }
    vec2 centered = uv - 0.5;
    // Depth zoom: nearer layers slightly larger, far layers slightly pulled back
    float zoom = 1.0 - uDepth * 0.032;
    vec2 p = centered * zoom;
    // Smooth parallax shift driven by camera tilt * layer Z depth
    p -= uTilt * (uDepth * 0.16);
    return p + 0.5;
}

vec2 sharpUv(vec2 uv, vec2 srcSize, vec2 dstSize) {
    vec2 src = max(srcSize, vec2(1.0));
    vec2 texel = uv * src;
    vec2 scale = max(dstSize / src, vec2(1.0));
    vec2 p = texel - 0.5;
    vec2 fl = floor(p);
    vec2 fr = p - fl;
    vec2 w = clamp((fr - 0.5) * scale + 0.5, 0.0, 1.0);
    return (fl + w + 0.5) / src;
}

void main() {
    vec2 uv = projectLayerUv(fragTexCoord);

    if (uPassMode > 0.5 && uPassMode < 1.5) {
        // Single-tap softly feathered drop shadow via hardware bilinear filtering
        vec2 suv = uv - uShadowOffset;
        if (suv.x < 0.0 || suv.x > 1.0 || suv.y < 0.0 || suv.y > 1.0) {
            discard;
        }
        float a = smoothstep(0.32, 0.88, TEX(texture0, suv).a);
        if (a < 0.02) discard;
        // Soft warm-indigo diorama shadow
        OUT_COLOR = vec4(0.03, 0.04, 0.09, a * 0.40);
        return;
    }

    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
        if (uPassMode < 0.5) {
            // Clamp far backdrop smoothly to edge color so tilt never exposes harsh seams
            uv = clamp(uv, vec2(0.002), vec2(0.998));
        } else {
            discard;
        }
    }

    vec4 texel;
    if (uPassMode < 0.5) {
        // Far BG uses hardware bilinear texture filtering for free DOF softening (1 tap vs 5 taps)
        texel = TEX(texture0, uv);
        if (uColorMode > 1.5) {
            texel.rgb = mapDmgHd2d(texel.rgb);
        } else if (uColorMode > 0.5) {
            texel.rgb = gbaCorrect(texel.rgb);
        }
        texel.rgb *= 0.92;
        // Fast theatrical vignette baked smoothly AFTER palette mapping (no pow() on Mali-G31)
        vec2 edge = fragTexCoord * (1.0 - fragTexCoord);
        float vig = sqrt(clamp(edge.x * edge.y * 16.0, 0.0, 1.0));
        texel.rgb *= mix(0.82, 1.02, vig);
        texel.a = 1.0;
    } else {
        if (uColorMode > 0.5 && uColorMode < 1.5) {
            // GBA layers use straight alpha (BLDALPHA) with point sampling so edges stay fringe-free.
            texel = TEX(texture0, uv);
            if (texel.a < 0.04) discard;
            texel.rgb = gbaCorrect(texel.rgb);
        } else {
            // NES & GB/GBC layers store opaque pixels (a=1) and transparent (0,0,0,0),
            // which is exact premultiplied alpha; un-premultiply sharp-bilinear edge blends.
            vec2 suv = sharpUv(uv, uSrcSize, uDstSize);
            texel = TEX(texture0, suv);
            if (texel.a < 0.04) discard;
            if (texel.a < 0.995) {
                texel.rgb /= texel.a;
            }
            if (uColorMode > 1.5) {
                texel.rgb = mapDmgHd2d(texel.rgb);
            }
        }
        // Subtle warm directional rim lift on midground & foreground sprites
        if (uPassMode > 1.5 && uPassMode < 2.5 && uDepth > 0.25) {
            texel.rgb = min(texel.rgb * 1.04 + vec3(0.012, 0.010, 0.004), vec3(1.0));
        }
    }

    OUT_COLOR = texel * colDiffuse * fragColor;
}
"#;

pub struct ShaderBank {
    pub sharp: ffi::Shader,
    pub sharp_src_size: i32,
    pub sharp_dst_size: i32,

    pub crt: ffi::Shader,
    pub crt_src_size: i32,
    pub crt_dst_size: i32,

    pub gb_glass: ffi::Shader,
    pub gb_prev_tex: i32,
    pub gb_src_size: i32,
    pub gb_pal: [i32; 4],
    pub gb_ghost_mix: i32,
    pub gb_apply_dmg_pal: i32,

    pub gba_lcd: ffi::Shader,
    pub gba_prev_tex: i32,
    pub gba_src_size: i32,
    pub gba_ghost_mix: i32,

    pub hd2d: ffi::Shader,
    pub hd2d_src_size: i32,
    pub hd2d_dst_size: i32,
    pub hd2d_tilt: i32,
    pub hd2d_shadow_offset: i32,
    pub hd2d_depth: i32,
    pub hd2d_pass_mode: i32,
    pub hd2d_color_mode: i32,
    pub hd2d_pal: [i32; 4],
}

impl ShaderBank {
    pub fn load() -> Self {
        let sharp = compile_frag(SHARP_BODY);
        let crt = compile_frag(CRT_BODY);
        let gb_glass = compile_frag(GB_GLASS_BODY);
        let gba_lcd = compile_frag(GBA_LCD_BODY);
        let hd2d = compile_frag(HD2D_LAYER_BODY);

        unsafe {
            Self {
                sharp,
                sharp_src_size: loc(sharp, c"uSrcSize"),
                sharp_dst_size: loc(sharp, c"uDstSize"),

                crt,
                crt_src_size: loc(crt, c"uSrcSize"),
                crt_dst_size: loc(crt, c"uDstSize"),

                gb_glass,
                gb_prev_tex: loc(gb_glass, c"uPrevTex"),
                gb_src_size: loc(gb_glass, c"uSrcSize"),
                gb_pal: [
                    loc(gb_glass, c"uPal0"),
                    loc(gb_glass, c"uPal1"),
                    loc(gb_glass, c"uPal2"),
                    loc(gb_glass, c"uPal3"),
                ],
                gb_ghost_mix: loc(gb_glass, c"uGhostMix"),
                gb_apply_dmg_pal: loc(gb_glass, c"uApplyDmgPal"),

                gba_lcd,
                gba_prev_tex: loc(gba_lcd, c"uPrevTex"),
                gba_src_size: loc(gba_lcd, c"uSrcSize"),
                gba_ghost_mix: loc(gba_lcd, c"uGhostMix"),

                hd2d,
                hd2d_src_size: loc(hd2d, c"uSrcSize"),
                hd2d_dst_size: loc(hd2d, c"uDstSize"),
                hd2d_tilt: loc(hd2d, c"uTilt"),
                hd2d_shadow_offset: loc(hd2d, c"uShadowOffset"),
                hd2d_depth: loc(hd2d, c"uDepth"),
                hd2d_pass_mode: loc(hd2d, c"uPassMode"),
                hd2d_color_mode: loc(hd2d, c"uColorMode"),
                hd2d_pal: [
                    loc(hd2d, c"uPal0"),
                    loc(hd2d, c"uPal1"),
                    loc(hd2d, c"uPal2"),
                    loc(hd2d, c"uPal3"),
                ],
            }
        }
    }
}

unsafe fn loc(sh: ffi::Shader, name: &std::ffi::CStr) -> i32 {
    if sh.id == 0 {
        -1
    } else {
        unsafe { ffi::GetShaderLocation(sh, name.as_ptr()) }
    }
}

impl Drop for ShaderBank {
    fn drop(&mut self) {
        unsafe {
            if ffi::IsWindowReady() {
                let default_id = ffi::rlGetShaderIdDefault();
                for sh in [self.sharp, self.crt, self.gb_glass, self.gba_lcd, self.hd2d] {
                    if sh.id != 0 && sh.id != default_id {
                        ffi::UnloadShader(sh);
                    }
                }
            }
        }
    }
}
