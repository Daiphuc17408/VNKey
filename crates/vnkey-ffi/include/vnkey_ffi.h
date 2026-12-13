#ifndef VNKEY_FFI_H
#define VNKEY_FFI_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/**
 * Opaque generational handle IDs managed by Rust HandleRegistry.
 * Value 0 is always invalid. Never dereferenced as pointers.
 */
typedef uint64_t VnkeyEngineHandle;
typedef uint64_t VnkeyInputContextHandle;

typedef enum VnkeyError {
    VNKEY_OK = 0,
    VNKEY_INVALID_ARGUMENT = 1,
    VNKEY_INVALID_HANDLE = 2,
    VNKEY_BUFFER_TOO_SMALL = 3,
    VNKEY_INVALID_UTF8 = 4,
    VNKEY_ENGINE_ERROR = 5,
    VNKEY_INTERNAL_ERROR = 6,
    VNKEY_PANIC = 7,
    VNKEY_UNSUPPORTED_LANGUAGE = 8
} VnkeyError;

typedef enum VnkeyLanguage {
    VNKEY_LANG_VN = 0,
    VNKEY_LANG_EN = 1,
    VNKEY_LANG_JP = 2,
    VNKEY_LANG_KR = 3,
    VNKEY_LANG_CN = 4
} VnkeyLanguage;

typedef enum VnkeyMethod {
    VNKEY_METHOD_TELEX = 0,
    VNKEY_METHOD_VNI = 1,
    VNKEY_METHOD_VIQR = 2,
    VNKEY_METHOD_CUSTOM = 3
} VnkeyMethod;

typedef enum VnkeyNormalization {
    VNKEY_NORM_NFC = 0,
    VNKEY_NORM_NFD = 1
} VnkeyNormalization;

typedef enum VnkeyActionKind {
    VNKEY_ACTION_FORWARD = 0,
    VNKEY_ACTION_CONSUMED = 1,
    VNKEY_ACTION_UPDATE_PREEDIT = 2,
    VNKEY_ACTION_COMMIT = 3,
    VNKEY_ACTION_COMMIT_AND_PREEDIT = 4,
    VNKEY_ACTION_COMMIT_AND_FORWARD = 5
} VnkeyActionKind;

typedef enum VnkeyKeyCode {
    VNKEY_KEY_CHAR = 0,
    VNKEY_KEY_BACKSPACE = 1,
    VNKEY_KEY_ENTER = 2,
    VNKEY_KEY_TAB = 3,
    VNKEY_KEY_SPACE = 4,
    VNKEY_KEY_ESCAPE = 5,
    VNKEY_KEY_LEFT = 6,
    VNKEY_KEY_RIGHT = 7,
    VNKEY_KEY_UP = 8,
    VNKEY_KEY_DOWN = 9,
    VNKEY_KEY_HOME = 10,
    VNKEY_KEY_END = 11,
    VNKEY_KEY_PAGE_UP = 12,
    VNKEY_KEY_PAGE_DOWN = 13,
    VNKEY_KEY_DELETE = 14,
    VNKEY_KEY_OTHER = 15
} VnkeyKeyCode;

enum VnkeyModifierFlags {
    VNKEY_MOD_CTRL = 1u << 0,
    VNKEY_MOD_ALT = 1u << 1,
    VNKEY_MOD_SUPER = 1u << 2,
    VNKEY_MOD_SHIFT = 1u << 3,
    VNKEY_MOD_CAPS_LOCK = 1u << 4
};

typedef enum VnkeyShortcutAction {
    VNKEY_SHORTCUT_NONE = 0,
    VNKEY_SHORTCUT_SWITCH_LANGUAGE = 1,
    VNKEY_SHORTCUT_NEXT_LANGUAGE = 2,
    VNKEY_SHORTCUT_SWITCH_METHOD = 3,
    VNKEY_SHORTCUT_UNDO_COMPOSITION = 4
} VnkeyShortcutAction;

typedef struct VnkeyKeyEvent {
    int32_t key_code;
    uint32_t unicode_scalar;
    uint32_t raw_code;
    uint32_t modifiers;
    bool is_release;
} VnkeyKeyEvent;

/* Engine lifecycle */
int32_t vnkey_engine_create(VnkeyEngineHandle *out_engine);
int32_t vnkey_engine_destroy(VnkeyEngineHandle engine);
int32_t vnkey_engine_apply_snapshot(
    VnkeyEngineHandle engine,
    const char *generation_id,
    size_t generation_len,
    uint64_t revision,
    bool enabled,
    int32_t default_language,
    int32_t default_method,
    int32_t normalization
);
int32_t vnkey_engine_get_snapshot_version(
    VnkeyEngineHandle engine,
    uint64_t *out_revision,
    bool *out_enabled,
    int32_t *out_language,
    int32_t *out_method
);
int32_t vnkey_engine_start_dbus_sync(
    VnkeyEngineHandle engine,
    const char *bus_address,
    size_t bus_address_len
);
int32_t vnkey_engine_stop_dbus_sync(VnkeyEngineHandle engine);
int32_t vnkey_engine_resolve_profile(
    VnkeyEngineHandle engine,
    const char *app_id,
    size_t app_id_len,
    bool *out_found,
    int32_t *out_language,
    bool *out_has_method,
    int32_t *out_method
);
int32_t vnkey_engine_match_shortcut(
    VnkeyEngineHandle engine,
    const VnkeyKeyEvent *event,
    int32_t *out_action
);


/* Input context lifecycle */
int32_t vnkey_context_create(
    VnkeyEngineHandle engine,
    VnkeyInputContextHandle *out_ctx
);
int32_t vnkey_context_destroy(VnkeyInputContextHandle ctx);
int32_t vnkey_context_reset(VnkeyInputContextHandle ctx);
int32_t vnkey_context_focus_in(VnkeyInputContextHandle ctx);
int32_t vnkey_context_focus_out(VnkeyInputContextHandle ctx, bool commit_pending);

/* Input & mode processing (strictly local in-memory, zero D-Bus/disk I/O) */
int32_t vnkey_process_key(VnkeyInputContextHandle ctx, const VnkeyKeyEvent *event);
int32_t vnkey_backspace(VnkeyInputContextHandle ctx);
int32_t vnkey_undo(VnkeyInputContextHandle ctx);
int32_t vnkey_set_language(VnkeyInputContextHandle ctx, int32_t language);
int32_t vnkey_set_typing_method(VnkeyInputContextHandle ctx, int32_t method);
int32_t vnkey_set_enabled(VnkeyInputContextHandle ctx, bool enabled);
int32_t vnkey_set_normalization(VnkeyInputContextHandle ctx, int32_t normalization);
int32_t vnkey_context_get_language(VnkeyInputContextHandle ctx, int32_t *out_language);
int32_t vnkey_context_get_typing_method(VnkeyInputContextHandle ctx, int32_t *out_method);

/* Caller-owned UTF-8 buffer output retrieval (no NUL terminator; byte lengths) */
int32_t vnkey_context_last_action(VnkeyInputContextHandle ctx, int32_t *out_action_kind);
int32_t vnkey_context_last_commit(
    VnkeyInputContextHandle ctx,
    uint8_t *out_buf,
    size_t out_cap,
    size_t *out_len
);
int32_t vnkey_context_last_preedit(
    VnkeyInputContextHandle ctx,
    uint8_t *out_buf,
    size_t out_cap,
    size_t *out_len
);
int32_t vnkey_context_last_cursor(
    VnkeyInputContextHandle ctx,
    size_t *out_grapheme,
    size_t *out_utf8_bytes
);
int32_t vnkey_context_last_error(
    VnkeyInputContextHandle ctx,
    uint8_t *out_buf,
    size_t out_cap,
    size_t *out_len
);

#ifdef __cplusplus
}
#endif

#endif /* VNKEY_FFI_H */
