#include "cli.h"

#include <assert.h>
#include <stdio.h>
#include <string.h>

static const char *fake_env(const char *key, void *ctx) {
    (void)ctx;
    if (strcmp(key, "GIZLET_APP_ID") == 0) return "io.gizlet.test-nes";
    if (strcmp(key, "GIZLET_SAVE_DIR") == 0) return "/tmp/save";
    if (strcmp(key, "GIZLET_SWAP_AB") == 0) return "1";
    if (strcmp(key, "GIZLET_LANG") == 0) return "zh-CN";
    if (strcmp(key, "GIZLET_FONT_DIR") == 0) return "/data/custom-fonts";
    return NULL;
}

static void assert_inferred(const EnvConfig *env, const char *entry, const char *expected) {
    ParsedCommand cmd;
    char err[256];
    char entry_arg[256];
    snprintf(entry_arg, sizeof(entry_arg), "--entry=%s", entry);
    const char *argv[] = {"run", "--dir=/roms", entry_arg, "--save=/s"};
    assert(parse_cli_args(4, argv, env, &cmd, err, sizeof(err)) == 0);
    assert(cmd.run.core_name != NULL);
    assert(strcmp(cmd.run.core_name, expected) == 0);
}

static void assert_explicit(const EnvConfig *env, const char *entry, const char *core_arg,
                            const char *expected) {
    ParsedCommand cmd;
    char err[256];
    char entry_arg[256];
    char core_flag[128];
    snprintf(entry_arg, sizeof(entry_arg), "--entry=%s", entry);
    snprintf(core_flag, sizeof(core_flag), "--core=%s", core_arg);
    const char *argv[] = {"run", "--dir=/roms", entry_arg, "--save=/s", "--", core_flag};
    assert(parse_cli_args(6, argv, env, &cmd, err, sizeof(err)) == 0);
    assert(cmd.run.core_name != NULL);
    assert(strcmp(cmd.run.core_name, expected) == 0);
}

int main(void) {
    EnvConfig env = load_env_config(fake_env, NULL);
    assert(strcmp(env.app_id, "io.gizlet.test-nes") == 0);
    assert(strcmp(env.swap_ab, "1") == 0);
    assert(strcmp(env.lang, "zh-CN") == 0);
    assert(strcmp(env.font_dir, "/data/custom-fonts") == 0);

    ParsedCommand cmd;
    char err[256];

    const char *argv1[] = {"run", "--dir=/roms", "--entry=mario.nes", "--", "--headless", "--max-frames=120"};
    assert(parse_cli_args(6, argv1, &env, &cmd, err, sizeof(err)) == 0);
    assert(cmd.kind == CMD_RUN);
    assert(strcmp(cmd.run.core_name, "nestopia") == 0);
    assert(cmd.run.pass_count == 2);

    /* Original 6 cores */
    assert_inferred(&env, "game.gbc", "gambatte");
    assert_inferred(&env, "game.gba", "mgba");
    assert_inferred(&env, "game.sfc", "snes9x2010");
    assert_inferred(&env, "game.smc", "snes9x2010");
    assert_inferred(&env, "game.pce", "beetle_pce_fast");
    assert_inferred(&env, "game.ccd", "beetle_pce_fast");
    assert_inferred(&env, "game.ws", "beetle_wswan");
    assert_inferred(&env, "game.wsc", "beetle_wswan");

    /* 9 new 2D cores */
    assert_inferred(&env, "sonic.md", "genesis_plus_gx");
    assert_inferred(&env, "sonic.gen", "genesis_plus_gx");
    assert_inferred(&env, "sonic.smd", "genesis_plus_gx");
    assert_inferred(&env, "sonic.bin", "genesis_plus_gx");
    assert_inferred(&env, "alex.sms", "genesis_plus_gx");
    assert_inferred(&env, "gg.gg", "genesis_plus_gx");
    assert_inferred(&env, "sg.sg", "genesis_plus_gx");
    assert_inferred(&env, "cd.chd", "genesis_plus_gx");
    assert_inferred(&env, "knuckles.32x", "picodrive");
    assert_inferred(&env, "pitfall.a26", "stella2014");
    assert_inferred(&env, "slug.ngp", "mednafen_ngp");
    assert_inferred(&env, "slug.ngc", "mednafen_ngp");
    assert_inferred(&env, "chips.lnx", "handy");
    assert_inferred(&env, "demo.o", "handy");
    assert_inferred(&env, "wario.vb", "mednafen_vb");
    assert_inferred(&env, "wario.vboy", "mednafen_vb");
    assert_inferred(&env, "ball.mgw", "gw");
    assert_inferred(&env, "metal.rom", "bluemsx");
    assert_inferred(&env, "metal.mx1", "bluemsx");
    assert_inferred(&env, "metal.mx2", "bluemsx");
    assert_inferred(&env, "disk.dsk", "bluemsx");
    assert_inferred(&env, "tape.cas", "bluemsx");
    assert_inferred(&env, "dk.col", "bluemsx");
    assert_inferred(&env, "celeste.p8", "fake08");
    assert_inferred(&env, "celeste.p8.png", "fake08");
    assert_inferred(&env, "CELESTE.P8.PNG", "fake08");

    /* Plain .png must NOT be inferred as PICO-8 */
    const char *argv_png[] = {"run", "--dir=/roms", "--entry=cover.png", "--save=/s"};
    assert(parse_cli_args(4, argv_png, &env, &cmd, err, sizeof(err)) != 0);

    /* Ambiguous .cue requires explicit --core; works with explicit Sega CD or PCE-CD core */
    const char *argv_cue_ambig[] = {"run", "--dir=/roms", "--entry=disc.cue", "--save=/s"};
    assert(parse_cli_args(4, argv_cue_ambig, &env, &cmd, err, sizeof(err)) != 0);
    assert(strstr(err, ".cue") != NULL);
    assert_explicit(&env, "disc.cue", "beetle_pce_fast", "beetle_pce_fast");
    assert_explicit(&env, "disc.cue", "pce_cd", "beetle_pce_fast");
    assert_explicit(&env, "disc.cue", "genesis_plus_gx", "genesis_plus_gx");
    assert_explicit(&env, "disc.cue", "picodrive", "picodrive");

    /* .bin defaults to genesis_plus_gx, overridable via --core stella2014 or --core picodrive */
    assert_explicit(&env, "combat.bin", "stella2014", "stella2014");
    assert_explicit(&env, "combat.bin", "atari2600", "stella2014");
    assert_explicit(&env, "game.bin", "picodrive", "picodrive");

    /* Explicit aliases */
    assert_explicit(&env, "pack.zip", "snes", "snes9x2010");
    assert_explicit(&env, "pack.zip", "snes9x2010", "snes9x2010");
    assert_explicit(&env, "pack.zip", "snes9x", "snes9x2010");
    assert_explicit(&env, "pack.zip", "bsnes_mercury_performance", "snes9x2010");
    assert_explicit(&env, "pack.zip", "bsnes_mercury_performance_libretro.so", "snes9x2010");
    assert_explicit(&env, "pack.zip", "mednafen_pce_fast_libretro.so", "beetle_pce_fast");
    assert_explicit(&env, "pack.zip", "wswan", "beetle_wswan");
    assert_explicit(&env, "pack.zip", "md", "genesis_plus_gx");
    assert_explicit(&env, "pack.zip", "32x", "picodrive");
    assert_explicit(&env, "pack.zip", "beetle_ngp", "mednafen_ngp");
    assert_explicit(&env, "pack.zip", "lynx", "handy");
    assert_explicit(&env, "pack.zip", "virtualboy", "mednafen_vb");
    assert_explicit(&env, "pack.zip", "gameandwatch", "gw");
    assert_explicit(&env, "pack.zip", "msx2", "bluemsx");
    assert_explicit(&env, "pack.zip", "pico-8", "fake08");

    /* Safety & error cases */
    const char *argv4[] = {"run", "--dir=/roms", "--entry=../escape.nes", "--save=/s"};
    assert(parse_cli_args(4, argv4, &env, &cmd, err, sizeof(err)) != 0);

    const char *argv5[] = {"run", "--dir=/roms", "--entry=game.rom", "--save=/s", "--", "--core", "unknown"};
    assert(parse_cli_args(7, argv5, &env, &cmd, err, sizeof(err)) != 0);

    const char *argv6[] = {"run", "--dir=/roms", "--entry=mario.zip", "--save=/s"};
    assert(parse_cli_args(4, argv6, &env, &cmd, err, sizeof(err)) == 0);
    assert(cmd.run.core_name == NULL);

    const char *argv15[] = {"run", "--dir=/roms", "--entry=game.sfc", "--save=/s", "--", "--core", "unknown_snes"};
    assert(parse_cli_args(7, argv15, &env, &cmd, err, sizeof(err)) != 0);

    puts("test_runner: all CLI tests passed");
    return 0;
}
