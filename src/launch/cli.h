#ifndef RAG_LAUNCH_CLI_H
#define RAG_LAUNCH_CLI_H

#include <stdbool.h>
#include <stddef.h>

#define MAX_PASS_ARGS 64

typedef enum {
    CMD_HELP = 0,
    CMD_VERSION,
    CMD_RUN,
} CommandKind;

typedef struct {
    const char *app_id;
    const char *app_dir;
    const char *save_dir;
    const char *runtime_1;
    const char *runner_root;
    const char *payload_root;
    const char *lang;
    const char *swap_ab;
    const char *input_config;
    const char *font_dir;
} EnvConfig;

typedef struct {
    const char *dir;
    const char *entry;
    const char *save;
    const char *core_name; /* canonical: "nestopia", "gambatte", "mgba", or NULL (auto) */
    const char *pass_args[MAX_PASS_ARGS];
    size_t pass_count;
    EnvConfig env;
} RunConfig;

typedef struct {
    CommandKind kind;
    RunConfig run;
} ParsedCommand;

typedef const char *(*EnvLookupFn)(const char *key, void *ctx);

EnvConfig load_env_config(EnvLookupFn lookup, void *ctx);
bool validate_entry_relpath(const char *entry, char *err, size_t err_cap);
const char *resolve_core_name(const char *core_arg, const char *entry_relpath,
                              char *err, size_t err_cap);
int parse_cli_args(int argc, const char *const *argv, const EnvConfig *env,
                   ParsedCommand *out, char *err, size_t err_cap);
void print_usage(void);

#endif
