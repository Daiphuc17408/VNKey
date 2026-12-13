#include "vnkey_engine.hpp"

#ifdef VNKEY_HAVE_FCITX5
#include <algorithm>
#include <cctype>
#include <string_view>

#include <fcitx/inputcontextmanager.h>
#include <fcitx/inputpanel.h>
#include <fcitx/text.h>

namespace vnkey {
namespace {

class FcitxContextState final : public fcitx::InputContextProperty {
public:
    explicit FcitxContextState(VnkeyEngineHandle engine) { (void)ctx_.init(engine); }
    ~FcitxContextState() override = default;
    ContextWrapper &wrapper() noexcept { return ctx_; }

    [[nodiscard]] VnkeyLanguage activeLanguage() const noexcept { return activeLang_; }
    void setActiveLanguage(VnkeyLanguage lang) noexcept { activeLang_ = lang; }

    [[nodiscard]] VnkeyMethod activeMethod() const noexcept { return activeMethod_; }
    void setActiveMethod(VnkeyMethod method) noexcept { activeMethod_ = method; }

    [[nodiscard]] bool manualOverride() const noexcept { return manualOverride_; }
    void setManualOverride(bool manual) noexcept { manualOverride_ = manual; }

    [[nodiscard]] bool profileApplied() const noexcept { return profileApplied_; }
    void markProfileApplied() noexcept { profileApplied_ = true; }

private:
    ContextWrapper ctx_;
    VnkeyLanguage activeLang_ = VNKEY_LANG_VN;
    VnkeyMethod activeMethod_ = VNKEY_METHOD_TELEX;
    bool manualOverride_ = false;
    bool profileApplied_ = false;
};

class Fcitx5Sink final : public ActionSink {
public:
    explicit Fcitx5Sink(fcitx::KeyEvent *keyEvent, fcitx::InputContext *ic) noexcept
        : keyEvent_(keyEvent), ic_(ic) {}

    void commitString(const std::string &text) override {
        if (ic_ != nullptr) {
            ic_->commitString(text);
        }
    }

    void updatePreedit(const std::string &text, std::size_t cursorUtf8Bytes) override {
        if (ic_ == nullptr) {
            return;
        }
        fcitx::Text preedit;
        preedit.append(text, fcitx::TextFormatFlag::Underline);
        preedit.setCursor(static_cast<int>(cursorUtf8Bytes));
        ic_->inputPanel().setClientPreedit(preedit);
        ic_->updatePreedit();
    }

    void clearPreedit() override {
        if (ic_ == nullptr) {
            return;
        }
        ic_->inputPanel().setClientPreedit(fcitx::Text());
        ic_->updatePreedit();
    }

    void forwardKey() override {}

    void consumeKey() override {
        if (keyEvent_ != nullptr) {
            keyEvent_->filterAndAccept();
        }
    }

private:
    fcitx::KeyEvent *keyEvent_;
    fcitx::InputContext *ic_;
};

uint32_t extractModifiers(const fcitx::KeyStates &states) noexcept {
    uint32_t mods = 0;
    if (states.test(fcitx::KeyState::Ctrl)) {
        mods |= VNKEY_MOD_CTRL;
    }
    if (states.test(fcitx::KeyState::Alt)) {
        mods |= VNKEY_MOD_ALT;
    }
    if (states.test(fcitx::KeyState::Super)) {
        mods |= VNKEY_MOD_SUPER;
    }
    if (states.test(fcitx::KeyState::Shift)) {
        mods |= VNKEY_MOD_SHIFT;
    }
    if (states.test(fcitx::KeyState::CapsLock)) {
        mods |= VNKEY_MOD_CAPS_LOCK;
    }
    return mods;
}

bool containsAsciiInsensitive(std::string_view haystack, std::string_view needle) noexcept {
    if (needle.empty() || haystack.size() < needle.size()) {
        return false;
    }
    auto it = std::search(
        haystack.begin(), haystack.end(), needle.begin(), needle.end(),
        [](unsigned char a, unsigned char b) {
            return std::tolower(a) == std::tolower(b);
        });
    return it != haystack.end();
}

bool isEnglishProfileApp(std::string_view program) noexcept {
    if (program.empty()) {
        return false;
    }
    static constexpr std::string_view kEnglishApps[] = {
        "code",       "codium",    "gnome-terminal", "ptyxis",   "kgx",
        "kitty",      "alacritty", "wezterm",        "konsole",  "tilix",
        "terminator", "ghostty",   "xterm",          "nvim",     "vim",
        "idea",       "pycharm",   "clion",          "rustrover",
    };
    for (std::string_view app : kEnglishApps) {
        if (containsAsciiInsensitive(program, app)) {
            return true;
        }
    }
    return false;
}

} // namespace

VnkeyFcitxEngine::VnkeyFcitxEngine(fcitx::Instance *instance)
    : instance_(instance),
      factory_([this](fcitx::InputContext &) {
          return new FcitxContextState(engine_.handle());
      }) {
    if (engine_.init()) {
        engine_.startDbusSync();
    }
    if (instance_ != nullptr) {
        instance_->inputContextManager().registerProperty("vnkey-state", &factory_);
    }
}

VnkeyFcitxEngine::~VnkeyFcitxEngine() {
    engine_.stopDbusSync();
    engine_.destroy();
}

std::vector<fcitx::InputMethodEntry> VnkeyFcitxEngine::listInputMethods() {
    std::vector<fcitx::InputMethodEntry> result;
    fcitx::InputMethodEntry entry("vnkey", "VNKey", "vi", "vnkey");
    entry.setLabel("").setIcon("vnkey-vn").setConfigurable(true);
    result.push_back(std::move(entry));
    return result;
}

void VnkeyFcitxEngine::activate(const fcitx::InputMethodEntry &, fcitx::InputContextEvent &event) {
    try {
        auto *ic = event.inputContext();
        auto *prop = static_cast<FcitxContextState *>(ic->propertyFor(&factory_));
        Fcitx5Sink sink(nullptr, ic);
        (void)prop->wrapper().focusIn(sink);
        if (!prop->manualOverride() && !prop->profileApplied()) {
            prop->markProfileApplied();
            bool found = false;
            int32_t profLang = VNKEY_LANG_VN;
            bool hasMethod = false;
            int32_t profMethod = VNKEY_METHOD_TELEX;
            const std::string &prog = ic->program();
            if (vnkey_engine_resolve_profile(
                    engine_.handle(),
                    prog.data(),
                    prog.size(),
                    &found,
                    &profLang,
                    &hasMethod,
                    &profMethod) == VNKEY_OK
                && found) {
                const auto lang = static_cast<VnkeyLanguage>(profLang);
                prop->setActiveLanguage(lang);
                (void)prop->wrapper().setLanguage(lang, sink);
                if (hasMethod) {
                    const auto method = static_cast<VnkeyMethod>(profMethod);
                    prop->setActiveMethod(method);
                    (void)prop->wrapper().setTypingMethod(method, sink);
                }
            } else if (isEnglishProfileApp(prog)) {
                prop->setActiveLanguage(VNKEY_LANG_EN);
                (void)prop->wrapper().setLanguage(VNKEY_LANG_EN, sink);
            }
        }
    } catch (...) {
    }
}

void VnkeyFcitxEngine::deactivate(const fcitx::InputMethodEntry &,
                                  fcitx::InputContextEvent &event) {
    try {
        auto *ic = event.inputContext();
        auto *prop = static_cast<FcitxContextState *>(ic->propertyFor(&factory_));
        Fcitx5Sink sink(nullptr, ic);
        (void)prop->wrapper().focusOut(true, sink);
    } catch (...) {
    }
}

void VnkeyFcitxEngine::reset(const fcitx::InputMethodEntry &, fcitx::InputContextEvent &event) {
    try {
        auto *ic = event.inputContext();
        auto *prop = static_cast<FcitxContextState *>(ic->propertyFor(&factory_));
        Fcitx5Sink sink(nullptr, ic);
        (void)prop->wrapper().reset(sink);
    } catch (...) {
    }
}

void VnkeyFcitxEngine::keyEvent(const fcitx::InputMethodEntry &, fcitx::KeyEvent &keyEvent) {
    try {
        auto *ic = keyEvent.inputContext();
        auto *prop = static_cast<FcitxContextState *>(ic->propertyFor(&factory_));
        Fcitx5Sink sink(&keyEvent, ic);

        const uint32_t mods = extractModifiers(keyEvent.key().states());
        const auto sym = keyEvent.key().sym();

        VnkeyKeyEvent ev{};
        ev.is_release = keyEvent.isRelease();
        ev.modifiers = mods;
        ev.raw_code = static_cast<uint32_t>(sym);
        const uint32_t uc = fcitx::Key::keySymToUnicode(sym);
        if (sym == FcitxKey_BackSpace) {
            ev.key_code = VNKEY_KEY_BACKSPACE;
        } else if (sym == FcitxKey_Return || sym == FcitxKey_KP_Enter) {
            ev.key_code = VNKEY_KEY_ENTER;
        } else if (sym == FcitxKey_Tab || sym == FcitxKey_ISO_Left_Tab) {
            ev.key_code = VNKEY_KEY_TAB;
        } else if (sym == FcitxKey_space) {
            ev.key_code = VNKEY_KEY_SPACE;
        } else if (sym == FcitxKey_Escape) {
            ev.key_code = VNKEY_KEY_ESCAPE;
        } else if (sym == FcitxKey_Left) {
            ev.key_code = VNKEY_KEY_LEFT;
        } else if (sym == FcitxKey_Right) {
            ev.key_code = VNKEY_KEY_RIGHT;
        } else if (sym == FcitxKey_Up) {
            ev.key_code = VNKEY_KEY_UP;
        } else if (sym == FcitxKey_Down) {
            ev.key_code = VNKEY_KEY_DOWN;
        } else if (sym == FcitxKey_Home) {
            ev.key_code = VNKEY_KEY_HOME;
        } else if (sym == FcitxKey_End) {
            ev.key_code = VNKEY_KEY_END;
        } else if (sym == FcitxKey_Delete) {
            ev.key_code = VNKEY_KEY_DELETE;
        } else if (uc != 0) {
            ev.key_code = VNKEY_KEY_CHAR;
            ev.unicode_scalar = uc;
        } else {
            ev.key_code = VNKEY_KEY_OTHER;
        }

        if (!ev.is_release) {
            int32_t shortcutAction = VNKEY_SHORTCUT_NONE;
            if (vnkey_engine_match_shortcut(engine_.handle(), &ev, &shortcutAction) != VNKEY_OK) {
                shortcutAction = VNKEY_SHORTCUT_NONE;
            }
            if (shortcutAction == VNKEY_SHORTCUT_NONE
                && mods == (VNKEY_MOD_CTRL | VNKEY_MOD_ALT)
                && sym == FcitxKey_space) {
                shortcutAction = VNKEY_SHORTCUT_SWITCH_LANGUAGE;
            }

            if (shortcutAction == VNKEY_SHORTCUT_UNDO_COMPOSITION) {
                (void)prop->wrapper().undo(sink);
                keyEvent.filterAndAccept();
                return;
            }
            if (shortcutAction == VNKEY_SHORTCUT_SWITCH_METHOD) {
                const VnkeyMethod currentMethod =
                    prop->wrapper().currentTypingMethod(prop->activeMethod());
                VnkeyMethod next = VNKEY_METHOD_TELEX;
                switch (currentMethod) {
                case VNKEY_METHOD_TELEX:
                    next = VNKEY_METHOD_VNI;
                    break;
                case VNKEY_METHOD_VNI:
                    next = VNKEY_METHOD_VIQR;
                    break;
                default:
                    next = VNKEY_METHOD_TELEX;
                    break;
                }
                prop->setActiveMethod(next);
                (void)prop->wrapper().setTypingMethod(next, sink);
                keyEvent.filterAndAccept();
                return;
            }
            if (shortcutAction == VNKEY_SHORTCUT_SWITCH_LANGUAGE
                || shortcutAction == VNKEY_SHORTCUT_NEXT_LANGUAGE) {
                const VnkeyLanguage currentLang =
                    prop->wrapper().currentLanguage(prop->activeLanguage());
                const VnkeyLanguage nextLang =
                    (currentLang == VNKEY_LANG_VN) ? VNKEY_LANG_EN : VNKEY_LANG_VN;
                prop->setManualOverride(true);
                prop->setActiveLanguage(nextLang);
                (void)prop->wrapper().setLanguage(nextLang, sink);
                keyEvent.filterAndAccept();
                return;
            }
        }

        (void)prop->wrapper().processKey(ev, sink);
    } catch (...) {
    }
}

} // namespace vnkey
#endif // VNKEY_HAVE_FCITX5
