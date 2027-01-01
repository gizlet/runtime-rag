load("@gizlet_os//devops/bazel/debian:repositories.bzl", "debian_packages")

def _core_sources_impl(ctx):
    lock = json.decode(ctx.read(ctx.attr.lock))
    downloads = []
    files = []
    for group in (lock.get("cores", []), lock.get("bundled_deps", [])):
        for entry in group:
            downloads.append(ctx.download(
                url = entry["urls"],
                output = entry["filename"],
                sha256 = entry["sha256"],
                block = False,
            ))
            files.append(entry["filename"])
    for d in downloads:
        d.wait()
    ctx.file("BUILD.bazel", """\
package(default_visibility = ["//visibility:public"])

filegroup(
    name = "files",
    srcs = {files},
)
""".format(files = repr(files)))

core_sources = repository_rule(
    implementation = _core_sources_impl,
    attrs = {
        "lock": attr.label(mandatory = True, allow_single_file = True),
    },
)

def _cheat_sources_impl(ctx):
    lock = json.decode(ctx.read(ctx.attr.lock))
    ctx.download(
        url = lock["urls"],
        output = lock["filename"],
        sha256 = lock["sha256"],
    )
    ctx.file("BUILD.bazel", """\
package(default_visibility = ["//visibility:public"])

exports_files([{filename}])

alias(
    name = "archive",
    actual = {filename},
)
""".format(filename = repr(lock["filename"])))

cheat_sources = repository_rule(
    implementation = _cheat_sources_impl,
    attrs = {
        "lock": attr.label(mandatory = True, allow_single_file = True),
    },
)

def _rag_arm64_bin_impl(ctx):
    bin_path = ctx.getenv("RAG_ARM64_BIN", "")
    _sha = ctx.getenv("RAG_ARM64_SHA256", "")
    notices_path = ctx.getenv("RAG_ARM64_NOTICES", "")
    _notices_sha = ctx.getenv("RAG_ARM64_NOTICES_SHA256", "")
    if bin_path:
        res = ctx.execute(["cp", bin_path, "rag"])
        if res.return_code != 0:
            fail("Failed copying RAG_ARM64_BIN ({}): {}".format(bin_path, res.stderr))
    else:
        # Placeholder so `bazel build //runtime:raylib //runtime:launcher //runtime:cores`
        # works before `cargo build --target aarch64-unknown-linux-gnu` runs.
        ctx.file("rag", "RAG_ARM64_BIN_NOT_SET\n", executable = False)
    if notices_path:
        res = ctx.execute(["cp", notices_path, "notices.tar"])
        if res.return_code != 0:
            fail("Failed copying RAG_ARM64_NOTICES ({}): {}".format(notices_path, res.stderr))
    else:
        ctx.file("notices.tar", "", executable = False)
    ctx.file("BUILD.bazel", """\
package(default_visibility = ["//visibility:public"])

exports_files(["rag", "notices.tar"])
""")

rag_arm64_bin = repository_rule(
    implementation = _rag_arm64_bin_impl,
    environ = ["RAG_ARM64_BIN", "RAG_ARM64_SHA256", "RAG_ARM64_NOTICES", "RAG_ARM64_NOTICES_SHA256"],
    local = True,
)

def _raylib_src_impl(ctx):
    ctx.download(
        url = [
            "https://codeload.github.com/raysan5/raylib/tar.gz/dbc56a87da87d973a9c5baa4e7438a9d20121d28",
            "https://github.com/raysan5/raylib/archive/dbc56a87da87d973a9c5baa4e7438a9d20121d28.tar.gz",
        ],
        output = "raylib-6.0.tar.gz",
        sha256 = "81b06ce7c19cf3b634b0271c23c361ba6ad8bf45fb8b036abbfeb4260ec1e126",
    )
    ctx.file("BUILD.bazel", """\
package(default_visibility = ["//visibility:public"])

exports_files(["raylib-6.0.tar.gz"])
""")

raylib_src = repository_rule(
    implementation = _raylib_src_impl,
)

def _rag_deps_impl(module_ctx):
    debian_packages(name = "bookworm", bootstrap = True, lock = Label("//runtime:bookworm_packages.lock.json"))
    debian_packages(name = "forky_build", lock = Label("//runtime:build_packages.lock.json"))
    debian_packages(name = "forky_test", lock = Label("//runtime:test_packages.lock.json"))
    core_sources(name = "core_sources", lock = Label("//:cores/cores.lock.json"))
    cheat_sources(name = "cheat_sources", lock = Label("//runtime:cheats.lock.json"))
    raylib_src(name = "raylib_src")
    rag_arm64_bin(name = "rag_arm64_bin")
    return module_ctx.extension_metadata(reproducible = True)

rag_deps = module_extension(implementation = _rag_deps_impl)
