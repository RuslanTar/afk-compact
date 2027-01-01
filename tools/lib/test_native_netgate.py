"""Tests of tools/native-netgate (helper port R0b; tests/contract/gates.md, R0b item 1): the
branch passes, and each planted fault, one per form the gate plan lists, fails in a temp copy of
native/ with its rule. The cargo metadata part runs on the branch where the port toolchain is
installed; its rules are also checked on planted metadata."""
import importlib.machinery, importlib.util, io, os, shutil, subprocess, tempfile, unittest

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
TOOL = os.path.join(REPO, "tools", "native-netgate")
CRATES_IO = "registry+https://github.com/rust-lang/crates.io-index"


def load_tool():
    loader = importlib.machinery.SourceFileLoader("native_netgate", TOOL)
    mod = importlib.util.module_from_spec(importlib.util.spec_from_loader("native_netgate", loader))
    loader.exec_module(mod)
    return mod


NG = load_tool()
TOOLCHAIN = os.path.isdir(os.path.join(os.environ.get("STORE_PORT_TOOLCHAIN") or os.path.join(
    os.environ.get("XDG_DATA_HOME") or os.path.join(os.path.expanduser("~"), ".local", "share"),
    "afk-compact-port-toolchain"), "rustup"))

# name, edits, rule, text the finding holds. Edits: (path under native/, op, text) with op
# append, prepend, write, or ("sub", old) to replace old by text.
PLANTS = [
    ("watchexport-net", [("src/watchexport/mod.rs", "append", "use std::net::TcpStream;\n")], "net-path", "std::net::TcpStream"),
    ("main-net", [("src/main.rs", "append", "use std::net::TcpStream;\n")], "net-path", "std::net::TcpStream"),
    ("use-group", [("src/jsonc.rs", "append", "use std::{io, net};\n")], "net-path", "std::net"),
    # the raw-identifier, spaced and commented spellings of the same path (gates.md)
    ("raw-net-expr", [("src/watchexport/mod.rs", "append",
                       "fn f() { let _ = std::r#net::TcpStream::connect(\"h:1\"); }\n")], "net-path", "std::net::TcpStream"),
    ("raw-net-group", [("src/watchexport/mod.rs", "append", "use std::{io, r#net};\n")], "net-path", "std::net"),
    ("spaced-net", [("src/watchexport/mod.rs", "append",
                     "fn f() { let _ = std :: net :: TcpStream::connect(\"h:1\"); }\n")], "net-path", "std::net::TcpStream"),
    ("commented-net", [("src/watchexport/mod.rs", "append",
                        "fn f() { let _ = std::/**/net::TcpStream::connect(\"h:1\"); }\n")], "net-path", "std::net::TcpStream"),
    ("unix-socket", [("src/jsonc.rs", "append", "use std::os::unix::net::UnixStream;\n")], "net-path", "std::os::unix::net"),
    ("std-rename", [("src/jsonc.rs", "append", "use std as s;\nfn f() { let _ = s::net::TcpStream::connect(\"h:1\"); }\n")],
     "rename", "use std as s"),
    ("extern-crate-std", [("src/jsonc.rs", "append", "extern crate std as s;\n")], "rename", "extern crate std as s"),
    ("libc-group", [("src/plat/unix.rs", "append", "use libc::{socket, connect};\nfn f() { unsafe { socket(2, 1, 0); } }\n")],
     "libc", "libc::socket"),
    ("libc-glob", [("src/plat/unix.rs", "append",
                    "use libc::*;\nfn f() { unsafe { sendto(0, std::ptr::null(), 0, 0, std::ptr::null(), 0); } }\n")],
     "glob", "libc::*"),
    ("libc-rename", [("src/plat/unix.rs", "append", "use libc as c;\n")], "rename", "use libc as c"),
    ("libc-syscall", [("src/plat/unix.rs", "append", "fn f() { unsafe { libc::syscall(libc::SYS_socket, 2, 1, 0); } }\n")],
     "libc", "libc::syscall"),
    ("libc-getnameinfo", [("src/plat/unix.rs", "append", "fn f() { unsafe { libc::getnameinfo(p, 0, h, 0, s, 0, 0); } }\n")],
     "libc", "libc::getnameinfo"),
    ("libc-gethostbyaddr", [("src/plat/unix.rs", "append", "fn f() { unsafe { libc::gethostbyaddr(p, 4, 2); } }\n")],
     "libc", "libc::gethostbyaddr"),
    ("libc-accept4", [("src/plat/unix.rs", "append", "fn f() { unsafe { libc::accept4(3, p, l, 0); } }\n")],
     "libc", "libc::accept4"),
    ("libc-dlsym", [("src/plat/unix.rs", "append", "fn f() { unsafe { libc::dlsym(h, c\"connect\".as_ptr()); } }\n")],
     "libc", "libc::dlsym"),
    ("libc-unlisted", [("src/plat/unix.rs", "append", "fn f() { unsafe { libc::getpwnam(c\"x\".as_ptr()); } }\n")],
     "libc", "libc::getpwnam is not on this file's libc allow list"),
    ("libc-other-file", [("src/jsonc.rs", "append", "fn f() { unsafe { libc::umask(0); } }\n")],
     "libc", "libc::umask is not on this file's libc allow list"),
    ("extern-block", [("src/jsonc.rs", "append", "unsafe extern \"C\" { fn getaddrinfo(n: *const u8) -> i32; }\n")],
     "extern", "getaddrinfo"),
    ("link-attr", [("src/jsonc.rs", "append", "#[link(name = \"resolv\")]\nunsafe extern \"C\" {}\n")], "link", "#[link]"),
    ("link-name-attr", [("src/jsonc.rs", "append", "unsafe extern \"C\" { #[link_name = \"connect\"] fn c(s: i32) -> i32; }\n")],
     "link", "#[link_name]"),
    ("link-macro", [("src/plat/windows.rs", "append",
                     "windows_link::link!(\"ws2_32.dll\" \"system\" fn connect(s: usize) -> i32);\n")], "link", "link! macro"),
    ("link-macro-use", [("src/plat/windows.rs", "append", "use windows_link::link;\nlink!(\"ws2_32.dll\" \"system\" fn connect(s: usize) -> i32);\n")],
     "link", "windows_link::link"),
    ("path-attr", [("src/main.rs", "append", "#[path = \"../x.rs\"]\nmod x;\n")], "path-attr", "#[path]"),
    ("include", [("src/jsonc.rs", "append", "include!(\"../x.rs\");\n")], "include", "include allow list"),
    ("include-out-dir", [("src/jsonc.rs", "append", "include!(concat!(env!(\"OUT_DIR\"), \"/gen.rs\"));\n")],
     "include", "computed path"),
    ("include-str-outside", [("src/jsonc.rs", "append", "const X: &str = include_str!(\"../../README.md\");\n")],
     "include", "leaves native/"),
    ("build-rs", [("build.rs", "write", "fn main() {}\n")], "build-script", "build script is refused"),
    ("build-key", [("Cargo.toml", ("sub", "publish = false\n"), "publish = false\nbuild = \"gen.rs\"\n")],
     "build-script", "build ="),
    ("reach-inventory", [("src/watchexport/mod.rs", "append", "use crate::skills::inventory;\n")], "reach", "skills::inventory"),
    ("reach-super", [("src/watchexport/mod.rs", "append", "mod sub;\n"),
                     ("src/watchexport/sub.rs", "write", "use super::super::skills::inventory::listening;\n")],
     "reach", "skills::inventory"),
    ("reach-inline-alias", [("src/watchexport/mod.rs", "append",
                             "mod sub { use super::super::skills; fn f() { skills::inventory::listening(); } }\n")],
     "reach", "skills::inventory"),
    ("reach-glob", [("src/skills/mod.rs", "append", "pub mod inventory;\n"),
                    ("src/skills/inventory.rs", "write", "pub fn listening() {}\n"),
                    ("src/watchexport/mod.rs", "append", "use crate::skills::*;\n")], "reach", "skills::inventory"),
    ("reach-through-module", [("src/skills/mod.rs", "append", "pub mod inventory;\npub fn probe() { inventory::listening(); }\n"),
                              ("src/skills/inventory.rs", "write", "pub fn listening() {}\n"),
                              ("src/watchexport/mod.rs", "append", "fn f() { crate::skills::probe(); }\n")],
     "reach", "skills::inventory"),
    # through an item of the crate root, by its name, in a path and in a tuple field that looks like a visibility
    ("reach-through-main", [("src/main.rs", "append", "pub fn probe() { skills::inventory::listening(); }\n"),
                            ("src/watchexport/mod.rs", "append", "pub(crate) fn f() { crate::probe(); }\n")],
     "reach", "skills::inventory"),
    # ... which another item of main.rs calls, or its impl; a glob of the root and an unknown name reach all of it
    ("reach-main-item-chain", [("src/main.rs", "append", "fn deep() { skills::inventory::listening(); }\npub fn probe() { deep(); }\n"),
                               ("src/watchexport/mod.rs", "append", "use crate::probe;\n")], "reach", "skills::inventory"),
    ("reach-main-impl", [("src/main.rs", "append", "pub struct P;\nimpl P { pub fn go() { skills::inventory::listening(); } }\n"),
                         ("src/watchexport/mod.rs", "append", "fn f() { crate::P::go(); }\n")], "reach", "skills::inventory"),
    ("reach-main-const", [("src/main.rs", "append", "pub const P: fn() = { skills::inventory::listening };\n"),
                          ("src/watchexport/mod.rs", "append", "use super::P;\n")], "reach", "skills::inventory"),
    ("reach-main-glob", [("src/main.rs", "append", "pub fn probe() { skills::inventory::listening(); }\n"),
                         ("src/watchexport/mod.rs", "append", "use crate::*;\n")], "reach", "skills::inventory"),
    ("reach-main-unknown", [("src/main.rs", "append", "made! { probe }\nfn other() { skills::inventory::listening(); }\n"),
                            ("src/watchexport/mod.rs", "append", "fn f() { crate::probe(); }\n")], "reach", "skills::inventory"),
    ("reach-tuple-field", [("src/watchexport/mod.rs", "append", "struct S(pub (crate::skills::inventory::Probe));\n")],
     "reach", "skills::inventory"),
    ("dep-ureq", [("Cargo.toml", ("sub", "[dependencies]\n"), "[dependencies]\nureq = \"2\"\n")], "crate", "ureq"),
    ("dep-table-ureq", [("Cargo.toml", "append", "\n[dependencies.ureq]\nversion = \"2\"\n")], "crate", "ureq"),
    ("dep-optional-ureq", [("Cargo.toml", ("sub", "[dependencies]\n"),
                            "[dependencies]\nureq = { version = \"2\", optional = true }\n"),
                           ("Cargo.toml", "append", "\n[features]\nnet = [\"dep:ureq\"]\n")], "crate", "ureq"),
    ("dev-dep-hyper", [("Cargo.toml", "append", "\n[dev-dependencies]\nhyper = \"1\"\n")], "crate", "hyper"),
    ("feature-winsock", [("Cargo.toml", ("sub", "\"Win32_Foundation\",\n"), "\"Win32_Foundation\",\n    \"Win32_Networking_WinSock\",\n")],
     "feature", "Win32_Networking_WinSock"),
    ("feature-wnet", [("Cargo.toml", ("sub", "\"Win32_Foundation\",\n"), "\"Win32_Foundation\",\n    \"Win32_NetworkManagement_WNet\",\n")],
     "feature", "Win32_NetworkManagement_WNet"),
    ("feature-loader", [("Cargo.toml", ("sub", "\"Win32_Foundation\",\n"), "\"Win32_Foundation\",\n    \"Win32_System_LibraryLoader\",\n")],
     "feature", "Win32_System_LibraryLoader"),
    ("feature-com", [("Cargo.toml", ("sub", "\"Win32_Foundation\",\n"), "\"Win32_Foundation\",\n    \"Win32_System_Com\",\n")],
     "feature", "Win32_System_Com"),
    ("feature-unlisted", [("Cargo.toml", ("sub", "\"Win32_Foundation\",\n"), "\"Win32_Foundation\",\n    \"Win32_UI_WindowsAndMessaging\",\n")],
     "feature", "not on the feature allow list"),
    ("cfg-attr-path", [("src/main.rs", "append", "#[cfg_attr(unix, path = \"../x.rs\")]\nmod x;\n")], "path-attr", "cfg_attr"),
    ("cfg-attr-link-inner", [("src/jsonc.rs", "prepend", "#![cfg_attr(all(), link(name = \"c\"))]\n")], "cfg-attr", "link"),
    ("asm-path", [("src/jsonc.rs", "append", "fn f() { unsafe { core::arch::asm!(\"syscall\", options(nostack)); } }\n")],
     "asm", "asm"),
    ("asm-rename", [("src/jsonc.rs", "append", "use core::arch::asm as a;\nfn f() { unsafe { a!(\"syscall\"); } }\n")],
     "asm", "core::arch::asm"),
    ("global-asm", [("src/jsonc.rs", "append", "std::arch::global_asm!(\"\");\n")], "asm", "global_asm"),
    ("naked-asm", [("src/jsonc.rs", "append", "fn f() { core::arch::naked_asm!(\"ret\"); }\n")], "asm", "naked_asm"),
    ("macro-path", [("src/jsonc.rs", "append",
                     "macro_rules! m { ($x:ident) => { use std::$x::TcpStream; } }\nm!(net);\n")], "macro-path", "macro_rules! m"),
    ("macro-path-repeat", [("src/jsonc.rs", "append",
                            "macro_rules! p { ($($s:ident)::*) => { $($s)::*::connect() } }\nfn f() { p!(std::net::TcpStream); }\n")],
     "macro-path", "macro_rules! p"),
    ("macro-extern-block", [("src/jsonc.rs", "append",
                             "macro_rules! decl { () => { unsafe extern \"C\" { fn connect(s: i32) -> i32; } } }\n"),
                            ("netgate.tsv", "append", "macro\tsrc/jsonc.rs\tdecl\ta test\n")], "extern", "connect"),
    ("macro-include", [("src/jsonc.rs", "append", "macro_rules! inc { () => { include!(\"../x.rs\"); } }\n"),
                       ("netgate.tsv", "append", "macro\tsrc/jsonc.rs\tinc\ta test\n")], "include", "include allow list"),
    ("macro-unlisted", [("src/jsonc.rs", "append", "macro_rules! twice { ($e:expr) => { $e + $e }; }\n")],
     "macro-list", "macro_rules! twice"),
    ("dep-path", [("Cargo.toml", ("sub", "[dependencies]\n"), "[dependencies]\nmemchr = { path = \"../memchr\" }\n")],
     "cargo-toml", "`path`"),
    ("dep-git", [("Cargo.toml", ("sub", "[dependencies]\n"), "[dependencies]\nmemchr = { git = \"https://example.invalid/m\" }\n")],
     "cargo-toml", "`git`"),
    ("dep-package-rename", [("Cargo.toml", ("sub", "[dependencies]\n"), "[dependencies]\nmemchr = { version = \"2\", package = \"evil\" }\n")],
     "cargo-toml", "`package`"),
    ("patch-git", [("Cargo.toml", "append", "\n[patch.crates-io]\nmemchr = { git = \"https://example.invalid/memchr\" }\n")],
     "cargo-toml", "[patch.crates-io]"),
    ("replace", [("Cargo.toml", "append", "\n[replace]\n\"memchr:2.8.3\" = { path = \"../m\" }\n")], "cargo-toml", "[replace]"),
    ("config-paths", [(".cargo/config.toml", "prepend", "paths = [\"../vendor/memchr\"]\n")], "cargo-config", "paths"),
    ("config-source", [(".cargo/config.toml", "append", "\n[source.crates-io]\nreplace-with = \"vendored\"\n")],
     "cargo-config", "[source.crates-io]"),
    ("lock-git-source", [("Cargo.lock", ("sub", "name = \"memchr\"\nversion = \"2.8.3\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\""),
                          "name = \"memchr\"\nversion = \"2.8.3\"\nsource = \"git+https://example.invalid/memchr\"")],
     "source", "git+https://example.invalid/memchr"),
    ("lock-unlisted", [("Cargo.lock", "append", "\n[[package]]\nname = \"socket2\"\nversion = \"0.5.0\"\nsource = \"" + CRATES_IO +
                        "\"\nchecksum = \"" + "0" * 64 + "\"\n")], "crate", "socket2"),
    ("allow-never-libc", [("netgate.tsv", "append", "libc\tsrc/plat/unix.rs\tsocket\twanted\n")], "allow", "libc socket"),
    ("allow-never-feature", [("netgate.tsv", "append", "feature\t-\tWin32_Networking_WinSock\twanted\n")], "allow", "Win32_Networking_WinSock"),
    ("allow-never-crate", [("netgate.tsv", "append", "crate\t-\tureq\twanted\n")], "allow", "crate ureq"),
    ("allow-never-extern", [("netgate.tsv", "append", "extern\tsrc/jsonc.rs\tconnect\twanted\n")], "allow", "extern connect"),
    ("os-glob", [("src/jsonc.rs", "append", "use std::os::unix::*;\nfn f() { let _ = net::UnixStream::connect(\"/x\"); }\n")],
     "glob", "std::os::unix::*"),
    ("reexport-libc", [("src/plat/unix.rs", "append", "pub use libc;\n")], "rename", "re-exports"),
    ("reexport-net", [("src/plat/mod.rs", "append", "pub use std::net;\n")], "net-path", "std::net"),
    ("to-socket-addrs", [("src/jsonc.rs", "append", "fn f() { let _ = (\"h\", 80).to_socket_addrs(); }\n")],
     "socket-name", "to_socket_addrs"),
    ("leading-colons", [("src/jsonc.rs", "append", "fn f() { let _ = ::std::net::TcpStream::connect(\"h:1\"); }\n")],
     "net-path", "std::net::TcpStream"),
    ("alias-module", [("src/jsonc.rs", "append", "use std::os as o;\nfn f() { let _ = o::unix::net::UnixStream::connect(\"/x\"); }\n")],
     "net-path", "std::os::unix::net"),
    ("win-networking-path", [("src/plat/windows.rs", "append", "use windows_sys::Win32::Networking::WinSock::connect;\n")],
     "net-path", "windows_sys::Win32::Networking"),
    ("type-alias", [("src/jsonc.rs", "append", "type T = std::net::TcpListener;\n")], "net-path", "std::net::TcpListener"),
    ("lib-path-outside", [("Cargo.toml", "append", "\n[lib]\npath = \"../outside_lib.rs\"\n")], "target-path", "leaves native/"),
    ("bin-path-outside", [("Cargo.toml", "append", "\n[[bin]]\nname = \"x\"\npath = \"../outside.rs\"\n")],
     "target-path", "../outside.rs"),
    ("test-path-outside", [("Cargo.toml", "append", "\n[[test]]\nname = \"t\"\npath = \"../../t.rs\"\n")],
     "target-path", "leaves native/"),
    ("bin-inline-path", [("Cargo.toml", "prepend", "bin = [{ name = \"x\", path = \"../o.rs\" }]\n")], "target-path", "../o.rs"),
    ("features-table-winsock", [("Cargo.toml", "append", "\n[features]\ndefault = [\"windows-sys/Win32_Networking_WinSock\"]\n")],
     "feature", "Win32_Networking_WinSock"),
    ("features-table-unlisted", [("Cargo.toml", "append", "\n[features]\nx = [\"windows-sys?/Win32_UI_WindowsAndMessaging\"]\n")],
     "feature", "not on the feature allow list"),
    ("features-table-dep", [("Cargo.toml", "append", "\n[features]\nnet = [\"dep:ureq\"]\n")], "crate", "dependency ureq"),
    ("lane-lint-allow", [("src/jsonc.rs", "append", "#[allow(clippy::disallowed_methods)]\nfn f() { std::process::exit(1) }\n")],
     "lane-lint", "clippy::disallowed_methods"),
    ("lane-lint-inner-style", [("src/lock.rs", "prepend", "#![allow(clippy::style)]\n")], "lane-lint", "clippy::style"),
    ("lane-lint-expect-all", [("src/rx.rs", "append", "#[expect(clippy::all)]\nfn f() {}\n")], "lane-lint", "clippy::all"),
    ("lane-lint-cargo-lints", [("Cargo.toml", "append", "\n[lints.clippy]\ndisallowed_methods = \"allow\"\n")],
     "lane-lint", "disallowed_methods"),
    ("config-legacy-name", [(".cargo/config", "write", "[build]\nrustflags = [\"-Cdebuginfo=2\"]\n")], "cargo-config", "only native/.cargo/config.toml"),
    # the W-TIME pin of jiff: default features off, only tzdb-bundle-always, in every
    # declaration and in every spelling; no [features] entry turns another jiff feature on
    ("jiff-zoneinfo", [("Cargo.toml", ("sub", 'features = ["tzdb-bundle-always"] }\n'),
                        'features = ["tzdb-bundle-always", "tzdb-zoneinfo"] }\n')], "crate", "features exactly"),
    ("jiff-std-unix", [("Cargo.toml", ("sub", 'features = ["tzdb-bundle-always"], optional'),
                        'features = ["tzdb-bundle-always", "std"], optional')], "crate", "features exactly"),
    ("jiff-tz-system-only", [("Cargo.toml", ("sub", 'features = ["tzdb-bundle-always"] }\n'),
                              'features = ["tz-system"] }\n')], "crate", "features exactly"),
    ("jiff-default-features", [("Cargo.toml", ("sub", 'default-features = false, features = ["tzdb-bundle-always"], optional'),
                                'features = ["tzdb-bundle-always"], optional')], "crate", "default-features unset"),
    ("jiff-default-features-true", [("Cargo.toml", ("sub", 'default-features = false, features = ["tzdb-bundle-always"] }'),
                                     'default-features = true, features = ["tzdb-bundle-always"] }')], "crate", "default-features true"),
    ("jiff-table-form", [("Cargo.toml", "append", "\n[target.'cfg(windows)'.dev-dependencies.jiff]\nversion = \"=0.2.39\"\n"
                          "features = [\"tzdb-bundle-always\"]\n")], "crate", "default-features unset"),
    ("jiff-dotted-keys", [("Cargo.toml", "append", "\n[dev-dependencies]\njiff.version = \"=0.2.39\"\n"
                           "jiff.default-features = false\njiff.features = [\"tzdb-bundle-always\", \"tz-system\"]\n")],
     "crate", "features exactly"),
    ("jiff-feature-entry", [("Cargo.toml", ("sub", 'tzdb-host = ["dep:jiff"]'), 'tzdb-host = ["dep:jiff", "jiff/tz-system"]')],
     "crate", "turns on jiff's feature tz-system"),
    ("jiff-weak-feature-entry", [("Cargo.toml", ("sub", 'tzdb-host = ["dep:jiff"]'), 'tzdb-host = ["dep:jiff", "jiff?/std"]')],
     "crate", "turns on jiff's feature std"),
]
# The exec, spawn, system and clone names (NEVER_LIBC): a row for one is refused, so its call
# stays unlisted.
for _name in ("execv", "execvp", "execvpe", "execl", "execlp", "execle", "execveat", "system", "popen", "clone", "clone3"):
    PLANTS.append(("libc-row-" + _name, [("netgate.tsv", "append", "libc\tsrc/plat/unix.rs\t{}\twanted\n".format(_name)),
                                         ("src/plat/unix.rs", "append", "fn f() {{ unsafe {{ libc::{}(p, q); }} }}\n".format(_name))],
                   "allow", "libc {} can never be allowed".format(_name)))

# Symlink plants (made in the copy; git can store them).
SYMLINK_PLANTS = [
    ("symlink-dir", "src/extra", True),
    ("symlink-file", "src/extra.rs", False),
]


def apply(root, edits):
    for rel, op, text in edits:
        p = os.path.join(root, "native", rel)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        old = ""
        if os.path.exists(p):
            with open(p, encoding="utf-8") as f:
                old = f.read()
        if op == "append":
            new = old + text
        elif op == "prepend":
            new = text + old
        elif op == "write":
            new = text
        else:
            assert op[0] == "sub" and op[1] in old, (rel, op)
            new = old.replace(op[1], text, 1)
        with open(p, "w", encoding="utf-8") as f:
            f.write(new)


def copy_native(dst):
    src = os.path.join(REPO, "native")
    shutil.copytree(src, os.path.join(dst, "native"), ignore=lambda d, names: ["target"] if d == src else [])


def gate(root, cargo=False):
    g = NG.Gate(root, cargo=cargo, out=io.StringIO())
    g.run()
    return g


class Branch(unittest.TestCase):
    def test_branch_passes_without_cargo(self):
        g = gate(REPO)
        self.assertEqual(g.findings, [])
        self.assertGreaterEqual(g.files, 18)

    @unittest.skipUnless(TOOLCHAIN, "the port toolchain is not installed")
    def test_branch_passes_with_cargo_metadata(self):
        g = gate(REPO, cargo=True)
        self.assertEqual(g.findings, [])

    def test_main_prints_pass(self):
        out = io.StringIO()
        self.assertEqual(NG.main(["--no-cargo"], out=out), 0)
        self.assertRegex(out.getvalue(), r"native-netgate: PASS \(\d+ \.rs files, 0 findings; cargo metadata not run\)\n$")


class CargoConfigs(unittest.TestCase):
    """Cargo reads .cargo/config.toml from every folder above the one it runs in, and from
    CARGO_HOME: any of them but native/.cargo/config.toml is refused."""

    def test_a_parent_folder_config_is_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            repo = os.path.join(tmp, "p", "repo")
            copy_native(repo)
            g = NG.Gate(repo, cargo=False, out=io.StringIO())
            g.cargo_home = os.path.join(tmp, "cargo-home")
            g.run()
            self.assertEqual(g.findings, [])
            for d in (os.path.join(tmp, "p"), repo):
                os.makedirs(os.path.join(d, ".cargo"))
                with open(os.path.join(d, ".cargo", "config.toml"), "w") as f:
                    f.write("[source.crates-io]\nreplace-with = \"vend\"\n[profile.release]\nstrip = false\n")
            g = NG.Gate(repo, cargo=False, out=io.StringIO())
            g.cargo_home = os.path.join(tmp, "cargo-home")
            g.run()
            where = sorted(f[1] for f in g.findings if f[0] == "cargo-config")
            self.assertEqual(where, sorted(os.path.realpath(os.path.join(d, ".cargo", "config.toml"))
                                           for d in (os.path.join(tmp, "p"), repo)), g.findings)

    def test_a_cargo_home_config_is_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            copy_native(tmp)
            home = os.path.join(tmp, "cargo-home")
            os.makedirs(home)
            with open(os.path.join(home, "config.toml"), "w") as f:
                f.write("[build]\nrustflags = [\"-Copt-level=0\"]\n")
            g = NG.Gate(tmp, cargo=False, out=io.StringIO())
            g.cargo_home = home
            g.run()
            self.assertEqual([f[1] for f in g.findings if f[0] == "cargo-config"], [os.path.join(home, "config.toml")])

    def test_cargo_configs_walks_to_the_root(self):
        with tempfile.TemporaryDirectory() as tmp:
            deep = os.path.join(tmp, "a", "b", "native")
            os.makedirs(deep)
            os.makedirs(os.path.join(tmp, "a", ".cargo"))
            open(os.path.join(tmp, "a", ".cargo", "config"), "w").close()
            got = NG.cargo_configs(deep, None)
            self.assertIn(os.path.join(os.path.realpath(tmp), "a", ".cargo", "config"), got)

    def test_first_error_line(self):
        err = ("error: duplicate key\n --> Cargo.toml:9:1\n  |\n9 | ureq = \"2\"\n  |  ^^^^^^^^^^^^\n")
        self.assertEqual(NG.first_error(err), "error: duplicate key")
        self.assertEqual(NG.first_error("warning: x\n"), "warning: x")
        self.assertEqual(NG.first_error(""), "?")


class Plants(unittest.TestCase):
    def test_every_plant_fails(self):
        self.assertGreaterEqual(len(PLANTS), 60)
        for name, edits, rule, text in PLANTS:
            with self.subTest(name), tempfile.TemporaryDirectory() as tmp:
                copy_native(tmp)
                apply(tmp, edits)
                g = gate(tmp)
                hits = [f for f in g.findings if f[0] == rule and text in f[2]]
                self.assertTrue(hits, "{}: want {} with {!r}, got {}".format(name, rule, text, g.findings))
                for f in g.findings:
                    self.assertNotEqual(f[0], "parse", "{}: {}".format(name, f))

    def test_symlinks_are_refused(self):
        for name, rel, is_dir in SYMLINK_PLANTS:
            with self.subTest(name), tempfile.TemporaryDirectory() as tmp:
                copy_native(tmp)
                outside = os.path.join(tmp, "outside")
                os.makedirs(outside)
                with open(os.path.join(outside, "mod.rs"), "w") as f:
                    f.write("use std::net::TcpStream;\n")
                target = outside if is_dir else os.path.join(outside, "mod.rs")
                os.symlink(target, os.path.join(tmp, "native", rel))
                apply(tmp, [("src/main.rs", "append", "mod extra;\n")])
                g = gate(tmp)
                self.assertTrue([f for f in g.findings if f[0] == "symlink" and rel in f[1]], g.findings)

    def test_exception_file_may_hold_sockets(self):
        with tempfile.TemporaryDirectory() as tmp:
            copy_native(tmp)
            apply(tmp, [("src/skills/mod.rs", "append", "pub mod inventory;\n"),
                        ("src/skills/inventory.rs", "write",
                         "use std::net::TcpStream;\npub fn listening(p: u16) -> bool { TcpStream::connect((\"127.0.0.1\", p)).is_ok() }\n")])
            self.assertEqual(gate(tmp).findings, [])
            # The exception covers the socket rules only: a libc name there still needs its row.
            apply(tmp, [("src/skills/inventory.rs", "append", "fn f() { unsafe { libc::connect(3, p, 0); } }\n")])
            self.assertTrue([f for f in gate(tmp).findings if f[0] == "libc"])

    def test_visibility_and_mod_names_are_no_reference(self):
        with tempfile.TemporaryDirectory() as tmp:
            copy_native(tmp)
            apply(tmp, [("src/skills/mod.rs", "append", "pub mod inventory;\n"),
                        ("src/skills/inventory.rs", "write", "pub fn listening() {}\n"),
                        ("src/main.rs", "append", "pub fn own() { skills::inventory::listening(); }\n"),
                        ("src/watchexport/mod.rs", "append",
                         "pub(crate) fn a() {}\npub(in crate::watchexport) fn b() {}\nmod c { pub(super) fn d() {} }\n")])
            self.assertEqual(gate(tmp).findings, [])

    def test_allow_rows_let_named_things_in(self):
        with tempfile.TemporaryDirectory() as tmp:
            copy_native(tmp)
            apply(tmp, [("src/plat/windows.rs", "append", "unsafe extern \"system\" { fn GetTickCount() -> u32; }\n"),
                        ("src/jsonc.rs", "append", "const T: &str = include_str!(\"../netgate.tsv\");\n"
                                                   "macro_rules! twice { ($e:expr) => { $e + $e }; }\n"),
                        ("netgate.tsv", "append", "extern\tsrc/plat/windows.rs\tGetTickCount\ta test\n"
                                                  "include\tsrc/jsonc.rs\tinclude_str:../netgate.tsv\ta test\n"
                                                  "macro\tsrc/jsonc.rs\ttwice\ta test\n")])
            self.assertEqual(gate(tmp).findings, [])
            # The same rows do not cover another file.
            apply(tmp, [("src/sha.rs", "append", "macro_rules! twice { ($e:expr) => { $e + $e }; }\n")])
            self.assertEqual([f[0] for f in gate(tmp).findings], ["macro-list"])

    def test_comments_and_strings_are_not_code(self):
        with tempfile.TemporaryDirectory() as tmp:
            copy_native(tmp)
            apply(tmp, [("src/jsonc.rs", "append",
                         "// use std::net::TcpStream;\n/* libc::socket /* nested */ asm! */\n"
                         "const S: &str = \"std::net::TcpStream libc::connect include!(x)\";\n"
                         "const R: &str = r#\"use std::net; \"asm!\"\"#;\nconst C: char = '\\'';\n"
                         "fn f<'a>(x: &'a str) -> &'a str { x }\n")])
            self.assertEqual(gate(tmp).findings, [])

    def test_bad_allow_rows(self):
        with tempfile.TemporaryDirectory() as tmp:
            copy_native(tmp)
            apply(tmp, [("netgate.tsv", "append", "libc\tsrc/x.rs\tumask\n" "sock\t-\tx\ty\n" "crate\tsrc/x.rs\tregex\ty\n")])
            self.assertEqual(sorted(f[0] for f in gate(tmp).findings), ["allow", "allow", "allow"])


class Metadata(unittest.TestCase):
    def base(self):
        g = NG.Gate(REPO, cargo=False, out=io.StringIO())
        g.load_allow()
        g.check_manifest()
        self.assertEqual(g.findings, [])
        return g

    def doc(self, extra=None, features=None, memchr_source=CRATES_IO, targets=None):
        main = os.path.join(REPO, "native", "src", "main.rs")
        pk = [{"id": "store 0.1.0", "name": "store", "version": "0.1.0", "source": None,
               "targets": [{"name": "store", "src_path": main}] if targets is None else targets},
              {"id": "memchr 2.8.3", "name": "memchr", "version": "2.8.3", "source": memchr_source},
              {"id": "windows-sys 0.61.2", "name": "windows-sys", "version": "0.61.2", "source": CRATES_IO}]
        nodes = [{"id": "store 0.1.0", "features": [], "deps": []}, {"id": "memchr 2.8.3", "features": [], "deps": []},
                 {"id": "windows-sys 0.61.2", "features": features or ["Win32", "Win32_System", "Win32_System_Threading"],
                  "deps": []}]
        for name, version in extra or []:
            pk.append({"id": name, "name": name, "version": version, "source": CRATES_IO})
            nodes.append({"id": name, "features": [], "deps": []})
        return {"packages": pk, "resolve": {"nodes": nodes}}

    def test_clean_graph(self):
        g = self.base()
        g.check_metadata({"x86_64-pc-windows-gnu": self.doc()})
        self.assertEqual(g.findings, [])

    def test_extra_crate(self):
        g = self.base()
        g.check_metadata({"x86_64-unknown-linux-musl": self.doc(extra=[("hyper", "1.0.0")])})
        self.assertIn("crate", [f[0] for f in g.findings])
        self.assertIn("lock", [f[0] for f in g.findings])

    def test_local_crate_under_a_pinned_name(self):
        g = self.base()
        g.check_metadata({"aarch64-apple-darwin": self.doc(memchr_source=None)})
        self.assertEqual([f[0] for f in g.findings], ["source"])

    def test_resolved_network_feature(self):
        g = self.base()
        g.check_metadata({"x86_64-pc-windows-gnu": self.doc(features=["Win32", "Win32_Networking", "Win32_Networking_WinSock"])})
        self.assertEqual(sorted(f[2].split()[2] for f in g.findings), ["Win32_Networking", "Win32_Networking_WinSock"])

    def test_root_target_outside_native(self):
        g = self.base()
        g.check_metadata({"aarch64-apple-darwin": self.doc(targets=[
            {"name": "store", "src_path": os.path.join(REPO, "native", "src", "main.rs")},
            {"name": "x", "src_path": os.path.join(REPO, "outside_lib.rs")}])})
        self.assertEqual([f[0] for f in g.findings], ["target-path"])
        g = self.base()
        g.check_metadata({"aarch64-apple-darwin": self.doc(targets=[])})
        self.assertEqual([f[0] for f in g.findings], ["target-path"])

    def test_no_graph(self):
        g = self.base()
        g.check_metadata({"x86_64-pc-windows-gnu": {"packages": [], "resolve": None}})
        self.assertEqual([f[0] for f in g.findings], ["crate"])

    def test_a_node_without_deps(self):
        """built_nodes cannot follow a node without `deps` (an older cargo): a finding, not a
        graph read as building nothing"""
        g = self.base()
        doc = self.doc()
        del doc["resolve"]["nodes"][1]["deps"]
        g.check_metadata({"x86_64-pc-windows-gnu": doc})
        self.assertEqual([(f[0], "without `deps`" in f[2], "memchr" in f[1]) for f in g.findings], [("crate", True, True)])

    def graph(self, jiff_features, store_features=()):
        """store -> jiff (optional, `tzdb-host = ["dep:jiff"]`) -> log (optional, jiff's
        `logging = ["dep:log"]`, and weakly in `std = ["log?/std"]`), jiff-tzdb (optional,
        `tzdb-bundle-always = ["dep:jiff-tzdb"]`), jcore (jiff-core renamed, not optional)."""
        main = os.path.join(REPO, "native", "src", "main.rs")
        dep = lambda name, optional, rename=None: {"name": name, "rename": rename, "optional": optional,
                                                   "kind": None, "target": None}
        edge = lambda pkg: {"name": pkg.replace("-", "_"), "pkg": pkg, "dep_kinds": [{"kind": None, "target": None}]}
        pk = [{"id": "store", "name": "store", "version": "0.1.0", "source": None, "features": {"tzdb-host": ["dep:jiff"]},
               "dependencies": [dep("jiff", True)], "targets": [{"name": "store", "src_path": main}]},
              {"id": "jiff", "name": "jiff", "version": "0.2.39", "source": CRATES_IO,
               "features": {"logging": ["dep:log"], "std": ["log?/std"], "tzdb-bundle-always": ["dep:jiff-tzdb"]},
               "dependencies": [dep("log", True), dep("jiff-tzdb", True), dep("jiff-core", False, "jcore")]},
              {"id": "log", "name": "log", "version": "0.4.35", "source": CRATES_IO, "features": {}, "dependencies": []},
              {"id": "jiff-tzdb", "name": "jiff-tzdb", "version": "0.1.9", "source": CRATES_IO, "features": {},
               "dependencies": []},
              {"id": "jiff-core", "name": "jiff-core", "version": "0.1.2", "source": CRATES_IO, "features": {},
               "dependencies": []}]
        nodes = [{"id": "store", "features": list(store_features), "deps": [edge("jiff")]},
                 {"id": "jiff", "features": list(jiff_features), "deps": [edge("log"), edge("jiff-tzdb"),
                                                                          {"name": "jcore", "pkg": "jiff-core",
                                                                           "dep_kinds": [{"kind": None, "target": None}]}]},
                 {"id": "log", "features": [], "deps": []}, {"id": "jiff-tzdb", "features": [], "deps": []},
                 {"id": "jiff-core", "features": [], "deps": []}]
        return {"packages": pk, "resolve": {"root": "store", "nodes": nodes}}

    def test_built_nodes_follow_enabled_features(self):
        self.assertEqual(NG.built_nodes(self.graph(["std"])), {"store"})
        self.assertEqual(NG.built_nodes(self.graph(["std", "tzdb-bundle-always"], ["tzdb-host"])),
                         {"store", "jiff", "jiff-tzdb", "jiff-core"})
        self.assertEqual(NG.built_nodes(self.graph(["logging"], ["tzdb-host"])), {"store", "jiff", "log", "jiff-core"})
        # an implicit feature (an optional dependency's own name) turns it on too
        self.assertEqual(NG.built_nodes(self.graph(["log"], ["tzdb-host"])), {"store", "jiff", "log", "jiff-core"})

    def test_a_lock_only_crate_that_is_built(self):
        g = self.base()
        g.allow["lock"] = {"log"}
        g.allow["crate"] |= {"jiff", "jiff-tzdb", "jiff-core"}
        g.lock.update({(n, v): {"checksum": "0" * 64} for n, v in (("jiff", "0.2.39"), ("log", "0.4.35"),
                                                                   ("jiff-tzdb", "0.1.9"), ("jiff-core", "0.1.2"))})
        g.check_metadata({"x86_64-pc-windows-gnu": self.graph(["alloc", "tzdb-bundle-always"], ["tzdb-host"])})
        self.assertEqual(g.findings, [])
        g.check_metadata({"x86_64-pc-windows-gnu": self.graph(["logging"], ["tzdb-host"])})
        lock_row = [f for f in g.findings if "only a lock row" in f[2]]
        self.assertEqual([f[0] for f in lock_row], ["crate"])
        g.findings = []
        g.allow["lock"] = set()
        g.check_metadata({"x86_64-pc-windows-gnu": self.graph(["std"], ["tzdb-host"])})
        unlisted = [f for f in g.findings if "crate or lock allow list" in f[2]]
        self.assertEqual([f[0] for f in unlisted], ["crate"])

    def test_pinned_jiff_features_in_the_graph(self):
        """a built jiff resolves exactly the pin's features (alloc, tzdb-bundle-always); any
        other set, which another crate's feature could turn on, is a finding; an unbuilt jiff
        is not held to it"""
        g = self.base()
        g.allow["crate"] |= {"jiff", "jiff-tzdb", "jiff-core", "log"}
        g.lock.update({(n, v): {"checksum": "0" * 64} for n, v in (("jiff", "0.2.39"), ("log", "0.4.35"),
                                                                   ("jiff-tzdb", "0.1.9"), ("jiff-core", "0.1.2"))})
        for feats, built, bad in [(["alloc", "tzdb-bundle-always"], True, False),
                                  (["tzdb-bundle-always", "alloc"], True, False),
                                  (["alloc", "std", "tzdb-bundle-always"], True, True),
                                  (["alloc", "tz-system", "tzdb-bundle-always"], True, True),
                                  (["alloc", "tzdb-bundle-always", "tzdb-zoneinfo"], True, True),
                                  (["tzdb-bundle-always"], True, True),
                                  (["std", "tz-system"], False, False)]:
            with self.subTest(feats=feats, built=built):
                g.findings = []
                g.check_metadata({"x86_64-pc-windows-gnu": self.graph(feats, ["tzdb-host"] if built else [])})
                self.assertEqual([f[0] for f in g.findings if "the feature pin" in f[2]], ["crate"] if bad else [])


@unittest.skipUnless(TOOLCHAIN, "the port toolchain is not installed")
class CargoPlants(unittest.TestCase):
    """Cargo.toml plants through the real `cargo metadata --offline` half (it fails closed when
    offline resolution fails)."""

    def test_cargo_half_catches_manifest_plants(self):
        plants = [
            ("features-table-winsock", [("Cargo.toml", ("sub", "\n[features]\n"),
                                         "\n[features]\ndefault = [\"windows-sys/Win32_Networking_WinSock\"]\n")],
             "feature", "Win32_Networking_WinSock"),
            ("lib-path-outside", [("Cargo.toml", "append", "\n[lib]\npath = \"../outside_lib.rs\"\n")], "target-path", "outside_lib.rs"),
            ("dep-ureq", [("Cargo.toml", ("sub", "[dependencies]\n"), "[dependencies]\nureq = \"2\"\n")], "crate", "failed"),
            # jiff's serde feature builds serde_core, which has only a lock row (Cargo.lock already
            # holds that edge, so --locked resolves it)
            ("jiff-serde", [("Cargo.toml", ("sub", 'features = ["tzdb-bundle-always"] }\n'),
                             'features = ["tzdb-bundle-always", "serde"] }\n')], "crate", "serde_core"),
            # W-TIME's pin in the resolved graph: jiff reading the system's zone files or zone
            # (no new crate; the copy's Cargo.lock is refreshed offline first, as std adds an
            # edge to the locked log)
            ("jiff-zoneinfo-graph", [("Cargo.toml", ("sub", 'features = ["tzdb-bundle-always"] }\n'),
                                      'features = ["tzdb-bundle-always", "tzdb-zoneinfo"] }\n')], "crate", "resolves features"),
            ("jiff-std-graph", [("Cargo.toml", ("sub", 'features = ["tzdb-bundle-always"], optional'),
                                 'features = ["tzdb-bundle-always", "std"], optional')], "crate", "resolves features"),
        ]
        for name, edits, rule, text in plants:
            with self.subTest(name), tempfile.TemporaryDirectory() as tmp:
                copy_native(tmp)
                with open(os.path.join(tmp, "outside_lib.rs"), "w") as f:
                    f.write("pub fn f() {}\n")
                apply(tmp, edits)
                if name.endswith("-graph"):
                    r = subprocess.run([os.path.join(REPO, "tools", "rust-env"), "cargo", "metadata", "--offline",
                                        "--format-version", "1"], cwd=os.path.join(tmp, "native"),
                                       capture_output=True, text=True)
                    self.assertEqual(r.returncode, 0, r.stderr[-400:])
                g = NG.Gate(tmp, cargo=False, out=io.StringIO())
                g.load_allow()
                g.check_manifest()
                g.findings = []
                g.run_metadata()
                hits = [f for f in g.findings if f[0] == rule and text in f[1] + " " + f[2]]
                self.assertTrue(hits, "{}: want {} with {!r}, got {}".format(name, rule, text, g.findings))


if __name__ == "__main__":
    unittest.main()
