# VNKey M1 Testing Strategy

## Unit Tests (`crates/vnkey-core` & `crates/vnkey-language-manager`)

- **Telex**: Valid tone/vowel placement (`toán`, `hòa`, `đường`, `tuyệt`), invalid/misplaced tones, repeat-key escape (`aaa -> aa`, `ddd -> dd`, `ss -> s`), Backspace, Undo, Commit on boundary, non-Telex keys.
- **VNI**: Tone marks (`1–5`), circumflex (`6`), horn (`7`), breve (`8`), `đ` (`9`), repeat-key escape (`11 -> 1`, `66 -> 6`), Backspace, Undo, English passthrough.
- **VIQR**: `^`, `(`, `+`, `dd`, `'`, `` ` ``, `?`, `~`, `.`, backslash escape (`\?`, `\.`), repeat-key escape, and English punctuation preservation.
- **Custom Rules**: User-defined key-to-mark mappings.
- **Unicode & Grapheme**: NFC default output, NFD round-trip and combining-mark ordering, grapheme-aware Backspace (never splitting multi-byte UTF-8), cursor movement, and `raw_ascii` vs `composed_text` length divergence.
- **Language Manager**: `GlobalState` and `InputContextState` revisions, disabled-language rejection (`JP`/`KR`/`CN`), `Manual Override > Application Profile > Global Default` priority, context creation/destruction.

## Integration Tests

- `VN + Telex -> EN -> VN + Telex` and `VN + VNI -> EN -> VN + VNI` method preservation.
- Two independent `InputContext` instances never leaking composition buffers into each other.
- `Reset` preserving already-committed text.
- `Undo` restoring exact `raw_ascii` after multi-step diacritic + tone composition.
- Repeated Backspace across multi-syllable/complex Unicode sequences.
- Switching language mid-composition cleanly commits or resets active preedit.
- Stress / fuzz-style property tests for long ASCII/Unicode sequences, repeated Backspace, and invalid key events.

## Commands

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```
