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

    const char *argv2[] = {"run", "--dir=/roms", "--entry=game.gbc", "--save=/s"};
    assert(parse_cli_args(4, argv2, &env, &cmd, err, sizeof(err)) == 0);
    assert(strcmp(cmd.run.core_name, "gambatte") == 0);

    const char *argv3[] = {"run", "--dir=/roms", "--entry=game.gba", "--save=/s"};
    assert(parse_cli_args(4, argv3, &env, &cmd, err, sizeof(err)) == 0);
    assert(strcmp(cmd.run.core_name, "mgba") == 0);

    const char *argv4[] = {"run", "--dir=/roms", "--entry=../escape.nes", "--save=/s"};
    assert(parse_cli_args(4, argv4, &env, &cmd, err, sizeof(err)) != 0);

    const char *argv5[] = {"run", "--dir=/roms", "--entry=game.rom", "--save=/s", "--", "--core", "unknown"};
    assert(parse_cli_args(7, argv5, &env, &cmd, err, sizeof(err)) != 0);

    const char *argv6[] = {"run", "--dir=/roms", "--entry=mario.zip", "--save=/s"};
    assert(parse_cli_args(4, argv6, &env, &cmd, err, sizeof(err)) == 0);
    assert(cmd.run.core_name == NULL);

    const char *argv7[] = {"run", "--dir=/roms", "--entry=game.sfc", "--save=/s"};
    assert(parse_cli_args(4, argv7, &env, &cmd, err, sizeof(err)) == 0);
    assert(strcmp(cmd.run.core_name, "bsnes_mercury_performance") == 0);

    const char *argv8[] = {"run", "--dir=/roms", "--entry=game.smc", "--save=/s"};
    assert(parse_cli_args(4, argv8, &env, &cmd, err, sizeof(err)) == 0);
    assert(strcmp(cmd.run.core_name, "bsnes_mercury_performance") == 0);

    const char *argv9[] = {"run", "--dir=/roms", "--entry=game.pce", "--save=/s"};
    assert(parse_cli_args(4, argv9, &env, &cmd, err, sizeof(err)) == 0);
    assert(strcmp(cmd.run.core_name, "beetle_pce_fast") == 0);

    const char *argv10[] = {"run", "--dir=/roms", "--entry=game.ws", "--save=/s"};
    assert(parse_cli_args(4, argv10, &env, &cmd, err, sizeof(err)) == 0);
    assert(strcmp(cmd.run.core_name, "beetle_wswan") == 0);

    const char *argv11[] = {"run", "--dir=/roms", "--entry=game.wsc", "--save=/s"};
    assert(parse_cli_args(4, argv11, &env, &cmd, err, sizeof(err)) == 0);
    assert(strcmp(cmd.run.core_name, "beetle_wswan") == 0);

    const char *argv12[] = {"run", "--dir=/roms", "--entry=pack.zip", "--save=/s", "--", "--core=snes"};
    assert(parse_cli_args(6, argv12, &env, &cmd, err, sizeof(err)) == 0);
    assert(strcmp(cmd.run.core_name, "bsnes_mercury_performance") == 0);

    const char *argv13[] = {"run", "--dir=/roms", "--entry=pack.zip", "--save=/s", "--", "--core=mednafen_pce_fast_libretro.so"};
    assert(parse_cli_args(6, argv13, &env, &cmd, err, sizeof(err)) == 0);
    assert(strcmp(cmd.run.core_name, "beetle_pce_fast") == 0);

    const char *argv14[] = {"run", "--dir=/roms", "--entry=pack.zip", "--save=/s", "--", "--core=wswan"};
    assert(parse_cli_args(6, argv14, &env, &cmd, err, sizeof(err)) == 0);
    assert(strcmp(cmd.run.core_name, "beetle_wswan") == 0);

    const char *argv15[] = {"run", "--dir=/roms", "--entry=game.sfc", "--save=/s", "--", "--core", "snes9x"};
    assert(parse_cli_args(7, argv15, &env, &cmd, err, sizeof(err)) != 0);

    puts("test_runner: all CLI tests passed");
    return 0;
}
