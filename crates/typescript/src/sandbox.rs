//! What a program in WebAssembly has to ask for, and WASI has no function for. The other side is in `packages/checker-wasm`,
//! and for a browser in `docs/.vitepress/playground/wasi.ts`.

mod imports {
    #[link(wasm_import_module = "pure_program")]
    unsafe extern "C" {
        /// Returns the length of the answer, or a negative number if there is none.
        pub fn real_path(path: *const u8, length: usize) -> i32;
        /// Runs this program with a memory of its own and this input for `--generate`, and waits for it.
        /// Returns the length of what it printed, or a negative number if it stopped too early.
        pub fn run_apart(input: *const u8, length: usize) -> i32;
        /// Copies the last answer that this thread got.
        pub fn take_answer(target: *mut u8);
        /// Runs the content mapper of the page with this question, and returns like the others.
        #[cfg(not(target_feature = "atomics"))]
        pub fn transform(question: *const u8, length: usize) -> i32;
        /// Hands over the answer to `ask_typescript`.
        #[cfg(not(target_feature = "atomics"))]
        pub fn give_answer(answer: *const u8, length: usize);
    }
}

fn ask(question: unsafe extern "C" fn(*const u8, usize) -> i32, text: &str) -> Option<Vec<u8>> {
    // SAFETY: the other side only reads the text, before it returns.
    let length = unsafe { question(text.as_ptr(), text.len()) };
    Some(take(usize::try_from(length).ok()?))
}

/// What the other side has for this thread. It has just told the length.
pub(crate) fn take(length: usize) -> Vec<u8> {
    let mut answer = vec![0; length];
    // SAFETY: it is as long as the other side says.
    unsafe { imports::take_answer(answer.as_mut_ptr()) };
    answer
}

pub(crate) fn real_path(path: &str) -> Option<String> {
    String::from_utf8(ask(imports::real_path, path)?).ok()
}

/// What this program prints with `--generate` and this input.
pub fn generate_apart(input: &str) -> Option<Vec<u8>> {
    ask(imports::run_apart, input)
}

/// What the content mapper of the page makes of a file.
#[cfg(not(target_feature = "atomics"))]
pub(crate) fn transform(question: &str) -> Option<String> {
    String::from_utf8(ask(imports::transform, question)?).ok()
}

#[cfg(not(target_feature = "atomics"))]
pub(crate) fn give(answer: &[u8]) {
    // SAFETY: the other side only reads it, before it returns.
    unsafe { imports::give_answer(answer.as_ptr(), answer.len()) };
}

pub(crate) fn is_case_sensitive() -> bool {
    std::env::var_os("PURE_PROGRAM_IGNORES_CASE").is_none()
}

fn number(name: &str) -> Option<u32> {
    std::env::var(name).ok()?.parse().ok()
}

pub(crate) fn processors() -> usize {
    number("PURE_PROGRAM_PROCESSORS").map_or(1, |count| count as usize)
}

pub(crate) fn process_id() -> u32 {
    number("PURE_PROGRAM_PROCESS").unwrap_or_default()
}
