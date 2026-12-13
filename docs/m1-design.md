# VNKey M1 Design Specification

## 1. `EngineAction` Semantics

Every `InputEngine::process_key` call processes a single `KeyEvent` exactly once and returns one deterministic `EngineAction`:

- **`Forward`**: The engine did not consume the key. The host (e.g., Fcitx5 adapter) forwards the key event unmodified to the client application.
- **`Consumed`**: The key was absorbed internally (e.g., modifier state tracking or an escape prefix `\` in VIQR) without changing visible preedit or committing text. Never forward a `Consumed` key.
- **`UpdatePreedit { text, cursor_grapheme }`**: Updates the inline composition display (`text`) and grapheme-cluster cursor index.
- **`Commit { text }`**: Commits `text` to the client and clears the active composition buffer. Never commits twice for the same buffer.
- **`CommitAndPreedit { commit, preedit, cursor_grapheme }`**: Atomically commits the completed segment (`commit`) first, then displays a new `preedit` buffer.
- **`CommitAndForward { commit }`**: Atomically commits `commit` first, clears the composition buffer, and instructs the host to forward the triggering key (e.g., `Space`, `Enter`, navigation keys, or `Ctrl+<key>`).

## 2. `CompositionState` Semantics

- **`raw_ascii`**: Stores the exact raw ASCII keystrokes typed for the current active composition word. Used exclusively by **Undo** to restore original keystrokes.
- **`composed_text`**: Stores the transformed Unicode text in the configured `NormalizationForm` (`Nfc` default, `Nfd` supported).
- **`cursor_grapheme`**: Cursor index measured in Unicode extended grapheme clusters (`unicode-segmentation`), never UTF-8 byte offsets. Supports non-end positions via cursor movement APIs.
- **Backspace vs. Undo**:
  - `Backspace` removes one grapheme cluster immediately before `cursor_grapheme` in `composed_text` (forwarding if `composed_text` is empty). It does **not** restore raw ASCII.
  - `Undo` replaces `composed_text` with `raw_ascii` and places `cursor_grapheme` at the end of `raw_ascii`.
- **Reset**: Clears `raw_ascii`, `composed_text`, and `cursor_grapheme` for the active composition. Never alters text already committed to the application.

## 3. Thread Safety & Panic Safety

- Each `InputContext` owns an independent `InputEngine` / `CompositionState` instance. No composition buffer is shared across contexts.
- Engine instances are `Send` but accessed sequentially from a single thread at a time (`&mut self`).
- No raw pointers to external host structures are stored.
- Public APIs return `Result<_, EngineError>` or `Result<_, StateError>` instead of panicking on invalid input.

## 4. State Revisions (`GlobalState` vs. `InputContextState`)

- **`GlobalState.revision`**: Increments monotonically on `set_default_language`, `set_default_typing_method`, `enable_language`, `disable_language`, `set_global_enabled`, `set_app_profile`, and `remove_app_profile`.
- **`InputContextState.revision`**: Increments monotonically on `create_context`, `switch_language`, `switch_typing_method`, `set_context_enabled`, `focus_context` (when state changes), and `reset_manual_override`.
- Keystrokes **never** increment `GlobalState.revision` or `InputContextState.revision`.

## 5. VIQR Rules & Ambiguity Notes

Supported VIQR modifiers: `^` (`â/ê/ô`), `(` (`ă`), `+` (`ơ/ư`), `dd` (`đ`), `'` (sắc), `` ` `` (huyền), `?` (hỏi), `~` (ngã), `.` (nặng).

- **Escape prefix (`\`)**: Preceding a VIQR symbol with `\` (e.g., `\?`, `\.`, `\'`, `\^`, `\+`, `\(`, `\~`, `` \` ``) outputs the literal symbol without modifying the preceding vowel.
- **Non-composition punctuation**: Punctuation keys (`?`, `.`, `'`, `` ` ``, `~`, `^`, `+`, `(`) when the composition buffer has **no** eligible Vietnamese vowel or `d` are forwarded/committed cleanly without altering English text.
- **Repeat-key toggle**: Repeating a VIQR tone/modifier immediately after applying it (e.g., `a''` -> `a'`, `a^^` -> `a^`) reverts the mark and appends the literal symbol. (Note: `d` + `d` -> `đ`, `dd` + `d` -> `dd`; `D` + `D` / `D` + `d` -> `Đ`.)
