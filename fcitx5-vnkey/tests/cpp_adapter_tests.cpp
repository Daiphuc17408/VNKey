#include <cassert>
#include <iostream>
#include <stdexcept>
#include <string>
#include <vector>

#include "vnkey_input_context.hpp"

namespace {

class RecordingSink final : public vnkey::ActionSink {
public:
    std::vector<std::string> commits;
    std::string preedit;
    std::size_t cursorBytes = 0;
    int preeditCleared = 0;
    int forwarded = 0;
    int consumed = 0;

    void commitString(const std::string &text) override { commits.push_back(text); }
    void updatePreedit(const std::string &text, std::size_t cursorUtf8Bytes) override {
        preedit = text;
        cursorBytes = cursorUtf8Bytes;
    }
    void clearPreedit() override {
        preedit.clear();
        cursorBytes = 0;
        ++preeditCleared;
    }
    void forwardKey() override { ++forwarded; }
    void consumeKey() override { ++consumed; }
};

class ThrowingSink final : public vnkey::ActionSink {
public:
    void commitString(const std::string &) override { throw std::runtime_error("sink commit boom"); }
    void updatePreedit(const std::string &, std::size_t) override {
        throw std::runtime_error("sink preedit boom");
    }
    void clearPreedit() override { throw std::runtime_error("sink clear boom"); }
    void forwardKey() override { throw std::runtime_error("sink forward boom"); }
    void consumeKey() override { throw std::runtime_error("sink consume boom"); }
};

VnkeyKeyEvent charKey(uint32_t scalar) {
    VnkeyKeyEvent ev{};
    ev.key_code = VNKEY_KEY_CHAR;
    ev.unicode_scalar = scalar;
    return ev;
}

VnkeyKeyEvent specialKey(VnkeyKeyCode code) {
    VnkeyKeyEvent ev{};
    ev.key_code = static_cast<int32_t>(code);
    return ev;
}

} // namespace

int main() {
    // 1. Engine & Context RAII lifecycle + move + engine destroyed before context
    vnkey::EngineOwner engine;
    assert(engine.init());
    assert(engine.valid());

    vnkey::ContextWrapper ctxA;
    vnkey::ContextWrapper ctxB;
    assert(ctxA.init(engine.handle()));
    assert(ctxB.init(engine.handle()));

    RecordingSink sinkA;
    RecordingSink sinkB;

    // 2. Per-context isolation + UTF-8 Vietnamese typing ("việt")
    for (uint32_t ch : {'v', 'i', 'e', 'e', 't', 'j'}) {
        assert(ctxA.processKey(charKey(ch), sinkA));
    }
    assert(sinkA.preedit == "việt");
    assert(sinkA.cursorBytes == std::string("việt").size());
    assert(sinkA.consumed == 6);

    // ctxB remains completely independent
    assert(ctxB.processKey(charKey('a'), sinkB));
    assert(ctxB.processKey(charKey('s'), sinkB));
    assert(sinkB.preedit == "á");
    assert(sinkA.preedit == "việt");

    // 3. Backspace + Undo + CommitAndForward on Space
    assert(ctxA.backspace(sinkA));
    assert(sinkA.preedit == "việ");
    assert(ctxA.processKey(specialKey(VNKEY_KEY_SPACE), sinkA));
    assert(sinkA.commits.size() == 1);
    assert(sinkA.commits[0] == "việ");
    assert(sinkA.forwarded == 1);

    // 4. Undo + FocusOut commit
    assert(ctxB.undo(sinkB));
    assert(sinkB.preedit == "as");
    assert(ctxB.focusOut(true, sinkB));
    assert(sinkB.commits.size() == 1);
    assert(sinkB.commits[0] == "as");

    // 5. Destroy engine while contexts still exist -> no UAF, reset still works
    engine.destroy();
    assert(!engine.valid());
    assert(ctxA.reset(sinkA));
    assert(ctxA.processKey(charKey('o'), sinkA));
    assert(sinkA.preedit == "o");

    // 6. C++ exception containment across C ABI / sink boundary
    ThrowingSink throwingSink;
    bool ok = ctxA.processKey(charKey('o'), throwingSink);
    assert(!ok);
    assert(ctxA.lastErrorCode() == VNKEY_INTERNAL_ERROR);

    // 7. Move semantics, mode switching, and focusOut(false) discard
    vnkey::ContextWrapper ctxMoved = std::move(ctxB);
    assert(!ctxB.valid());
    assert(ctxMoved.valid());
    assert(ctxMoved.setTypingMethod(VNKEY_METHOD_VNI, sinkB));
    assert(ctxMoved.processKey(charKey('a'), sinkB));
    assert(ctxMoved.processKey(charKey('1'), sinkB));
    assert(sinkB.preedit == "á");
    assert(ctxMoved.focusOut(false, sinkB));
    assert(sinkB.preedit.empty());
    assert(ctxMoved.setLanguage(VNKEY_LANG_EN, sinkB));
    assert(ctxMoved.setEnabled(false, sinkB));
    assert(ctxMoved.processKey(charKey('z'), sinkB));

    ctxA.destroy();
    ctxA.destroy(); // Double destroy is safe
    ctxB.destroy(); // Destroying moved-from handle is a safe no-op
    ctxMoved.destroy();

    std::cout << "cpp_adapter_tests: all assertions passed\n";
    return 0;
}
