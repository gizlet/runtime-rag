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

    puts("test_runner: all CLI tests passed");
    return 0;
}
