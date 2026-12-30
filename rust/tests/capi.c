/* The C ABI from C: the header compiles, the layout matches and the mapping
 * applies. Built and run by CI against the static library. */
#include "gizlet_device_input.h"

#include <stdio.h>
#include <string.h>

static int failures;

#define CHECK(cond)                                         \
  do {                                                      \
    if (!(cond)) {                                          \
      fprintf(stderr, "%s:%d: %s\n", __FILE__, __LINE__, #cond); \
      failures++;                                           \
    }                                                       \
  } while (0)

static uint64_t key(const char *name) {
  int i = gizlet_input_key_index(name);
  CHECK(i >= 0 && i < 64);
  return (uint64_t)1 << i;
}

int main(void) {
  gizlet_input_state out;
  CHECK(strlen(gizlet_input_version()) >= 5);

  gizlet_input *defaults = gizlet_input_new_mapping(NULL, 0);
  gizlet_input_resolve(defaults, key("KeyK") | key("KeyO"), 0, NULL, 0, NULL, &out);
  CHECK(out.buttons == (1u << GIZLET_INPUT_A | 1u << GIZLET_INPUT_SELECT));
  CHECK(out.keyboard_is_gamepad == 1);

  /* F1 is reserved: no mapping presses a button with it. */
  int f1 = gizlet_input_key_index("F1");
  CHECK(f1 >= 64);
  gizlet_input_resolve(defaults, 0, (uint64_t)1 << (f1 - 64), NULL, 0, NULL, &out);
  CHECK(out.buttons == 0);

  gizlet_input_pad pad;
  memset(&pad, 0, sizeof pad);
  pad.buttons[gizlet_input_position_index("south")] = 1;
  pad.axes[1] = -1.0f;
  pad.axes[5] = 0.8f;
  gizlet_input_resolve(defaults, 0, 0, &pad, 1, NULL, &out);
  CHECK(out.buttons == (1u << GIZLET_INPUT_B | 1u << GIZLET_INPUT_R2));
  CHECK(out.sticks[1] == -1.0f && out.raw[1] == -1.0f);
  CHECK(out.triggers[1] > 0.79f && out.triggers[1] < 0.81f);
  CHECK(out.guide == 0);
  CHECK(out.keyboard_is_gamepad == 0);

  gizlet_input_resolve(defaults, 0, 0, NULL, 0, &pad, &out);
  CHECK(out.buttons == 0 && (out.presses & 1u << GIZLET_INPUT_B));
  gizlet_input_free(defaults);

  gizlet_input *mapped = gizlet_input_new_mapping("{\"version\":1,\"keyboard\":{\"a\":[\"Space\"],\"start\":[\"Enter\"]}}", 1);
  gizlet_input_resolve(mapped, key("Enter"), 0, NULL, 0, NULL, &out);
  CHECK(out.buttons == 1u << GIZLET_INPUT_START);
  gizlet_input_free(mapped);

  /* The reader runs with whatever devices there are (none in CI). */
  gizlet_input *input = gizlet_input_new();
  CHECK(gizlet_input_is_virtual(NULL) == 0);
  CHECK(gizlet_input_is_virtual(input) == 0);
  gizlet_input_read(input, 0.0, &out);

  gizlet_input_caps caps;
  memset(&caps, 0xff, sizeof caps);
  gizlet_input_caps_get(NULL, &caps);
  CHECK(caps.rumble == 0 && caps.rumble_devices == 0 && caps.led_count == 0);
  gizlet_input_caps_get(input, NULL);
  gizlet_input_caps_get(input, &caps);
  CHECK(caps.led_count <= 8);
  gizlet_input_rumble(NULL, 1.0f, 1.0f, 100);
  gizlet_input_rumble(input, 0.8f, 0.4f, 100);
  gizlet_input_stop_rumble(NULL);
  gizlet_input_stop_rumble(input);
  gizlet_input_set_led(NULL, 255, 0, 0);
  gizlet_input_set_led(input, 255, 128, 0);
  gizlet_input_set_led_zone(NULL, 0, 0, 255, 0);
  gizlet_input_set_led_zone(input, 0, 0, 255, 0);
  gizlet_input_clear_leds(NULL);
  gizlet_input_clear_leds(input);

  gizlet_input_free(input);

  if (failures) return 1;
  puts("capi: ok");
  return 0;
}
