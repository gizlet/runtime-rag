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

/// L1 GB Micro-Relief Optical Glass shader (inspired by Pocket Museum's reflective LCD):
/// - Live palette mapping for 4-shade DMG frames (passes GBC color frames through)
/// - Softly feathered 5-tap directional micro-relief shadow cast by darker floating LCD ink onto
///   the reflective glass substrate underneath, swinging 360° with Right Stick / pointer tilt
/// - Opposite micro-lift parallax between ink and substrate + dynamic warm backplate glass sheen
/// - Crisp physical LCD dot-matrix pixel grid + recessed glass bezel depth + LCD ghosting blend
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
uniform vec2 uTilt;
uniform vec2 uLightDir;

vec3 mapDmg(vec3 rgb) {
    if (uApplyDmgPal < 0.5) {
        return rgb;
    }
    float lum = dot(rgb, vec3(0.299, 0.587, 0.114));
    if (uApplyDmgPal > 1.5) {
        // Smooth 4-stop reflective handheld LCD ramp (Retro Green / Pocket Amber) for color cores:
        // preserves rich sprite & tile shading while delivering authentic olive-green / amber glass.
        float t = clamp((lum - 0.04) / 0.92, 0.0, 1.0);
        t = mix(t, t * t * (3.0 - 2.0 * t), 0.35);
        float s = t * 3.0;
        if (s < 1.0) return mix(uPal0.rgb, uPal1.rgb, s);
        if (s < 2.0) return mix(uPal1.rgb, uPal2.rgb, s - 1.0);
        return mix(uPal2.rgb, uPal3.rgb, s - 2.0);
    }
    if (lum < 0.22) return uPal0.rgb;
    if (lum < 0.52) return uPal1.rgb;
    if (lum < 0.80) return uPal2.rgb;
    return uPal3.rgb;
}

float pixelInk(vec3 rgb) {
    float lum = dot(rgb, vec3(0.299, 0.587, 0.114));
    // Shade-weighted relief density: lightest substrate (lum ~1) casts 0; darker ink casts denser shadow.
    return smoothstep(0.14, 0.92, clamp(1.0 - lum, 0.0, 1.0));
}

float sampleInk(vec2 uv) {
    vec2 c = clamp(uv, vec2(0.0), vec2(1.0));
    vec3 r = mix(TEX(texture0, c).rgb, TEX(uPrevTex, c).rgb, uGhostMix);
    return pixelInk(r);
}

void main() {
    vec2 uv = fragTexCoord;
    vec2 px = 1.0 / max(uSrcSize, vec2(1.0));

    // Opposite micro-lift parallax on the floating LCD ink plane
    vec2 inkUv = clamp(uv + uTilt * (px * 0.65), vec2(0.0), vec2(1.0));
    vec3 curRaw = TEX(texture0, inkUv).rgb;
    vec3 prevRaw = TEX(uPrevTex, inkUv).rgb;
    vec3 raw = mix(curRaw, prevRaw, uGhostMix);

    vec3 col = mapDmg(raw);
    float selfInk = pixelInk(raw);

    // Subtle warm reflective backplate sheen shifting with tilt (strongest on exposed light glass)
    vec2 sheenPos = vec2(0.30, 0.24) + uTilt * 0.16;
    float sheenDist = length((uv - sheenPos) * vec2(1.0, 1.15));
    float sheen = clamp(1.0 - sheenDist / 0.78, 0.0, 1.0);
    sheen = sheen * sheen * (1.0 - selfInk * 0.72) * 0.14;
    vec3 sheenTint = uApplyDmgPal > 0.5 ? mix(uPal3.rgb, vec3(1.0, 0.98, 0.88), 0.55) : vec3(1.0, 0.98, 0.86);
    col = min(col + sheenTint * sheen, vec3(1.0));

    // Softly feathered 5-tap micro-relief shadow onto reflective glass substrate underneath
    vec2 shBase = uv - uLightDir * (px * 1.85) - uTilt * (px * 0.45);
    vec2 fr = px * 0.44;
    float caster = sampleInk(shBase) * 0.36
                 + (sampleInk(shBase + vec2( fr.x,  fr.y))
                  + sampleInk(shBase + vec2(-fr.x,  fr.y))
                  + sampleInk(shBase + vec2( fr.x, -fr.y))
                  + sampleInk(shBase + vec2(-fr.x, -fr.y))) * 0.16;
    float shadowAmt = max(0.0, caster - selfInk * 0.58) * 0.52;
    vec3 shadowTint = uApplyDmgPal > 0.5 ? (uPal0.rgb * 0.55) : vec3(0.04, 0.05, 0.08);
    col = mix(col, shadowTint, shadowAmt);

    // Physical LCD dot-matrix cell gap
    vec2 cell = fract(inkUv * uSrcSize);
    float gridX = smoothstep(0.0, 0.08, cell.x) * smoothstep(1.0, 0.92, cell.x);
    float gridY = smoothstep(0.0, 0.08, cell.y) * smoothstep(1.0, 0.92, cell.y);
    col *= mix(0.87, 1.0, gridX * gridY);

    // Recessed reflective optical-glass peripheral vignette
    vec2 vc = (uv - 0.5) * vec2(1.32, 1.44);
    float vig = smoothstep(1.08, 0.42, length(vc));
    col *= mix(0.68, 1.03, vig);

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

/// L2 HD-2D Layered 3D Diorama Theater shader (paired with hardware 3D planes via `BeginMode3D`
/// for perspective-correct straight geometry and zero fragment UV warp cost):
/// - `uPassMode == 0`: Background Far layer (5-tap wide Gaussian DOF blur when detailed,
///                     desaturation, atmospheric aerial haze, gallery studio spotlight & vignette)
/// - `uPassMode == 1`: Cast Shadow pass (silky 5-tap bilinear / 9-tap point Gaussian penumbra
///                     physically resting on the receiver Z plane behind the caster!)
/// - `uPassMode == 2`: Midground / Stage / Foreground Sprite layer (optional fringe-free soft focus
///                     for distant GBA midground, anti-shimmer sharp-bilinear for stage/sprites,
///                     warm directional key-light lift on sprites, and matching theater vignette)
/// - `uPassMode == 3`: Flat Locked HUD layer (drawn in 2D after `EndMode3D()`, zero blur/vignette)
const HD2D_LAYER_BODY: &str = r#"
uniform sampler2D texture0;
uniform vec4 colDiffuse;
uniform vec2 uSrcSize;
uniform vec2 uDstSize;
uniform float uDepth;       // Signed Z depth in [-1.0, +1.0]
uniform float uPassMode;    // 0=BG_FAR+DOF, 1=Soft Shadow, 2=Stage/Sprite Layer, 3=Flat HUD
uniform float uColorMode;   // 0=normal, 1=GBA color correct, 2=DMG 4-shade palette
uniform float uBlur;        // Blur/feather radius in source texels (0=crisp)
uniform float uShadowAlpha; // Pass 1: peak shadow opacity; Pass 0/2: aerial perspective haze mix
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
    vec2 uv = fragTexCoord;
    vec2 px = 1.0 / max(uSrcSize, vec2(1.0));

    // Pass 1: Silky Feathered Penumbra Cast Shadow (tuned for RK3326 Mali-G31 60 FPS)
    // uPassMode ~ 1.0 = 3-tap equilateral triangle (sprites), ~ 1.25 = fast 1-tap wide-feathered bilinear (scenery)
    if (uPassMode > 0.5 && uPassMode < 1.5) {
        if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
            discard;
        }
        vec2 d = px * max(uBlur, 0.8);
        float a;
        if (uColorMode > 0.5 && uColorMode < 1.5) {
            // GBA layers use point sampling (fringe-free BLDALPHA): 5-tap rotated diamond softens cleanly.
            a = TEX(texture0, uv).a * 0.28
              + (TEX(texture0, clamp(uv + vec2( d.x,  d.y), vec2(0.0), vec2(1.0))).a
               + TEX(texture0, clamp(uv + vec2(-d.x,  d.y), vec2(0.0), vec2(1.0))).a
               + TEX(texture0, clamp(uv + vec2( d.x, -d.y), vec2(0.0), vec2(1.0))).a
               + TEX(texture0, clamp(uv + vec2(-d.x, -d.y), vec2(0.0), vec2(1.0))).a) * 0.18;
        } else if (uPassMode > 1.15) {
            // Scenery shadow (BgMid): 1 hardware-bilinear tap with wide soft-feather ramp (0.04..0.96)
            // stays silky at 2.5x–4x magnification while halving Mali-G31 texture bandwidth!
            a = TEX(texture0, uv).a;
        } else {
            // Foreground sprite shadow (SprFront): 3 equilateral taps blend 12 texels isotropically!
            a = (TEX(texture0, clamp(uv + vec2(0.0, -d.y), vec2(0.0), vec2(1.0))).a
               + TEX(texture0, clamp(uv + vec2( d.x * 0.866, d.y * 0.5), vec2(0.0), vec2(1.0))).a
               + TEX(texture0, clamp(uv + vec2(-d.x * 0.866, d.y * 0.5), vec2(0.0), vec2(1.0))).a) * 0.3333;
        }
        float sa = smoothstep(0.04, 0.96, a);
        if (sa < 0.015) discard;
        // Cool indigo-charcoal gallery diorama shadow
        OUT_COLOR = vec4(0.028, 0.032, 0.072, sa * uShadowAlpha);
        return;
    }

    // Pass 0: Far Background + 9-Tap Creamy Gaussian Bokeh DOF + Aerial Perspective Haze + Studio Spotlight
    if (uPassMode < 0.5) {
        vec2 cuv = clamp(uv, vec2(0.002), vec2(0.998));
        vec3 col;
        if (uBlur > 0.05) {
            vec2 d = px * uBlur;
            vec2 d_in = d * 0.55;
            vec2 lo = vec2(0.002);
            vec2 hi = vec2(0.998);
            col = TEX(texture0, cuv).rgb * 0.20
                + (TEX(texture0, clamp(cuv + vec2( d_in.x, 0.0), lo, hi)).rgb
                 + TEX(texture0, clamp(cuv - vec2( d_in.x, 0.0), lo, hi)).rgb
                 + TEX(texture0, clamp(cuv + vec2(0.0,  d_in.y), lo, hi)).rgb
                 + TEX(texture0, clamp(cuv - vec2(0.0,  d_in.y), lo, hi)).rgb) * 0.11
                + (TEX(texture0, clamp(cuv + vec2( d.x,  d.y), lo, hi)).rgb
                 + TEX(texture0, clamp(cuv + vec2(-d.x,  d.y), lo, hi)).rgb
                 + TEX(texture0, clamp(cuv + vec2( d.x, -d.y), lo, hi)).rgb
                 + TEX(texture0, clamp(cuv + vec2(-d.x, -d.y), lo, hi)).rgb) * 0.09;
        } else {
            col = TEX(texture0, cuv).rgb;
        }
        if (uColorMode > 1.5) {
            col = mapDmgHd2d(col);
        } else if (uColorMode > 0.5) {
            col = gbaCorrect(col);
        }
        if (uBlur > 0.05) {
            // Smooth depth-proportional atmospheric desaturation + cool aerial perspective haze
            float blurT = clamp(uBlur / 2.65, 0.0, 1.0);
            float luma = dot(col, vec3(0.299, 0.587, 0.114));
            col = mix(vec3(luma), col, mix(1.0, 0.72, blurT));
            vec3 haze = (uColorMode > 1.5) ? uPal3.rgb : vec3(0.73, 0.84, 1.0);
            col = mix(col, haze, uShadowAlpha);
        }
        // Fast combined gallery spotlight + theater vignette (6 MAD ops, zero sqrt on Mali-G31)
        vec2 c0 = cuv - vec2(0.5, 0.44);
        float vig = clamp(1.16 - dot(c0, c0) * 1.45, 0.62, 1.06);
        col *= vig;

        OUT_COLOR = vec4(col, 1.0) * colDiffuse * fragColor;
        return;
    }

    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
        discard;
    }

    // Pass 2 (Stage/Mid/Sprites) & Pass 3 (Flat Locked HUD)
    vec4 texel;
    if (uColorMode > 0.5 && uColorMode < 1.5) {
        if (uPassMode < 2.5 && uBlur > 0.05) {
            // Alpha-weighted optical soft focus for distant GBA midground behind foreground stage:
            // GBA midground uses point sampling (fringe-free BLDALPHA), so always step >= 1.0
            // source texel and modulate blend strength smoothly by `uBlur` in [0, 1].
            float t = clamp(uBlur, 0.0, 1.0);
            vec2 d = px * mix(1.0, 1.5, t);
            vec4 c0 = TEX(texture0, uv);
            vec4 c1 = TEX(texture0, clamp(uv + vec2( d.x, 0.0), vec2(0.0), vec2(1.0)));
            vec4 c2 = TEX(texture0, clamp(uv - vec2( d.x, 0.0), vec2(0.0), vec2(1.0)));
            vec4 c3 = TEX(texture0, clamp(uv + vec2( 0.0, d.y), vec2(0.0), vec2(1.0)));
            vec4 c4 = TEX(texture0, clamp(uv - vec2( 0.0, d.y), vec2(0.0), vec2(1.0)));
            float wc = mix(1.0, 0.36, t);
            float wn = (1.0 - wc) * 0.25;
            float wa = c0.a * wc + (c1.a + c2.a + c3.a + c4.a) * wn;
            if (wa < 0.04) discard;
            vec3 wsum = c0.rgb * (c0.a * wc)
                      + (c1.rgb * c1.a + c2.rgb * c2.a + c3.rgb * c3.a + c4.rgb * c4.a) * wn;
            texel = vec4(gbaCorrect(wsum / wa), wa);
        } else {
            texel = TEX(texture0, uv);
            if (texel.a < 0.04) discard;
            texel.rgb = gbaCorrect(texel.rgb);
        }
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

    if (uPassMode < 2.5) {
        // Optional subtle aerial haze on midground layers behind foreground stage
        if (uShadowAlpha > 0.005) {
            vec3 haze = (uColorMode > 1.5) ? uPal3.rgb : vec3(0.73, 0.84, 1.0);
            texel.rgb = mix(texel.rgb, haze, uShadowAlpha);
        }
        // Subtle warm key-light highlight pop on foreground characters/sprites
        if (uDepth > 0.14) {
            texel.rgb = min(texel.rgb * 1.045 + vec3(0.014, 0.011, 0.004), vec3(1.0));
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
    pub gb_tilt: i32,
    pub gb_light_dir: i32,

    pub gba_lcd: ffi::Shader,
    pub gba_prev_tex: i32,
    pub gba_src_size: i32,
    pub gba_ghost_mix: i32,

    pub hd2d: ffi::Shader,
    pub hd2d_src_size: i32,
    pub hd2d_dst_size: i32,
    pub hd2d_depth: i32,
    pub hd2d_pass_mode: i32,
    pub hd2d_color_mode: i32,
    pub hd2d_blur: i32,
    pub hd2d_shadow_alpha: i32,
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
                gb_tilt: loc(gb_glass, c"uTilt"),
                gb_light_dir: loc(gb_glass, c"uLightDir"),

                gba_lcd,
                gba_prev_tex: loc(gba_lcd, c"uPrevTex"),
                gba_src_size: loc(gba_lcd, c"uSrcSize"),
                gba_ghost_mix: loc(gba_lcd, c"uGhostMix"),

                hd2d,
                hd2d_src_size: loc(hd2d, c"uSrcSize"),
                hd2d_dst_size: loc(hd2d, c"uDstSize"),
                hd2d_depth: loc(hd2d, c"uDepth"),
                hd2d_pass_mode: loc(hd2d, c"uPassMode"),
                hd2d_color_mode: loc(hd2d, c"uColorMode"),
                hd2d_blur: loc(hd2d, c"uBlur"),
                hd2d_shadow_alpha: loc(hd2d, c"uShadowAlpha"),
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
