// Windows SDK v0 ABI only. Keep COM method calls in C++; Rust owns the session lifetime.
#include <windows.h>
#include <GameInput.h>
#include <cfgmgr32.h>
#include <hidsdi.h>

static_assert(sizeof(APP_LOCAL_DEVICE_ID) == 32, "GameInput device ID layout");
static_assert(sizeof(GameInputSwitchPosition) == sizeof(uint32_t) && sizeof(bool) == 1,
              "GameInput layout");
extern "C" void fly_stick_collect_device(void *, const uint8_t *, uint16_t, uint16_t, const char *);
// Mirrors windows.rs. Zero-initialized so partial opens are safe to close.
struct Session {
    IGameInput *api;
    IGameInputDevice *device;
    IGameInputReading *cursor;
};

// Do not query HID or open a second GameInput connection while inside the
// enumeration callback. Rust copies just the identity and optional display name.
static void CALLBACK discovered(GameInputCallbackToken, void *ctx, IGameInputDevice *device,
                                uint64_t, GameInputDeviceStatus status, GameInputDeviceStatus) {
    if (!(status & GameInputDeviceConnected))
        return;
    auto info = device->GetDeviceInfo();
    const char *name = info->displayName ? info->displayName->data : nullptr;
    fly_stick_collect_device(ctx, info->deviceId.value, info->vendorId, info->productId, name);
}

extern "C" HRESULT stick_list(void *ctx) {
    IGameInput *api;
    HRESULT hr = GameInputCreate(&api);
    if (FAILED(hr))
        return hr;
    GameInputCallbackToken token;
    hr = api->RegisterDeviceCallback(
        nullptr, static_cast<GameInputKind>(GameInputKindController | GameInputKindGamepad),
        GameInputDeviceConnected, GameInputBlockingEnumeration, ctx, discovered, &token);
    if (SUCCEEDED(hr)) {
        // The Rust collection is borrowed only until all callbacks have drained.
        while (!api->UnregisterCallback(token, UINT64_MAX)) {
        }
    }
    api->Release();
    return hr;
}

extern "C" void stick_close(Session *s) {
    if (s->cursor)
        s->cursor->Release();
    if (s->device)
        s->device->Release();
    if (s->api)
        s->api->Release();
}

// Standard gamepads have independent triggers and a digital D-pad. Use the
// typed view when available; flight controls retain their full generic layout.
static GameInputKind input_kind(IGameInputDevice *device) {
    return (device->GetDeviceInfo()->supportedInput & GameInputKindGamepad)
               ? GameInputKindGamepad
               : GameInputKindController;
}

extern "C" HRESULT stick_open(Session *s, const APP_LOCAL_DEVICE_ID *id, uint32_t *counts) {
    HRESULT hr = GameInputCreate(&s->api);
    if (FAILED(hr))
        return hr;
    hr = s->api->FindDeviceFromId(id, &s->device);
    if (FAILED(hr))
        return hr;
    auto info = s->device->GetDeviceInfo();
    auto kind = input_kind(s->device);
    if (kind == GameInputKindGamepad) {
        counts[0] = 6;
        counts[1] = 10;
        counts[2] = 1;
    } else {
        counts[0] = info->controllerAxisCount;
        counts[1] = info->controllerButtonCount;
        counts[2] = info->controllerSwitchCount;
    }
    return s->api->GetCurrentReading(kind, s->device, &s->cursor);
}

// Map by GameInput's opaque application-local ID, not by product name or
// enumeration order. The caller owns the returned handle only on S_OK.
extern "C" HRESULT stick_hid(const APP_LOCAL_DEVICE_ID *id, bool read, HANDLE *handle) {
    GUID guid;
    HidD_GetHidGuid(&guid);
    ULONG size;
    if (CM_Get_Device_Interface_List_SizeW(&size, &guid, nullptr,
                                           CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS)
        return E_FAIL;
    auto paths = static_cast<WCHAR *>(LocalAlloc(LPTR, size * sizeof(WCHAR)));
    if (!paths)
        return E_OUTOFMEMORY;
    IGameInput *api;
    HRESULT hr = GameInputCreate(&api);
    if (FAILED(hr)) {
        LocalFree(paths);
        return hr;
    }
    HRESULT result = HRESULT_FROM_WIN32(ERROR_DEVICE_NOT_CONNECTED);
    if (CM_Get_Device_Interface_ListW(&guid, nullptr, paths, size,
                                      CM_GET_DEVICE_INTERFACE_LIST_PRESENT) == CR_SUCCESS) {
        for (auto path = paths; *path; path += lstrlenW(path) + 1) {
            IGameInputDevice *other;
            if (FAILED(api->FindDeviceFromPlatformString(path, &other)))
                continue;
            bool match = !memcmp(&other->GetDeviceInfo()->deviceId, id, sizeof(*id));
            other->Release();
            if (!match)
                continue;
            HANDLE h =
                CreateFileW(path, read ? GENERIC_READ : 0, FILE_SHARE_READ | FILE_SHARE_WRITE,
                            nullptr, OPEN_EXISTING, 0, nullptr);
            if (h == INVALID_HANDLE_VALUE)
                result = HRESULT_FROM_WIN32(GetLastError());
            else {
                *handle = h;
                result = S_OK;
            }
            break;
        }
    }
    api->Release();
    LocalFree(paths);
    return result;
}

// S_FALSE means the cursor is current. Disconnects must instead stop the pool.
extern "C" HRESULT stick_next(Session *s, const uint32_t *counts, float *axes, bool *buttons,
                              GameInputSwitchPosition *hats) {
    if (!(s->device->GetDeviceStatus() & GameInputDeviceConnected))
        return HRESULT_FROM_WIN32(ERROR_DEVICE_NOT_CONNECTED);
    IGameInputReading *next;
    HRESULT hr = s->api->GetNextReading(s->cursor, input_kind(s->device), s->device, &next);
    if (hr == GAMEINPUT_E_READING_NOT_FOUND)
        return S_FALSE;
    if (FAILED(hr))
        return hr;
    s->cursor->Release();
    s->cursor = next;
    if (input_kind(s->device) == GameInputKindGamepad) {
        GameInputGamepadState pad;
        if (counts[0] != 6 || counts[1] != 10 || counts[2] != 1 || !next->GetGamepadState(&pad))
            return E_FAIL;
        // Generic frames use [0,1] and positive Y points down, as in evdev.
        axes[0] = (1 + pad.leftThumbstickX) / 2;
        axes[1] = (1 - pad.leftThumbstickY) / 2;
        axes[2] = pad.leftTrigger;
        axes[3] = (1 + pad.rightThumbstickX) / 2;
        axes[4] = (1 - pad.rightThumbstickY) / 2;
        axes[5] = pad.rightTrigger;
        const GameInputGamepadButtons keys[] = {GameInputGamepadA,
                                                GameInputGamepadB,
                                                GameInputGamepadX,
                                                GameInputGamepadY,
                                                GameInputGamepadLeftShoulder,
                                                GameInputGamepadRightShoulder,
                                                GameInputGamepadView,
                                                GameInputGamepadMenu,
                                                GameInputGamepadLeftThumbstick,
                                                GameInputGamepadRightThumbstick};
        for (unsigned i = 0; i < ARRAYSIZE(keys); ++i)
            buttons[i] = (pad.buttons & keys[i]) != 0;
        const int x = !!(pad.buttons & GameInputGamepadDPadRight) -
                      !!(pad.buttons & GameInputGamepadDPadLeft);
        const int y =
            !!(pad.buttons & GameInputGamepadDPadDown) - !!(pad.buttons & GameInputGamepadDPadUp);
        // Rows from up to down, columns from left to right. Center is 0.
        const int pov[3][3] = {{8, 1, 2}, {7, 0, 3}, {6, 5, 4}};
        hats[0] = static_cast<GameInputSwitchPosition>(pov[y + 1][x + 1]);
        return S_OK;
    }
    if ((counts[0] && next->GetControllerAxisState(counts[0], axes) != counts[0]) ||
        (counts[1] && next->GetControllerButtonState(counts[1], buttons) != counts[1]) ||
        (counts[2] && next->GetControllerSwitchState(counts[2], hats) != counts[2]))
        return E_FAIL;
    return S_OK;
}
