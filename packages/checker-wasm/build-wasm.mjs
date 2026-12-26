// Builds the checker as WebAssembly, and puts it here: node build-wasm.mjs [<profile of Cargo>]
//
// The checker catches panics where something cannot be worked out. Rust can do that in WebAssembly, but the standard library
// that comes with it cannot, so this builds that too. Cargo only has that option in nightly versions, or with RUSTC_BOOTSTRAP.
import { execFileSync } from "node:child_process";
import { copyFileSync } from "node:fs";
import { join } from "node:path";

const TARGET = "wasm32-wasip1-threads";
const [profile = "release"] = process.argv.slice(2);
const root = join(import.meta.dirname, "../..");
const run = (command, args) => execFileSync(command, args, { cwd: root, stdio: "inherit", env: { ...process.env, RUSTC_BOOTSTRAP: "1" } });

run("rustup", ["target", "add", TARGET]);
run("rustup", ["component", "add", "rust-src"]);
run("cargo", ["build", "--profile", profile, "--locked", "-Zbuild-std=std,panic_unwind", "--target", TARGET, "--package", "pure-checker"]);
copyFileSync(join(root, "target", TARGET, profile, "pure-program.wasm"), join(import.meta.dirname, "pure-program.wasm"));
