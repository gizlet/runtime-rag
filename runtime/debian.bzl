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

def _rag_arm64_bin_impl(ctx):
    bin_path = ctx.getenv("RAG_ARM64_BIN", "")
    _sha = ctx.getenv("RAG_ARM64_SHA256", "")
    if bin_path:
        res = ctx.execute(["cp", bin_path, "rag"])
        if res.return_code != 0:
            fail("Failed copying RAG_ARM64_BIN ({}): {}".format(bin_path, res.stderr))
    else:
        # Placeholder so `bazel build //runtime:raylib //runtime:launcher //runtime:cores`
        # works before `cargo build --target aarch64-unknown-linux-gnu` runs.
        ctx.file("rag", "RAG_ARM64_BIN_NOT_SET\n", executable = False)
    ctx.file("BUILD.bazel", """\
package(default_visibility = ["//visibility:public"])

exports_files(["rag"])
""")

rag_arm64_bin = repository_rule(
    implementation = _rag_arm64_bin_impl,
    environ = ["RAG_ARM64_BIN", "RAG_ARM64_SHA256"],
    local = True,
)

def _rag_deps_impl(module_ctx):
    debian_packages(name = "bookworm", bootstrap = True, lock = Label("//runtime:bookworm_packages.lock.json"))
    debian_packages(name = "forky_build", lock = Label("//runtime:build_packages.lock.json"))
    debian_packages(name = "forky_test", lock = Label("//runtime:test_packages.lock.json"))
    core_sources(name = "core_sources", lock = Label("//:cores/cores.lock.json"))
    rag_arm64_bin(name = "rag_arm64_bin")
    return module_ctx.extension_metadata(reproducible = True)

rag_deps = module_extension(implementation = _rag_deps_impl)
