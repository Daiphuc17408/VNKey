#ifndef VNKEY_INPUT_CONTEXT_HPP
#define VNKEY_INPUT_CONTEXT_HPP

#include <cstdint>
#include <string>

#include "vnkey_ffi.h"

namespace vnkey {

/// Abstract sink receiving mapped Fcitx5 UI/client operations (never throws across boundaries).
class ActionSink {
public:
    virtual ~ActionSink() = default;
    virtual void commitString(const std::string &text) = 0;
    virtual void updatePreedit(const std::string &text, std::size_t cursorUtf8Bytes) = 0;
    virtual void clearPreedit() = 0;
    virtual void forwardKey() = 0;
    virtual void consumeKey() = 0;
};

/// RAII owner of a single `VnkeyEngineHandle` (never shared with raw pointers).
class EngineOwner final {
public:
    EngineOwner() noexcept = default;
    ~EngineOwner() noexcept;

    EngineOwner(const EngineOwner &) = delete;
    EngineOwner &operator=(const EngineOwner &) = delete;
    EngineOwner(EngineOwner &&other) noexcept;
    EngineOwner &operator=(EngineOwner &&other) noexcept;

    bool init() noexcept;
    void startDbusSync(const std::string &busAddress = "") noexcept;
    void stopDbusSync() noexcept;
    void destroy() noexcept;

    [[nodiscard]] VnkeyEngineHandle handle() const noexcept { return handle_; }
    [[nodiscard]] bool valid() const noexcept { return handle_ != 0; }

private:
    VnkeyEngineHandle handle_ = 0;
};

/// RAII owner of a single isolated `VnkeyInputContextHandle`.
class ContextWrapper final {
public:
    ContextWrapper() noexcept = default;
    ~ContextWrapper() noexcept;

    ContextWrapper(const ContextWrapper &) = delete;
    ContextWrapper &operator=(const ContextWrapper &) = delete;
    ContextWrapper(ContextWrapper &&other) noexcept;
    ContextWrapper &operator=(ContextWrapper &&other) noexcept;

    bool init(VnkeyEngineHandle engine) noexcept;
    void destroy() noexcept;

    bool processKey(const VnkeyKeyEvent &ev, ActionSink &sink) noexcept;
    bool backspace(ActionSink &sink) noexcept;
    bool undo(ActionSink &sink) noexcept;
    bool reset(ActionSink &sink) noexcept;
    bool focusIn(ActionSink &sink) noexcept;
    bool focusOut(bool commitPending, ActionSink &sink) noexcept;
    bool setLanguage(VnkeyLanguage lang, ActionSink &sink) noexcept;
    bool setTypingMethod(VnkeyMethod method, ActionSink &sink) noexcept;
    bool setEnabled(bool enabled, ActionSink &sink) noexcept;
    [[nodiscard]] VnkeyLanguage currentLanguage(VnkeyLanguage fallback = VNKEY_LANG_VN) noexcept;
    [[nodiscard]] VnkeyMethod currentTypingMethod(VnkeyMethod fallback = VNKEY_METHOD_TELEX) noexcept;

    [[nodiscard]] VnkeyInputContextHandle handle() const noexcept { return handle_; }
    [[nodiscard]] bool valid() const noexcept { return handle_ != 0; }
    [[nodiscard]] int32_t lastErrorCode() const noexcept { return lastErr_; }

private:
    bool dispatchAction(ActionSink &sink) noexcept;
    bool readUtf8Buffer(
        int32_t (*getter)(VnkeyInputContextHandle, uint8_t *, size_t, size_t *),
        std::string &out) noexcept;

    VnkeyInputContextHandle handle_ = 0;
    int32_t lastErr_ = VNKEY_OK;
};

} // namespace vnkey

#endif // VNKEY_INPUT_CONTEXT_HPP
