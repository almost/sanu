//! Šanû for the browser. [`diff`] gives the same JSON text as
//! `sanu --json --width WIDTH OLD NEW`, and [`languages`] the same as
//! `sanu languages --json`.
//!
//! `path_or_language` is either the name of a language, as `sanu languages --json`
//! lists it, or a path. A name picks that language, and the JSON shows the path
//! `example.` followed by the language's first extension:
//!
//! | name         | path in the JSON |
//! |--------------|------------------|
//! | `rust`       | `example.rs`     |
//! | `python`     | `example.py`     |
//! | `typescript` | `example.ts`     |
//! | `tsx`        | `example.tsx`    |
//! | `html`       | `example.html`   |
//! | `javascript` | `example.js`     |
//! | `jsx`        | `example.jsx`    |
//! | `toml`       | `example.toml`   |
//! | `css`        | `example.css`    |
//! | `json`       | `example.json`   |
//!
//! Those are the languages of a default build. Each Cargo feature, such as
//! `lang-markdown`, adds one more under the same rule (`example.md`).
//!
//! Rust is laid out by Šanû's own formatter (crates/format), as in the command.
//!
//! A language added later follows the same rule. So `javascript` reads JavaScript
//! as a `.js` file does, a module that may hold JSX; give a path ending in `.mjs` or
//! `.cjs` for a plain module or a script. Anything else is a path, and its extension
//! picks the language as it does for the command; an extension we do not know gives
//! plain text.
//!
//! A side that is `null` is not there, as /dev/null is for the command, and the JSON
//! names it /dev/null. An empty string is an empty file.

use sanu_json::Language;
use wasm_bindgen::prelude::*;

/// The widths the command takes for `--width`.
pub const WIDTHS: std::ops::RangeInclusive<u32> = 1..=320;

/// Where the command reads a side that is not there.
const MISSING: &str = "/dev/null";

#[wasm_bindgen(start)]
fn start() {
    // A panic aborts on wasm32-unknown-unknown, so the call throws a RuntimeError
    // and the instance is no good after it. This puts the panic message on the
    // console first.
    console_error_panic_hook::set_once();
}

/// The JSON of `sanu --json --width WIDTH` for two texts, as one line of text
/// without the newline.
#[wasm_bindgen]
pub fn diff(
    old: Option<String>,
    new: Option<String>,
    path_or_language: &str,
    width: u32,
) -> Result<String, JsError> {
    diff_json(old.as_deref(), new.as_deref(), path_or_language, width)
        .map_err(|problem| JsError::new(&problem))
}

/// The JSON of `sanu languages --json`, without the newline.
#[wasm_bindgen]
pub fn languages() -> String {
    sanu_json::languages().to_string()
}

/// [`diff`] without JavaScript's types, so that it runs natively too.
pub fn diff_json(
    old: Option<&str>,
    new: Option<&str>,
    path_or_language: &str,
    width: u32,
) -> Result<String, String> {
    if old.is_none() && new.is_none() {
        return Err("both sides are missing: give at least one text".into());
    }
    if !WIDTHS.contains(&width) {
        return Err(format!(
            "width {width} is out of range: it must be from {} to {}",
            WIDTHS.start(),
            WIDTHS.end()
        ));
    }
    let (path, language) = match Language::from_name(path_or_language) {
        Some(language) => (example(language), Some(language)),
        None => (path_or_language.to_owned(), None),
    };
    let side_path = |text: Option<&str>| text.map_or(MISSING, |_| path.as_str());
    let (old_path, new_path) = (side_path(old), side_path(new));
    let width = u16::try_from(width).expect("320 fits in a u16");
    let value = sanu_json::diff_texts(old, new, old_path, new_path, language, width);
    Ok(value.to_string())
}

/// The path the JSON shows for a language chosen by name.
pub fn example(language: Language) -> String {
    let extension = language.entry().extensions[0];
    format!("example.{extension}")
}

/// malloc and its kin for the grammars' C on wasm32, from Rust's allocator.
///
/// On wasm32-unknown-unknown each grammar crate, and tree-sitter itself, builds
/// tree-sitter-language's wasm/src/stdlib.c. That allocator is for a wasm store
/// that calls its `reset_heap` first. Nothing does here, so it hands out memory
/// from address 0 up, over Rust's stack, and stops at 4 MiB. stdlib.c also holds
/// `abort`, so we define that too. With every symbol in it defined here, the
/// linker never pulls it in.
#[cfg(target_arch = "wasm32")]
mod c_heap {
    use std::alloc::{Layout, alloc, alloc_zeroed, dealloc, realloc as grow};
    use std::ffi::c_void;
    use std::ptr::null_mut;

    /// What C's malloc promises on wasm32, and room before each block for its size.
    const ALIGN: usize = 16;

    /// Every block has room for at least `ALIGN` bytes, as with the C library's
    /// malloc. Swift's scanner asks calloc for no bytes and then writes its state
    /// there, which a native calloc lets it do.
    fn layout(size: usize) -> Option<Layout> {
        Layout::from_size_align(size.max(ALIGN).checked_add(ALIGN)?, ALIGN).ok()
    }

    /// Writes the size before the block and gives the block.
    unsafe fn finish(start: *mut u8, size: usize) -> *mut c_void {
        if start.is_null() {
            return null_mut();
        }
        unsafe {
            start.cast::<usize>().write(size);
            start.add(ALIGN).cast()
        }
    }

    /// The start of what malloc allocated for this block, and its size.
    unsafe fn start(block: *mut c_void) -> (*mut u8, usize) {
        unsafe {
            let start = block.cast::<u8>().sub(ALIGN);
            (start, start.cast::<usize>().read())
        }
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn malloc(size: usize) -> *mut c_void {
        match layout(size) {
            Some(layout) => unsafe { finish(alloc(layout), size) },
            None => null_mut(),
        }
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn calloc(count: usize, size: usize) -> *mut c_void {
        match count
            .checked_mul(size)
            .and_then(|size| Some((size, layout(size)?)))
        {
            Some((size, layout)) => unsafe { finish(alloc_zeroed(layout), size) },
            None => null_mut(),
        }
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn realloc(block: *mut c_void, size: usize) -> *mut c_void {
        if block.is_null() {
            return unsafe { malloc(size) };
        }
        let Some(new_layout) = layout(size) else {
            return null_mut();
        };
        unsafe {
            let (start, old) = start(block);
            let old_layout = layout(old).expect("malloc made this layout");
            finish(grow(start, old_layout, new_layout.size()), size)
        }
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn abort() -> ! {
        std::arch::wasm32::unreachable()
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn free(block: *mut c_void) {
        if block.is_null() {
            return;
        }
        unsafe {
            let (start, size) = start(block);
            dealloc(start, layout(size).expect("malloc made this layout"));
        }
    }
}

/// The rest of the libc that the grammars' scanners call, which tree-sitter-language's
/// wasm headers and sources lack: `memchr`, `strchr`, `strcmp` and the wide
/// character functions. The headers for them are in c-include/.
///
/// The wide ones use Rust's `char` methods, so they know Unicode, but `iswxdigit`
/// stays ASCII, as in C. The headers define `iswalpha`, `iswalnum`, `iswdigit` and
/// `iswspace` themselves, for ASCII only, so the scanners never call a Rust one.
#[cfg(target_arch = "wasm32")]
mod c_libc {
    use std::ffi::{c_char, c_int, c_void};

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn memchr(
        block: *const c_void,
        value: c_int,
        count: usize,
    ) -> *mut c_void {
        let bytes = block as *const u8;
        let value = value as u8;
        for at in 0..count {
            if unsafe { *bytes.add(at) } == value {
                return unsafe { bytes.add(at) } as *mut c_void;
            }
        }
        std::ptr::null_mut()
    }

    /// Like C's, it finds the end of the string when `value` is 0.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn strchr(text: *const c_char, value: c_int) -> *mut c_char {
        let value = value as c_char;
        let mut at = text;
        loop {
            let found = unsafe { *at };
            if found == value {
                return at as *mut c_char;
            }
            if found == 0 {
                return std::ptr::null_mut();
            }
            at = unsafe { at.add(1) };
        }
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn strcmp(left: *const c_char, right: *const c_char) -> c_int {
        let mut at = 0;
        loop {
            let (a, b) = unsafe { (*left.add(at) as u8, *right.add(at) as u8) };
            if a != b {
                return a as c_int - b as c_int;
            }
            if a == 0 {
                return 0;
            }
            at += 1;
        }
    }

    fn wide(code: c_int) -> Option<char> {
        u32::try_from(code).ok().and_then(char::from_u32)
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn iswlower(code: c_int) -> c_int {
        wide(code).is_some_and(char::is_lowercase) as c_int
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn iswupper(code: c_int) -> c_int {
        wide(code).is_some_and(char::is_uppercase) as c_int
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn iswxdigit(code: c_int) -> c_int {
        wide(code).is_some_and(|c| c.is_ascii_hexdigit()) as c_int
    }

    /// The other case, when it is one character, else the input.
    fn map(code: c_int, mut other: impl Iterator<Item = char>) -> c_int {
        match (other.next(), other.next()) {
            (Some(one), None) => one as c_int,
            _ => code,
        }
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn towlower(code: c_int) -> c_int {
        wide(code).map_or(code, |c| map(code, c.to_lowercase()))
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn towupper(code: c_int) -> c_int {
        wide(code).map_or(code, |c| map(code, c.to_uppercase()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn parse(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn a_name_picks_the_language_and_an_example_path() {
        let json = parse(&diff_json(Some("x=1\n"), Some("x = 2\n"), "tsx", 40).unwrap());
        assert_eq!(json["language"], "tsx");
        assert_eq!(json["path"], "example.tsx");
    }

    #[test]
    fn a_missing_side_is_dev_null() {
        let json = parse(&diff_json(Some("x = 1\n"), None, "a.py", 80).unwrap());
        assert_eq!(json["status"], "deleted");
        assert_eq!(json["path"], "a.py");
        assert!(diff_json(None, None, "a.py", 80).is_err());
    }

    #[test]
    fn widths_outside_the_range_fail() {
        assert!(diff_json(Some(""), Some("x\n"), "a.txt", 0).is_err());
        assert!(diff_json(Some(""), Some("x\n"), "a.txt", 321).is_err());
        assert!(diff_json(Some(""), Some("x\n"), "a.txt", 320).is_ok());
    }
}
