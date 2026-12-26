// Compiles the checker for the playground: node build-checker.mjs [<profile of Cargo>]
//
// Like packages/checker-wasm/build-wasm.mjs, but without threads: see .vitepress/playground/wasi.ts.
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { gzipSync } from "node:zlib";

const TARGET = "wasm32-wasip1";
const [profile = "small"] = process.argv.slice(2);
const root = join(import.meta.dirname, "..");
const run = (command, args) => execFileSync(command, args, { cwd: root, stdio: "inherit", env: { ...process.env, RUSTC_BOOTSTRAP: "1" } });

run("rustup", ["target", "add", TARGET]);
run("rustup", ["component", "add", "rust-src"]);
run("cargo", ["build", "--profile", profile, "--locked", "-Zbuild-std=std,panic_unwind", "--target", TARGET, "--package", "pure-checker"]);
const packed = gzipSync(readFileSync(join(root, "target", TARGET, profile, "pure-program.wasm")), { level: 9 });
mkdirSync(join(import.meta.dirname, "public"), { recursive: true });
// Packed here, because not every server does that for WebAssembly.
writeFileSync(join(import.meta.dirname, "public/checker.wasm.gz"), packed);
console.log(`docs/public/checker.wasm.gz: ${(packed.length / 1e6).toFixed(1)} MB`);
