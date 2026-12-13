#include "vnkey_input_context.hpp"

#include <exception>
#include <utility>
#include <vector>

namespace vnkey {

EngineOwner::~EngineOwner() noexcept { destroy(); }

EngineOwner::EngineOwner(EngineOwner &&other) noexcept : handle_(other.handle_) {
    other.handle_ = 0;
}

EngineOwner &EngineOwner::operator=(EngineOwner &&other) noexcept {
    if (this != &other) {
        destroy();
        handle_ = std::exchange(other.handle_, 0);
    }
    return *this;
}

bool EngineOwner::init() noexcept {
    try {
        destroy();
        return vnkey_engine_create(&handle_) == VNKEY_OK && handle_ != 0;
    } catch (...) {
        handle_ = 0;
        return false;
    }
}

void EngineOwner::startDbusSync(const std::string &busAddress) noexcept {
    if (handle_ == 0) {
        return;
    }
    try {
        const char *ptr = busAddress.empty() ? nullptr : busAddress.data();
        (void)vnkey_engine_start_dbus_sync(handle_, ptr, busAddress.size());
    } catch (...) {
    }
}

void EngineOwner::stopDbusSync() noexcept {
    if (handle_ != 0) {
        (void)vnkey_engine_stop_dbus_sync(handle_);
    }
}

void EngineOwner::destroy() noexcept {
    if (handle_ != 0) {
        (void)vnkey_engine_destroy(handle_);
        handle_ = 0;
    }
}

ContextWrapper::~ContextWrapper() noexcept { destroy(); }

ContextWrapper::ContextWrapper(ContextWrapper &&other) noexcept
    : handle_(other.handle_), lastErr_(other.lastErr_) {
    other.handle_ = 0;
}

ContextWrapper &ContextWrapper::operator=(ContextWrapper &&other) noexcept {
    if (this != &other) {
        destroy();
        handle_ = std::exchange(other.handle_, 0);
        lastErr_ = other.lastErr_;
    }
    return *this;
}

bool ContextWrapper::init(VnkeyEngineHandle engine) noexcept {
    try {
        destroy();
        lastErr_ = vnkey_context_create(engine, &handle_);
        return lastErr_ == VNKEY_OK && handle_ != 0;
    } catch (...) {
        handle_ = 0;
        lastErr_ = VNKEY_INTERNAL_ERROR;
        return false;
    }
}

void ContextWrapper::destroy() noexcept {
    if (handle_ != 0) {
        (void)vnkey_context_destroy(handle_);
        handle_ = 0;
    }
}

bool ContextWrapper::processKey(const VnkeyKeyEvent &ev, ActionSink &sink) noexcept {
    try {
        if (handle_ == 0) {
            lastErr_ = VNKEY_INVALID_HANDLE;
            sink.forwardKey();
            return false;
        }
        lastErr_ = vnkey_process_key(handle_, &ev);
        if (lastErr_ != VNKEY_OK) {
            sink.clearPreedit();
            sink.forwardKey();
            return false;
        }
        return dispatchAction(sink);
    } catch (...) {
        lastErr_ = VNKEY_INTERNAL_ERROR;
        try {
            sink.forwardKey();
        } catch (...) {
        }
        return false;
    }
}

bool ContextWrapper::backspace(ActionSink &sink) noexcept {
    try {
        lastErr_ = vnkey_backspace(handle_);
        return lastErr_ == VNKEY_OK && dispatchAction(sink);
    } catch (...) {
        lastErr_ = VNKEY_INTERNAL_ERROR;
        return false;
    }
}

bool ContextWrapper::undo(ActionSink &sink) noexcept {
    try {
        lastErr_ = vnkey_undo(handle_);
        return lastErr_ == VNKEY_OK && dispatchAction(sink);
    } catch (...) {
        lastErr_ = VNKEY_INTERNAL_ERROR;
        return false;
    }
}

bool ContextWrapper::reset(ActionSink &sink) noexcept {
    try {
        lastErr_ = vnkey_context_reset(handle_);
        if (lastErr_ != VNKEY_OK) {
            sink.clearPreedit();
            return false;
        }
        return dispatchAction(sink);
    } catch (...) {
        lastErr_ = VNKEY_INTERNAL_ERROR;
        return false;
    }
}

bool ContextWrapper::focusIn(ActionSink &sink) noexcept {
    try {
        lastErr_ = vnkey_context_focus_in(handle_);
        return lastErr_ == VNKEY_OK && dispatchAction(sink);
    } catch (...) {
        lastErr_ = VNKEY_INTERNAL_ERROR;
        return false;
    }
}

bool ContextWrapper::focusOut(bool commitPending, ActionSink &sink) noexcept {
    try {
        lastErr_ = vnkey_context_focus_out(handle_, commitPending);
        return lastErr_ == VNKEY_OK && dispatchAction(sink);
    } catch (...) {
        lastErr_ = VNKEY_INTERNAL_ERROR;
        return false;
    }
}

bool ContextWrapper::setLanguage(VnkeyLanguage lang, ActionSink &sink) noexcept {
    try {
        lastErr_ = vnkey_set_language(handle_, static_cast<int32_t>(lang));
        return lastErr_ == VNKEY_OK && dispatchAction(sink);
    } catch (...) {
        lastErr_ = VNKEY_INTERNAL_ERROR;
        return false;
    }
}

bool ContextWrapper::setTypingMethod(VnkeyMethod method, ActionSink &sink) noexcept {
    try {
        lastErr_ = vnkey_set_typing_method(handle_, static_cast<int32_t>(method));
        return lastErr_ == VNKEY_OK && dispatchAction(sink);
    } catch (...) {
        lastErr_ = VNKEY_INTERNAL_ERROR;
        return false;
    }
}

bool ContextWrapper::setEnabled(bool enabled, ActionSink &sink) noexcept {
    try {
        lastErr_ = vnkey_set_enabled(handle_, enabled);
        return lastErr_ == VNKEY_OK && dispatchAction(sink);
    } catch (...) {
        lastErr_ = VNKEY_INTERNAL_ERROR;
        return false;
    }
}

VnkeyLanguage ContextWrapper::currentLanguage(VnkeyLanguage fallback) noexcept {
    int32_t raw = static_cast<int32_t>(fallback);
    if (vnkey_context_get_language(handle_, &raw) != VNKEY_OK) {
        return fallback;
    }
    return static_cast<VnkeyLanguage>(raw);
}

VnkeyMethod ContextWrapper::currentTypingMethod(VnkeyMethod fallback) noexcept {
    int32_t raw = static_cast<int32_t>(fallback);
    if (vnkey_context_get_typing_method(handle_, &raw) != VNKEY_OK) {
        return fallback;
    }
    return static_cast<VnkeyMethod>(raw);
}

bool ContextWrapper::dispatchAction(ActionSink &sink) noexcept {
    try {
        int32_t actionKind = VNKEY_ACTION_FORWARD;
        lastErr_ = vnkey_context_last_action(handle_, &actionKind);
        if (lastErr_ != VNKEY_OK) {
            sink.forwardKey();
            return false;
        }

        switch (actionKind) {
        case VNKEY_ACTION_FORWARD:
            sink.forwardKey();
            return true;
        case VNKEY_ACTION_CONSUMED:
            sink.consumeKey();
            return true;
        case VNKEY_ACTION_UPDATE_PREEDIT: {
            std::string preedit;
            size_t cursorGrapheme = 0;
            size_t cursorUtf8Bytes = 0;
            if (!readUtf8Buffer(vnkey_context_last_preedit, preedit)) {
                return false;
            }
            lastErr_ = vnkey_context_last_cursor(handle_, &cursorGrapheme, &cursorUtf8Bytes);
            if (lastErr_ != VNKEY_OK) {
                return false;
            }
            sink.updatePreedit(preedit, cursorUtf8Bytes);
            sink.consumeKey();
            return true;
        }
        case VNKEY_ACTION_COMMIT: {
            std::string commit;
            if (!readUtf8Buffer(vnkey_context_last_commit, commit)) {
                return false;
            }
            sink.clearPreedit();
            if (!commit.empty()) {
                sink.commitString(commit);
            }
            sink.consumeKey();
            return true;
        }
        case VNKEY_ACTION_COMMIT_AND_PREEDIT: {
            std::string commit;
            std::string preedit;
            size_t cursorGrapheme = 0;
            size_t cursorUtf8Bytes = 0;
            if (!readUtf8Buffer(vnkey_context_last_commit, commit) ||
                !readUtf8Buffer(vnkey_context_last_preedit, preedit)) {
                return false;
            }
            lastErr_ = vnkey_context_last_cursor(handle_, &cursorGrapheme, &cursorUtf8Bytes);
            if (lastErr_ != VNKEY_OK) {
                return false;
            }
            if (!commit.empty()) {
                sink.commitString(commit);
            }
            sink.updatePreedit(preedit, cursorUtf8Bytes);
            sink.consumeKey();
            return true;
        }
        case VNKEY_ACTION_COMMIT_AND_FORWARD: {
            std::string commit;
            if (!readUtf8Buffer(vnkey_context_last_commit, commit)) {
                return false;
            }
            sink.clearPreedit();
            if (!commit.empty()) {
                sink.commitString(commit);
            }
            sink.forwardKey();
            return true;
        }
        default:
            sink.forwardKey();
            return false;
        }
    } catch (...) {
        lastErr_ = VNKEY_INTERNAL_ERROR;
        return false;
    }
}

bool ContextWrapper::readUtf8Buffer(
    int32_t (*getter)(VnkeyInputContextHandle, uint8_t *, size_t, size_t *),
    std::string &out) noexcept {
    try {
        size_t reqLen = 0;
        int32_t rc = getter(handle_, nullptr, 0, &reqLen);
        if (rc == VNKEY_OK && reqLen == 0) {
            out.clear();
            return true;
        }
        if (rc != VNKEY_BUFFER_TOO_SMALL) {
            lastErr_ = rc;
            return false;
        }
        std::vector<uint8_t> buf(reqLen);
        size_t actualLen = 0;
        rc = getter(handle_, buf.data(), buf.size(), &actualLen);
        if (rc != VNKEY_OK) {
            lastErr_ = rc;
            return false;
        }
        out.assign(reinterpret_cast<const char *>(buf.data()), actualLen);
        return true;
    } catch (...) {
        lastErr_ = VNKEY_INTERNAL_ERROR;
        return false;
    }
}

} // namespace vnkey
