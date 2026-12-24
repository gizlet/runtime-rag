#define _POSIX_C_SOURCE 200809L

#include "cli.h"

#include <ctype.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    const char *alias;
    const char *canonical;
} CoreMapping;

static const CoreMapping CORE_TABLE[] = {
    {"nestopia", "nestopia"},
    {"nestopia_libretro", "nestopia"},
    {"nestopia_libretro.so", "nestopia"},
    {"nes", "nestopia"},
    {"fc", "nestopia"},
    {"fds", "nestopia"},

    {"gambatte", "gambatte"},
    {"gambatte_libretro", "gambatte"},
    {"gambatte_libretro.so", "gambatte"},
    {"gb", "gambatte"},
    {"gbc", "gambatte"},

    {"mgba", "mgba"},
    {"mgba_libretro", "mgba"},
    {"mgba_libretro.so", "mgba"},
    {"gba", "mgba"},

    {"bsnes_mercury_performance", "bsnes_mercury_performance"},
    {"bsnes_mercury_performance_libretro", "bsnes_mercury_performance"},
    {"bsnes_mercury_performance_libretro.so", "bsnes_mercury_performance"},
    {"bsnes_mercury", "bsnes_mercury_performance"},
    {"bsnes-mercury", "bsnes_mercury_performance"},
    {"bsnes-mercury-performance", "bsnes_mercury_performance"},
    {"bsnes", "bsnes_mercury_performance"},
    {"snes", "bsnes_mercury_performance"},
    {"sfc", "bsnes_mercury_performance"},
    {"smc", "bsnes_mercury_performance"},

    {"beetle_pce_fast", "beetle_pce_fast"},
    {"beetle-pce-fast", "beetle_pce_fast"},
    {"mednafen_pce_fast", "beetle_pce_fast"},
    {"mednafen_pce_fast_libretro", "beetle_pce_fast"},
    {"mednafen_pce_fast_libretro.so", "beetle_pce_fast"},
    {"pce", "beetle_pce_fast"},
    {"pce_fast", "beetle_pce_fast"},
    {"pce_cd", "beetle_pce_fast"},
    {"pcecd", "beetle_pce_fast"},
    {"tg16", "beetle_pce_fast"},

    {"beetle_wswan", "beetle_wswan"},
    {"beetle-wswan", "beetle_wswan"},
    {"mednafen_wswan", "beetle_wswan"},
    {"mednafen_wswan_libretro", "beetle_wswan"},
    {"mednafen_wswan_libretro.so", "beetle_wswan"},
    {"wswan", "beetle_wswan"},
    {"ws", "beetle_wswan"},
    {"wsc", "beetle_wswan"},

    {"genesis_plus_gx", "genesis_plus_gx"},
    {"genesis-plus-gx", "genesis_plus_gx"},
    {"genesis_plus_gx_libretro", "genesis_plus_gx"},
    {"genesis_plus_gx_libretro.so", "genesis_plus_gx"},
    {"genplus", "genesis_plus_gx"},
    {"md", "genesis_plus_gx"},
    {"megadrive", "genesis_plus_gx"},
    {"genesis", "genesis_plus_gx"},
    {"sms", "genesis_plus_gx"},
    {"gg", "genesis_plus_gx"},
    {"gamegear", "genesis_plus_gx"},
    {"sg1000", "genesis_plus_gx"},
    {"segacd", "genesis_plus_gx"},
    {"mcd", "genesis_plus_gx"},

    {"picodrive", "picodrive"},
    {"picodrive_libretro", "picodrive"},
    {"picodrive_libretro.so", "picodrive"},
    {"32x", "picodrive"},
    {"sega32x", "picodrive"},

    {"stella2014", "stella2014"},
    {"stella2014_libretro", "stella2014"},
    {"stella2014_libretro.so", "stella2014"},
    {"stella", "stella2014"},
    {"atari2600", "stella2014"},
    {"a26", "stella2014"},
    {"2600", "stella2014"},

    {"mednafen_ngp", "mednafen_ngp"},
    {"mednafen_ngp_libretro", "mednafen_ngp"},
    {"mednafen_ngp_libretro.so", "mednafen_ngp"},
    {"beetle_ngp", "mednafen_ngp"},
    {"beetle-ngp", "mednafen_ngp"},
    {"neopop", "mednafen_ngp"},
    {"ngp", "mednafen_ngp"},
    {"ngpc", "mednafen_ngp"},

    {"handy", "handy"},
    {"handy_libretro", "handy"},
    {"handy_libretro.so", "handy"},
    {"lynx", "handy"},

    {"mednafen_vb", "mednafen_vb"},
    {"mednafen_vb_libretro", "mednafen_vb"},
    {"mednafen_vb_libretro.so", "mednafen_vb"},
    {"beetle_vb", "mednafen_vb"},
    {"beetle-vb", "mednafen_vb"},
    {"vb", "mednafen_vb"},
    {"vboy", "mednafen_vb"},
    {"virtualboy", "mednafen_vb"},

    {"gw", "gw"},
    {"gw_libretro", "gw"},
    {"gw_libretro.so", "gw"},
    {"gameandwatch", "gw"},
    {"mgw", "gw"},

    {"bluemsx", "bluemsx"},
    {"bluemsx_libretro", "bluemsx"},
    {"bluemsx_libretro.so", "bluemsx"},
    {"msx", "bluemsx"},
    {"msx2", "bluemsx"},
    {"coleco", "bluemsx"},

    {"fake08", "fake08"},
    {"fake-08", "fake08"},
    {"fake08_libretro", "fake08"},
    {"fake08_libretro.so", "fake08"},
    {"pico8", "fake08"},
    {"pico-8", "fake08"},
    {"p8", "fake08"},
};

typedef struct {
    const char *ext;
    const char *canonical;
} ExtMapping;

static const ExtMapping EXT_TABLE[] = {
    {".nes", "nestopia"},
    {".fds", "nestopia"},
    {".unf", "nestopia"},
    {".unif", "nestopia"},
    {".gb", "gambatte"},
    {".gbc", "gambatte"},
    {".gba", "mgba"},
    {".sfc", "bsnes_mercury_performance"},
    {".smc", "bsnes_mercury_performance"},
    {".pce", "beetle_pce_fast"},
    {".ccd", "beetle_pce_fast"},
    {".ws", "beetle_wswan"},
    {".wsc", "beetle_wswan"},
    {".md", "genesis_plus_gx"},
    {".gen", "genesis_plus_gx"},
    {".smd", "genesis_plus_gx"},
    {".bin", "genesis_plus_gx"},
    {".sms", "genesis_plus_gx"},
    {".gg", "genesis_plus_gx"},
    {".sg", "genesis_plus_gx"},
    {".chd", "genesis_plus_gx"},
    {".32x", "picodrive"},
    {".a26", "stella2014"},
    {".ngp", "mednafen_ngp"},
    {".ngc", "mednafen_ngp"},
    {".lnx", "handy"},
    {".lyx", "handy"},
    {".o", "handy"},
    {".vb", "mednafen_vb"},
    {".vboy", "mednafen_vb"},
    {".mgw", "gw"},
    {".rom", "bluemsx"},
    {".mx1", "bluemsx"},
    {".mx2", "bluemsx"},
    {".dsk", "bluemsx"},
    {".cas", "bluemsx"},
    {".col", "bluemsx"},
    {".p8", "fake08"},
};

static const char *non_empty(const char *s) {
    if (!s) return NULL;
    while (*s == ' ' || *s == '\t' || *s == '\n' || *s == '\r') s++;
    return *s ? s : NULL;
}

static bool ascii_ieq(const char *a, const char *b) {
    while (*a && *b) {
        if (tolower((unsigned char)*a) != tolower((unsigned char)*b)) return false;
        a++;
        b++;
    }
    return *a == '\0' && *b == '\0';
}

static bool ends_with_ascii_ieq(const char *s, const char *suffix) {
    size_t slen = strlen(s);
    size_t suflen = strlen(suffix);
    if (slen < suflen) return false;
    return ascii_ieq(s + (slen - suflen), suffix);
}

bool validate_entry_relpath(const char *entry, char *err, size_t err_cap) {
    if (!entry || !entry[0]) {
        snprintf(err, err_cap, "--entry must not be empty");
        return false;
    }
    if (entry[0] == '/') {
        snprintf(err, err_cap, "--entry \"%s\" must be a relative POSIX path", entry);
        return false;
    }
    for (const char *p = entry; *p; p++) {
        unsigned char c = (unsigned char)*p;
        if (c == '\\' || c == ':' || c < 0x20 || c == 0x7f) {
            snprintf(err, err_cap, "--entry \"%s\" contains disallowed characters", entry);
            return false;
        }
    }
    const char *seg = entry;
    while (true) {
        const char *slash = strchr(seg, '/');
        size_t len = slash ? (size_t)(slash - seg) : strlen(seg);
        if (len == 0 || (len == 1 && seg[0] == '.') ||
            (len == 2 && seg[0] == '.' && seg[1] == '.')) {
            snprintf(err, err_cap, "--entry \"%s\" must not contain empty, '.' or '..' segments", entry);
            return false;
        }
        if (!slash) break;
        seg = slash + 1;
    }
    return true;
}

const char *resolve_core_name(const char *core_arg, const char *entry_relpath,
                              char *err, size_t err_cap) {
    if (core_arg && core_arg[0]) {
        for (size_t i = 0; i < sizeof(CORE_TABLE) / sizeof(CORE_TABLE[0]); i++) {
            if (ascii_ieq(core_arg, CORE_TABLE[i].alias)) {
                return CORE_TABLE[i].canonical;
            }
        }
        snprintf(err, err_cap,
                 "unknown --core \"%s\"; expected one of: nestopia, gambatte, mgba, "
                 "bsnes_mercury_performance, beetle_pce_fast, beetle_wswan, genesis_plus_gx, "
                 "picodrive, stella2014, mednafen_ngp, handy, mednafen_vb, gw, bluemsx, fake08",
                 core_arg);
        return NULL;
    }

    if (entry_relpath) {
        /* Handle PICO-8 double extension `.p8.png` before single-dot fallback. */
        if (ends_with_ascii_ieq(entry_relpath, ".p8.png")) {
            return "fake08";
        }
        const char *dot = strrchr(entry_relpath, '.');
        if (dot) {
            if (ascii_ieq(dot, ".cue")) {
                snprintf(err, err_cap,
                         "ambiguous disc extension \".cue\" for \"%s\": specify "
                         "--core genesis_plus_gx (Sega CD), --core beetle_pce_fast (PCE-CD), or --core picodrive",
                         entry_relpath);
                return NULL;
            }
            for (size_t i = 0; i < sizeof(EXT_TABLE) / sizeof(EXT_TABLE[0]); i++) {
                if (ascii_ieq(dot, EXT_TABLE[i].ext)) {
                    return EXT_TABLE[i].canonical;
                }
            }
            if (ascii_ieq(dot, ".zip")) {
                /* Let rag inspect the ROM inside the ZIP archive. */
                return "";
            }
        }
    }

    snprintf(err, err_cap,
             "missing --core (and cannot infer core from entry \"%s\")",
             entry_relpath ? entry_relpath : "");
    return NULL;
}

static const char *default_getenv(const char *key, void *ctx) {
    (void)ctx;
    return getenv(key);
}

EnvConfig load_env_config(EnvLookupFn lookup, void *ctx) {
    if (!lookup) lookup = default_getenv;
    EnvConfig cfg;
    cfg.app_id = non_empty(lookup("GIZLET_APP_ID", ctx));
    cfg.app_dir = non_empty(lookup("GIZLET_APP_DIR", ctx));
    cfg.save_dir = non_empty(lookup("GIZLET_SAVE_DIR", ctx));
    cfg.runtime_1 = non_empty(lookup("GIZLET_RUNTIME_1", ctx));
    cfg.runner_root = non_empty(lookup("GIZLET_RUNNER_ROOT", ctx));
    if (!cfg.runner_root) {
        cfg.runner_root = non_empty(lookup("GIZLET_ROOTFS", ctx));
    }
    cfg.payload_root = non_empty(lookup("GIZLET_PAYLOAD_ROOT", ctx));
    cfg.lang = non_empty(lookup("GIZLET_LANG", ctx));
    cfg.swap_ab = non_empty(lookup("GIZLET_SWAP_AB", ctx));
    cfg.input_config = non_empty(lookup("GIZLET_INPUT_CONFIG", ctx));
    cfg.font_dir = non_empty(lookup("GIZLET_FONT_DIR", ctx));
    return cfg;
}

static const char *strip_prefix(const char *arg, const char *prefix) {
    size_t n = strlen(prefix);
    return strncmp(arg, prefix, n) == 0 ? arg + n : NULL;
}

static int append_pass_arg(RunConfig *run, const char *arg, char *err, size_t err_cap) {
    if (run->pass_count >= MAX_PASS_ARGS) {
        snprintf(err, err_cap, "too many extra arguments after -- (max %d)", MAX_PASS_ARGS);
        return 2;
    }
    run->pass_args[run->pass_count++] = arg;
    return 0;
}

int parse_cli_args(int argc, const char *const *argv, const EnvConfig *env,
                   ParsedCommand *out, char *err, size_t err_cap) {
    memset(out, 0, sizeof(*out));
    out->run.env = *env;
    if (err_cap > 0) err[0] = '\0';

    if (argc < 1) {
        snprintf(err, err_cap, "missing subcommand; expected 'run'");
        return 2;
    }

    if (strcmp(argv[0], "--help") == 0 || strcmp(argv[0], "-h") == 0 || strcmp(argv[0], "help") == 0) {
        out->kind = CMD_HELP;
        return 0;
    }
    if (strcmp(argv[0], "--version") == 0 || strcmp(argv[0], "-V") == 0) {
        out->kind = CMD_VERSION;
        return 0;
    }
    if (strcmp(argv[0], "run") != 0) {
        snprintf(err, err_cap, "unknown subcommand \"%s\"; expected 'run'", argv[0]);
        return 2;
    }

    out->kind = CMD_RUN;
    const char *dir = NULL;
    const char *entry = NULL;
    const char *save = NULL;
    const char *core = NULL;

    int i = 1;
    while (i < argc) {
        const char *arg = argv[i];
        const char *val = NULL;

        if (strcmp(arg, "--") == 0) {
            i++;
            while (i < argc) {
                const char *p = argv[i];
                if ((val = strip_prefix(p, "--core=")) != NULL) {
                    core = val;
                } else if (strcmp(p, "--core") == 0) {
                    if (i + 1 >= argc) {
                        snprintf(err, err_cap, "--core requires a value");
                        return 2;
                    }
                    core = argv[++i];
                } else {
                    if (append_pass_arg(&out->run, p, err, err_cap) != 0) return 2;
                }
                i++;
            }
            break;
        }

        if (strcmp(arg, "--help") == 0 || strcmp(arg, "-h") == 0) {
            out->kind = CMD_HELP;
            return 0;
        }

        if ((val = strip_prefix(arg, "--dir=")) != NULL) {
            dir = val;
        } else if (strcmp(arg, "--dir") == 0) {
            if (i + 1 >= argc) {
                snprintf(err, err_cap, "--dir requires a value");
                return 2;
            }
            dir = argv[++i];
        } else if ((val = strip_prefix(arg, "--entry=")) != NULL) {
            entry = val;
        } else if (strcmp(arg, "--entry") == 0) {
            if (i + 1 >= argc) {
                snprintf(err, err_cap, "--entry requires a value");
                return 2;
            }
            entry = argv[++i];
        } else if ((val = strip_prefix(arg, "--save=")) != NULL) {
            save = val;
        } else if (strcmp(arg, "--save") == 0) {
            if (i + 1 >= argc) {
                snprintf(err, err_cap, "--save requires a value");
                return 2;
            }
            save = argv[++i];
        } else if ((val = strip_prefix(arg, "--core=")) != NULL) {
            core = val;
        } else if (strcmp(arg, "--core") == 0) {
            if (i + 1 >= argc) {
                snprintf(err, err_cap, "--core requires a value");
                return 2;
            }
            core = argv[++i];
        } else {
            snprintf(err, err_cap, "unexpected argument \"%s\"", arg);
            return 2;
        }
        i++;
    }

    if (!non_empty(dir)) {
        dir = env->payload_root ? env->payload_root : env->app_dir;
    }
    if (!non_empty(dir)) {
        snprintf(err, err_cap, "missing --dir (or GIZLET_PAYLOAD_ROOT / GIZLET_APP_DIR)");
        return 2;
    }
    if (!validate_entry_relpath(entry, err, err_cap)) {
        return 2;
    }
    if (!non_empty(save)) {
        save = env->save_dir;
    }
    if (!non_empty(save)) {
        snprintf(err, err_cap, "missing --save (or GIZLET_SAVE_DIR)");
        return 2;
    }

    const char *core_name = resolve_core_name(non_empty(core), entry, err, err_cap);
    if (!core_name) {
        return 2;
    }

    out->run.dir = dir;
    out->run.entry = entry;
    out->run.save = save;
    out->run.core_name = core_name[0] ? core_name : NULL;
    return 0;
}

void print_usage(void) {
    fputs("usage: launch run --dir=<dir> --entry=<relpath> --save=<save_dir> [-- [--core nestopia|gambatte|mgba|bsnes_mercury_performance|beetle_pce_fast|beetle_wswan|genesis_plus_gx|picodrive|stella2014|mednafen_ngp|handy|mednafen_vb|gw|bluemsx|fake08] [rag args...]]\n"
          "       launch --version | --help\n",
          stderr);
}
