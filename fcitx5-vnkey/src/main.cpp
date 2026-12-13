#include "vnkey_engine.hpp"

#ifdef VNKEY_HAVE_FCITX5
#include <fcitx/addonmanager.h>

namespace vnkey {

class VnkeyAddonFactory final : public fcitx::AddonFactory {
public:
    fcitx::AddonInstance *create(fcitx::AddonManager *manager) override {
        return new VnkeyFcitxEngine(manager->instance());
    }
};

} // namespace vnkey

FCITX_ADDON_FACTORY(vnkey::VnkeyAddonFactory);
#endif
