// Headless test pointer: vp W H [m X Y | d BTN | u BTN | s MS | w DY]...
// m = move absolute, d/u = button down/up (272 left, 273 right), s = sleep ms, w = wheel.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <wayland-client.h>
#include "vp.h"
static struct zwlr_virtual_pointer_manager_v1 *mgr;
static void reg(void *d, struct wl_registry *r, uint32_t n, const char *i, uint32_t v) {
  if (!strcmp(i, zwlr_virtual_pointer_manager_v1_interface.name))
    mgr = wl_registry_bind(r, n, &zwlr_virtual_pointer_manager_v1_interface, 1);
}
static void rem(void *d, struct wl_registry *r, uint32_t n) {}
static const struct wl_registry_listener rl = {reg, rem};
int main(int argc, char **argv) {
  struct wl_display *dp = wl_display_connect(NULL);
  if (!dp) { fprintf(stderr, "no display\n"); return 1; }
  struct wl_registry *r = wl_display_get_registry(dp);
  wl_registry_add_listener(r, &rl, NULL);
  wl_display_roundtrip(dp);
  if (!mgr) { fprintf(stderr, "no virtual pointer manager\n"); return 1; }
  struct zwlr_virtual_pointer_v1 *p = zwlr_virtual_pointer_manager_v1_create_virtual_pointer(mgr, NULL);
  wl_display_roundtrip(dp);
  usleep(150000);
  uint32_t W = atoi(argv[1]), H = atoi(argv[2]), t = 1;
  for (int i = 3; i < argc; i++) {
    char c = argv[i][0];
    if (c == 'm') { uint32_t x = atoi(argv[++i]), y = atoi(argv[++i]); zwlr_virtual_pointer_v1_motion_absolute(p, t++, x, y, W, H); zwlr_virtual_pointer_v1_frame(p); }
    else if (c == 'd' || c == 'u') { uint32_t b = atoi(argv[++i]); zwlr_virtual_pointer_v1_button(p, t++, b, c == 'd'); zwlr_virtual_pointer_v1_frame(p); }
    else if (c == 'w') { int dy = atoi(argv[++i]); zwlr_virtual_pointer_v1_axis(p, t++, 0, wl_fixed_from_int(dy)); zwlr_virtual_pointer_v1_frame(p); }
    else if (c == 's') { wl_display_flush(dp); usleep(atoi(argv[++i]) * 1000); continue; }
    wl_display_flush(dp);
    usleep(30000);
  }
  wl_display_roundtrip(dp);
  usleep(100000);
  zwlr_virtual_pointer_v1_destroy(p);
  wl_display_roundtrip(dp);
  return 0;
}
