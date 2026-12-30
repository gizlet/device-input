/* gizlet-device-input's C ABI: the Gizlet buttons from the keyboard,
 * controllers and the handheld's own devices, following the player's mapping.
 *
 * Build the static library from a checkout of gizlet/device-input:
 *
 *   cargo rustc --release --features capi,evdev --crate-type staticlib
 *
 * and link target/release/libgizlet_device_input.a (plus -lpthread -ldl -lm on
 * Linux). The rules are in spec/; see README.md. */
#ifndef GIZLET_DEVICE_INPUT_H
#define GIZLET_DEVICE_INPUT_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* The Gizlet buttons, as bit numbers in gizlet_input_state.buttons. */
enum gizlet_input_button {
  GIZLET_INPUT_UP,
  GIZLET_INPUT_DOWN,
  GIZLET_INPUT_LEFT,
  GIZLET_INPUT_RIGHT,
  GIZLET_INPUT_A,
  GIZLET_INPUT_B,
  GIZLET_INPUT_X,
  GIZLET_INPUT_Y,
  GIZLET_INPUT_L1,
  GIZLET_INPUT_R1,
  GIZLET_INPUT_L2,
  GIZLET_INPUT_R2,
  GIZLET_INPUT_SELECT,
  GIZLET_INPUT_START,
  GIZLET_INPUT_L3,
  GIZLET_INPUT_R3,
  GIZLET_INPUT_BUTTONS
};

/* Bit numbers in the extras_* fields. Only Gizlet OS's devices report them. */
enum gizlet_input_extra {
  GIZLET_INPUT_VOLUME_UP,
  GIZLET_INPUT_VOLUME_DOWN,
  GIZLET_INPUT_POWER
};

/* One frame of controls. */
typedef struct gizlet_input_state {
  uint32_t buttons;      /* held: bit n for gizlet_input_button n */
  uint32_t presses;      /* pressed since the previous read, even if released again */
  float sticks[4];       /* left x, left y, right x, right y past the dead zones; right and down positive */
  float raw[4];          /* the same before the dead zones */
  float triggers[2];     /* L2, R2 in 0..1 */
  uint8_t extras_held;   /* volume and power keys the app may act on */
  uint8_t extras_presses;
  uint8_t extras_system; /* held and already handled by the system: to show only */
  uint8_t guide;               /* a controller's guide button; never a Gizlet button */
  uint8_t keyboard_is_gamepad; /* non-zero when no controller is connected and the keyboard acts as a gamepad */
} gizlet_input_state;

/* One controller, for gizlet_input_resolve. buttons by SDL position (see
 * gizlet_input_position_index: south, east, west, north, back, guide, start,
 * left_stick, right_stick, left_shoulder, right_shoulder, dpad_up, dpad_down,
 * dpad_left, dpad_right; the two trigger entries are unused), non-zero is
 * down. axes: left x, left y, right x, right y in -1..1, right and down
 * positive, then the left and right triggers in 0..1. */
typedef struct gizlet_input_pad {
  uint8_t buttons[17];
  float axes[6];
} gizlet_input_pad;

typedef struct gizlet_input gizlet_input;

/* One addressable gamepad or handheld LED zone. */
typedef struct gizlet_led_zone {
  uint8_t position;    /* 0=all, 1=left, 2=right, 3=center */
  uint8_t rgb;         /* 1=RGB, 0=mono */
  uint16_t max_levels; /* 1 or 255 */
  uint8_t writable;    /* 1=writable, 0=read-only */
} gizlet_led_zone;

/* Feedback capabilities available on this device. */
typedef struct gizlet_input_caps {
  uint8_t rumble;
  uint8_t rumble_devices;
  uint8_t led_count;
  gizlet_led_zone leds[8];
} gizlet_input_caps;

/* The mapping the Launcher passed in GIZLET_INPUT_CONFIG, or the defaults,
 * with GIZLET_SWAP_AB applied. */
gizlet_input *gizlet_input_new(void);

/* The mapping in json (an input.json text), or the defaults when json is NULL.
 * swap_ab applies only to the defaults: a mapping already decides A and B. */
gizlet_input *gizlet_input_new_mapping(const char *json, int swap_ab);

void gizlet_input_free(gizlet_input *input);

/* Reads this frame with the readers the library was built with: the
 * handheld's devices (feature evdev), the keyboard and gamepads (raylib).
 * time is in seconds. */
void gizlet_input_read(gizlet_input *input, double time, gizlet_input_state *out);

/* Maps state the program read itself: keys held (bit gizlet_input_key_index
 * of each, split into two 64-bit halves), count controllers, and presses, the
 * controller buttons pressed since the previous call, or NULL. */
void gizlet_input_resolve(const gizlet_input *input, uint64_t keys_low, uint64_t keys_high,
                          const gizlet_input_pad *pads, size_t count, const gizlet_input_pad *presses,
                          gizlet_input_state *out);

/* A key's bit by its KeyboardEvent.code name ("KeyK", "Enter", "ArrowUp"), or -1. */
int gizlet_input_key_index(const char *name);

/* A controller button's index in gizlet_input_pad.buttons by position name, or -1. */
int gizlet_input_position_index(const char *name);

/* Queries the currently available rumble and gamepad LED capabilities. */
void gizlet_input_caps_get(const gizlet_input *input, gizlet_input_caps *out);

/* Plays a dual-motor rumble effect (strong/weak in 0..1) for duration_ms. */
void gizlet_input_rumble(gizlet_input *input, float strong, float weak, uint32_t duration_ms);

/* Stops any active rumble effect. */
void gizlet_input_stop_rumble(gizlet_input *input);

/* Sets every writable gamepad LED zone to (r, g, b). */
void gizlet_input_set_led(gizlet_input *input, uint8_t r, uint8_t g, uint8_t b);

/* Sets one gamepad LED zone (index into leds) to (r, g, b). */
void gizlet_input_set_led_zone(gizlet_input *input, uint8_t zone, uint8_t r, uint8_t g, uint8_t b);

/* Turns off all writable gamepad LED zones. */
void gizlet_input_clear_leds(gizlet_input *input);

/* Non-zero when the out-of-process virtual gamepad channel (GIZLET_VIRTUAL_INPUT)
 * is active on input. */
int gizlet_input_is_virtual(const gizlet_input *input);

/* The library's version, such as "2.4.0". */
const char *gizlet_input_version(void);

#ifdef __cplusplus
}
#endif

#endif
