#ifdef __linux__
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <link.h>
#endif
#define SDL_MAIN_HANDLED
#include <SDL.h>
#include <stdint.h>
#include <string.h>

// Read the running executable's linker build ID from its mapped ELF notes.
// This avoids reading and hashing the player while the first flight frame waits.
#ifdef __linux__
static int copy_build_id(struct dl_phdr_info *info, size_t size, void *output) {
    (void)size;
    if (info->dlpi_name && info->dlpi_name[0]) return 0;
    for (ElfW(Half) i = 0; i < info->dlpi_phnum; ++i) {
        const ElfW(Phdr) *segment = &info->dlpi_phdr[i];
        if (segment->p_type != PT_NOTE) continue;
        const unsigned char *note = (const unsigned char *)(info->dlpi_addr + segment->p_vaddr);
        size_t remaining = segment->p_memsz;
        while (remaining >= sizeof(ElfW(Nhdr))) {
            ElfW(Nhdr) header;
            memcpy(&header, note, sizeof header);
            size_t name = ((size_t)header.n_namesz + 3) & ~(size_t)3;
            size_t value = ((size_t)header.n_descsz + 3) & ~(size_t)3;
            size_t length = sizeof header + name + value;
            if (length > remaining) break;
            if (header.n_type == NT_GNU_BUILD_ID && header.n_namesz == 4
                && !memcmp(note + sizeof header, "GNU", 4) && header.n_descsz > 0 && header.n_descsz <= 64) {
                memcpy(output, note + sizeof header + name, header.n_descsz);
                return (int)header.n_descsz;
            }
            note += length;
            remaining -= length;
        }
    }
    return 0;
}
#endif

int mc_player_build_id(unsigned char output[64]) {
#ifdef __linux__
    return dl_iterate_phdr(copy_build_id, output);
#else
    (void)output;
    return 0;
#endif
}

typedef void (*mc_audio_cb_t)(void *userdata, int16_t *stream, int frames);

typedef struct {
    uint32_t kind;
    int32_t x;
    int32_t y;
    int32_t dx;
    int32_t dy;
    int32_t scancode;
    int32_t keycode;
    uint16_t mod;
    uint8_t button;
    uint8_t repeat;
    char text[32];
} McSdlEvent;

enum {
    MC_EV_NONE = 0,
    MC_EV_QUIT = 1,
    MC_EV_KEYDOWN = 2,
    MC_EV_KEYUP = 3,
    MC_EV_MOUSEMOTION = 4,
    MC_EV_MOUSEBUTTONDOWN = 5,
    MC_EV_MOUSEBUTTONUP = 6,
    MC_EV_MOUSEWHEEL = 7,
    MC_EV_TEXTINPUT = 8,
    MC_EV_FOCUS_LOST = 9,
    MC_EV_FOCUS_GAINED = 10,
};

static SDL_Window *g_window = NULL;
static SDL_Renderer *g_renderer = NULL;
static SDL_Texture *g_texture = NULL;
static int g_tex_w = 0;
static int g_tex_h = 0;
static int g_software = 0;
static SDL_AudioDeviceID g_audio_dev = 0;
static mc_audio_cb_t g_audio_cb = NULL;
static void *g_audio_ud = NULL;
static SDL_GameController *g_controller = NULL;
static SDL_Joystick *g_joystick = NULL;
static void close_joystick(void);

static void sdl_audio_bridge(void *userdata, Uint8 *stream, int len) {
    (void)userdata;
    int frames = len / (int)(sizeof(int16_t) * 2);
    if (g_audio_cb && frames > 0) {
        g_audio_cb(g_audio_ud, (int16_t *)stream, frames);
    } else {
        memset(stream, 0, (size_t)len);
    }
}

int mc_sdl_init(const char *title, int win_w, int win_h, int fullscreen, int vsync, int software) {
#if defined(_WIN32) || defined(__APPLE__)
    SDL_SetMainReady();
#endif
    SDL_SetHint(SDL_HINT_RENDER_SCALE_QUALITY, "0");
    if (software) {
        SDL_SetHintWithPriority(SDL_HINT_FRAMEBUFFER_ACCELERATION, "0", SDL_HINT_OVERRIDE);
        SDL_SetHintWithPriority(SDL_HINT_RENDER_DRIVER, "software", SDL_HINT_OVERRIDE);
    }
    if (SDL_Init(SDL_INIT_VIDEO | SDL_INIT_AUDIO) != 0) {
        return -1;
    }
    SDL_InitSubSystem(SDL_INIT_GAMECONTROLLER);
    g_window = SDL_CreateWindow(
        title,
        SDL_WINDOWPOS_CENTERED,
        SDL_WINDOWPOS_CENTERED,
        win_w,
        win_h,
        SDL_WINDOW_RESIZABLE | SDL_WINDOW_SHOWN | (fullscreen ? SDL_WINDOW_FULLSCREEN_DESKTOP : 0)
    );
    if (!g_window) {
        return -2;
    }
    g_renderer = SDL_CreateRenderer(
        g_window,
        -1,
        software ? SDL_RENDERER_SOFTWARE :
            (SDL_RENDERER_ACCELERATED | (vsync ? SDL_RENDERER_PRESENTVSYNC : 0))
    );
    if (!g_renderer && !software) {
        g_renderer = SDL_CreateRenderer(g_window, -1, SDL_RENDERER_SOFTWARE);
    }
    if (!g_renderer) {
        return -3;
    }
    g_software = software;
    SDL_RenderSetLogicalSize(g_renderer, 640, 480);
    SDL_StartTextInput();
    return 0;
}

const char *mc_sdl_display_info(void) {
    static char info[256];
    SDL_RendererInfo renderer;
    int w, h;
    if (SDL_GetRendererInfo(g_renderer, &renderer) || SDL_GetRendererOutputSize(g_renderer, &w, &h))
        return "unknown display";
    SDL_snprintf(info, sizeof(info), "%s/%s %dx%d %s",
                 SDL_GetCurrentVideoDriver(), renderer.name, w, h,
                 (renderer.flags & SDL_RENDERER_PRESENTVSYNC) ? "vsync" : "uncapped");
    return info;
}

int mc_sdl_open_audio(int freq, mc_audio_cb_t cb, void *userdata) {
    SDL_AudioSpec want, have;
    SDL_zero(want);
    want.freq = freq;
    want.format = AUDIO_S16SYS;
    want.channels = 2;
    want.samples = 1024;
    want.callback = sdl_audio_bridge;
    g_audio_cb = cb;
    g_audio_ud = userdata;
    g_audio_dev = SDL_OpenAudioDevice(NULL, 0, &want, &have, 0);
    if (g_audio_dev == 0) {
        return -1;
    }
    SDL_PauseAudioDevice(g_audio_dev, 0);
    return 0;
}

void mc_sdl_close_audio(void) {
    if (g_audio_dev) {
        SDL_CloseAudioDevice(g_audio_dev);
        g_audio_dev = 0;
    }
    g_audio_cb = NULL;
    g_audio_ud = NULL;
}

void mc_sdl_present(const uint32_t *rgba, int w, int h) {
    if (!g_renderer || !rgba || w <= 0 || h <= 0) return;
    if (!g_texture || g_tex_w != w || g_tex_h != h) {
        if (g_texture) SDL_DestroyTexture(g_texture);
        g_texture = SDL_CreateTexture(
            g_renderer,
            SDL_PIXELFORMAT_ABGR8888,
            SDL_TEXTUREACCESS_STREAMING,
            w,
            h
        );
        g_tex_w = w;
        g_tex_h = h;
        // SDL maps pointer events through this coordinate system. A native
        // texture is drawn directly into the physical output with classic UI coordinates.
        if (w == 1440 && h == 1080)
            SDL_RenderSetLogicalSize(g_renderer, 640, 480);
        else
            SDL_RenderSetLogicalSize(g_renderer, w, h);
    }
    SDL_UpdateTexture(g_texture, NULL, rgba, w * 4);
    int output_w, output_h;
    // An opaque texture covers every pixel at matching aspect. Letterboxed
    // output still needs black bars on every presentation.
    if (!g_software || SDL_GetRendererOutputSize(g_renderer, &output_w, &output_h) != 0 ||
        (int64_t)output_w * h != (int64_t)output_h * w) {
        SDL_SetRenderDrawColor(g_renderer, 0, 0, 0, 255);
        SDL_RenderClear(g_renderer);
    }
    SDL_RenderCopy(g_renderer, g_texture, NULL, NULL);
    SDL_RenderPresent(g_renderer);
}

void mc_sdl_set_relative_mouse(int enabled) {
    SDL_SetRelativeMouseMode(enabled ? SDL_TRUE : SDL_FALSE);
}

void mc_sdl_show_cursor(int visible) {
    SDL_ShowCursor(visible ? SDL_ENABLE : SDL_DISABLE);
}

void mc_sdl_set_title(const char *title) {
    if (g_window && title) SDL_SetWindowTitle(g_window, title);
}

int mc_sdl_poll_event(McSdlEvent *out) {
    SDL_Event ev;
    if (!out) return 0;
    memset(out, 0, sizeof(*out));
    while (SDL_PollEvent(&ev)) {
        switch (ev.type) {
            case SDL_QUIT:
                out->kind = MC_EV_QUIT;
                return 1;
            case SDL_KEYDOWN:
                out->kind = MC_EV_KEYDOWN;
                out->scancode = (int32_t)ev.key.keysym.scancode;
                out->keycode = (int32_t)ev.key.keysym.sym;
                out->mod = ev.key.keysym.mod;
                out->repeat = ev.key.repeat;
                return 1;
            case SDL_KEYUP:
                out->kind = MC_EV_KEYUP;
                out->scancode = (int32_t)ev.key.keysym.scancode;
                out->keycode = (int32_t)ev.key.keysym.sym;
                out->mod = ev.key.keysym.mod;
                return 1;
            case SDL_MOUSEMOTION:
                out->kind = MC_EV_MOUSEMOTION;
                out->x = ev.motion.x;
                out->y = ev.motion.y;
                out->dx = ev.motion.xrel;
                out->dy = ev.motion.yrel;
                return 1;
            case SDL_MOUSEBUTTONDOWN:
                out->kind = MC_EV_MOUSEBUTTONDOWN;
                out->button = ev.button.button;
                out->x = ev.button.x;
                out->y = ev.button.y;
                return 1;
            case SDL_MOUSEBUTTONUP:
                out->kind = MC_EV_MOUSEBUTTONUP;
                out->button = ev.button.button;
                out->x = ev.button.x;
                out->y = ev.button.y;
                return 1;
            case SDL_MOUSEWHEEL:
                out->kind = MC_EV_MOUSEWHEEL;
                out->dx = ev.wheel.x;
                out->dy = ev.wheel.y;
                return 1;
            case SDL_TEXTINPUT:
                out->kind = MC_EV_TEXTINPUT;
                memcpy(out->text, ev.text.text, sizeof(out->text) - 1);
                return 1;
            case SDL_CONTROLLERDEVICEADDED:
                if (g_joystick && !g_controller) close_joystick();
                break;
            case SDL_CONTROLLERDEVICEREMOVED:
                if (g_joystick && SDL_JoystickInstanceID(g_joystick) == ev.cdevice.which) close_joystick();
                break;
            case SDL_WINDOWEVENT:
                if (ev.window.event == SDL_WINDOWEVENT_FOCUS_LOST ||
                    ev.window.event == SDL_WINDOWEVENT_MINIMIZED) {
                    out->kind = MC_EV_FOCUS_LOST;
                    return 1;
                }
                if (ev.window.event == SDL_WINDOWEVENT_FOCUS_GAINED) {
                    out->kind = MC_EV_FOCUS_GAINED;
                    return 1;
                }
                break;
            default:
                break;
        }
    }
    return 0;
}

uint32_t mc_sdl_ticks(void) {
    return SDL_GetTicks();
}

typedef struct {
    int16_t roll;
    int16_t pitch;
    int16_t strafe;
    int16_t throttle;
    int16_t menu_x;
    int16_t menu_y;
    uint16_t buttons;
    int16_t lt;
    int16_t rt;
    uint16_t standard;
} McJoystickState;

static void close_joystick(void) {
    if (g_controller) {
        SDL_GameControllerClose(g_controller);
    } else if (g_joystick) {
        SDL_JoystickClose(g_joystick);
    }
    g_controller = NULL;
    g_joystick = NULL;
}

int mc_sdl_joystick_state(McJoystickState *out) {
    memset(out, 0, sizeof(*out));
    if (g_joystick && !SDL_JoystickGetAttached(g_joystick)) close_joystick();
    if (!g_joystick) {
        for (int index = 0; index < SDL_NumJoysticks(); ++index) {
            if (!SDL_IsGameController(index)) continue;
            g_controller = SDL_GameControllerOpen(index);
            if (g_controller) {
                g_joystick = SDL_GameControllerGetJoystick(g_controller);
                break;
            }
        }
        for (int index = 0; !g_joystick && index < SDL_NumJoysticks(); ++index) {
            g_joystick = SDL_JoystickOpen(index);
            if (g_joystick && SDL_JoystickNumAxes(g_joystick) >= 2) break;
            close_joystick();
        }
    }
    if (!g_joystick) return 0;
    if (g_controller) {
        out->roll = SDL_GameControllerGetAxis(g_controller, SDL_CONTROLLER_AXIS_RIGHTX);
        out->pitch = SDL_GameControllerGetAxis(g_controller, SDL_CONTROLLER_AXIS_RIGHTY);
        out->menu_x = out->strafe = SDL_GameControllerGetAxis(g_controller, SDL_CONTROLLER_AXIS_LEFTX);
        out->menu_y = out->throttle = SDL_GameControllerGetAxis(g_controller, SDL_CONTROLLER_AXIS_LEFTY);
        const SDL_GameControllerButton buttons[] = {
            SDL_CONTROLLER_BUTTON_A, SDL_CONTROLLER_BUTTON_B,
            SDL_CONTROLLER_BUTTON_X, SDL_CONTROLLER_BUTTON_Y,
            SDL_CONTROLLER_BUTTON_LEFTSHOULDER, SDL_CONTROLLER_BUTTON_RIGHTSHOULDER,
            SDL_CONTROLLER_BUTTON_BACK, SDL_CONTROLLER_BUTTON_START,
            SDL_CONTROLLER_BUTTON_LEFTSTICK, SDL_CONTROLLER_BUTTON_RIGHTSTICK,
            SDL_CONTROLLER_BUTTON_DPAD_UP, SDL_CONTROLLER_BUTTON_DPAD_DOWN,
            SDL_CONTROLLER_BUTTON_DPAD_LEFT, SDL_CONTROLLER_BUTTON_DPAD_RIGHT,
            SDL_CONTROLLER_BUTTON_GUIDE, SDL_CONTROLLER_BUTTON_MISC1,
        };
        for (unsigned index = 0; index < sizeof(buttons) / sizeof(buttons[0]); ++index) {
            if (SDL_GameControllerGetButton(g_controller, buttons[index])) out->buttons |= 1u << index;
        }
        out->lt = SDL_GameControllerGetAxis(g_controller, SDL_CONTROLLER_AXIS_TRIGGERLEFT);
        out->rt = SDL_GameControllerGetAxis(g_controller, SDL_CONTROLLER_AXIS_TRIGGERRIGHT);
        out->standard = 1;
    } else {
        out->menu_x = out->roll = SDL_JoystickGetAxis(g_joystick, 0);
        out->menu_y = out->pitch = SDL_JoystickGetAxis(g_joystick, 1);
        if (SDL_JoystickNumAxes(g_joystick) > 2) out->throttle = SDL_JoystickGetAxis(g_joystick, 2);
        const int buttons = SDL_JoystickNumButtons(g_joystick);
        for (int button = 0; button < buttons && button < 6; ++button) {
            if (SDL_JoystickGetButton(g_joystick, button)) out->buttons |= 1u << button;
        }
    }
    return 1;
}

int mc_sdl_gamepad_rumble(uint16_t low, uint16_t high, uint32_t duration) {
    return g_controller ? SDL_GameControllerRumble(g_controller, low, high, duration) : -1;
}

void mc_sdl_delay(uint32_t ms) {
    SDL_Delay(ms);
}

void mc_sdl_quit(void) {
    mc_sdl_close_audio();
    close_joystick();
    if (g_texture) {
        SDL_DestroyTexture(g_texture);
        g_texture = NULL;
    }
    if (g_renderer) {
        SDL_DestroyRenderer(g_renderer);
        g_renderer = NULL;
    }
    if (g_window) {
        SDL_DestroyWindow(g_window);
        g_window = NULL;
    }
    SDL_Quit();
}
