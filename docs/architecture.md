# VNKey Architecture Overview (M1 Baseline)

VNKey separates pure input-processing logic and language-state management from desktop UI, D-Bus IPC, and Fcitx5 integration.

## Workspace Crates (M1)

1. **`vnkey-core`**:
   - Pure Rust, zero UI/D-Bus/Fcitx5/X11/Wayland dependencies.
   - Defines `InputEngine`, `KeyEvent`, `EngineAction`, `CompositionState`, and Unicode NFC/NFD utilities.
   - Implements Vietnamese `Telex`, `VNI`, `VIQR`, `Custom` rule engines, and `English` passthrough.
   - Designed so future `JP`/`KR`/`CN` engines (including candidate selection and multi-stage composition) can implement `InputEngine` without modifying core abstractions.

2. **`vnkey-language-manager`**:
   - Pure Rust state machine independent of D-Bus and Fcitx5.
   - Separates `GlobalState` (defaults, enabled languages, app profiles, global revision) from `InputContextState` (per-context active language, preserved `vietnamese_method`, `manual_override`, context revision).
   - Emits `StateChangedEvent` values for downstream observers (to be bridged to D-Bus in M3).
