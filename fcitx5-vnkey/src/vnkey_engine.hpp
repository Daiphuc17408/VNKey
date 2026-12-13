#ifndef VNKEY_ENGINE_HPP
#define VNKEY_ENGINE_HPP

#include "vnkey_input_context.hpp"

#ifdef VNKEY_HAVE_FCITX5
#include <fcitx/addonfactory.h>
#include <fcitx/inputcontext.h>
#include <fcitx/inputcontextproperty.h>
#include <fcitx/inputmethodengine.h>
#include <fcitx/instance.h>
#include <vector>

namespace vnkey {

class VnkeyFcitxEngine final : public fcitx::InputMethodEngineV2 {
public:
    explicit VnkeyFcitxEngine(fcitx::Instance *instance);
    ~VnkeyFcitxEngine() override;

    std::vector<fcitx::InputMethodEntry> listInputMethods() override;
    void activate(const fcitx::InputMethodEntry &entry,
                  fcitx::InputContextEvent &event) override;
    void deactivate(const fcitx::InputMethodEntry &entry,
                    fcitx::InputContextEvent &event) override;
    void keyEvent(const fcitx::InputMethodEntry &entry,
                  fcitx::KeyEvent &keyEvent) override;
    void reset(const fcitx::InputMethodEntry &entry,
               fcitx::InputContextEvent &event) override;

private:
    fcitx::Instance *instance_;
    EngineOwner engine_;
    fcitx::FactoryFor<fcitx::InputContextProperty> factory_;
};

} // namespace vnkey
#endif // VNKEY_HAVE_FCITX5

#endif // VNKEY_ENGINE_HPP
