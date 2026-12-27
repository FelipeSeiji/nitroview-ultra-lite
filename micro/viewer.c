#define _GNU_SOURCE
#include <dirent.h>
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <unistd.h>
#include <xcb/xcb.h>

static xcb_connection_t *c;
static unsigned win;
static int w = 900, h = 650, rot, x, y, longest;
static double zoom, scale;

static unsigned atom(char *name) {
  xcb_intern_atom_reply_t *r =
      xcb_intern_atom_reply(c, xcb_intern_atom(c, 0, strlen(name), name), NULL);
  if (!r)
    exit(1);
  unsigned a = r->atom;
  free(r);
  return a;
}

#include "render.h"
static int image(const struct dirent *e) {
  char *ext = strrchr(e->d_name, '.');
  const char *types[] = {"png", "jpg", "jpeg", NULL};
  if (ext)
    for (int i = 0; types[i]; i++)
      if (!strcasecmp(ext + 1, types[i]))
        return 1;
  return 0;
}

int main(int argc, char **argv) {
  // RLIMIT_AS also counts mapped code. Reject unusually large argument lists
  // that already exceed the budget before main starts.
  FILE *maps = fopen("/proc/self/statm", "r");
  unsigned long pages;
  if (!maps || fscanf(maps, "%lu", &pages) != 1 ||
      pages * sysconf(_SC_PAGESIZE) > 1020 * 1024) {
    fprintf(stderr, "Memória inicial acima do limite ou /proc indisponível.\n");
    return 1;
  }
  fclose(maps);
  struct rlimit cap = {1020 * 1024, 1020 * 1024};
  if (setrlimit(RLIMIT_AS, &cap)) {
    perror("RLIMIT_AS");
    return 1;
  }
  if (argc < 2) {
    fprintf(stderr, "Uso: nitroview ARQUIVO... ou PASTA\n");
    return 1;
  }
  char **files = NULL;
  int n = 0, i = 0;
  for (int j = 1; j < argc; j++) {
    struct dirent **list;
    struct stat st;
    char *a = argv[j];
    if (!strcmp(a, "--help") || !strcmp(a, "-h")) {
      puts("nitroview FOTO... ou PASTA | n/p +/- 0 1 r setas q");
      return 0;
    }
    if (stat(a, &st))
      continue;
    if (S_ISREG(st.st_mode)) {
      files = reallocarray(files, n + 1, sizeof *files);
      if (!files)
        return 1;
      files[n++] = a;
    } else if (S_ISDIR(st.st_mode)) {
      int m = scandir(a, &list, image, alphasort);
      if (m < 0)
        continue;
      files = reallocarray(files, n + m + 1, sizeof *files);
      if (!files)
        return 1;
      for (int k = 0; k < m; k++) {
        char *p;
        if (asprintf(&p, "%s/%s", a, list[k]->d_name) < 0)
          return 1;
        if (!stat(p, &st) && S_ISREG(st.st_mode))
          files[n++] = p;
        else
          free(p);
        free(list[k]);
      }
      free(list);
    }
  }
  if (!n) {
    fprintf(stderr, "Nenhuma imagem encontrada.\n");
    return 1;
  }
  int screen;
  c = xcb_connect(NULL, &screen);
  if (xcb_connection_has_error(c))
    return 1;
  xcb_screen_iterator_t it = xcb_setup_roots_iterator(xcb_get_setup(c));
  while (screen-- > 0)
    xcb_screen_next(&it);
  xcb_screen_t *s = it.data;
  win = xcb_generate_id(c);
  uint32_t attrs[] = {
      0x161616, XCB_EVENT_MASK_EXPOSURE | XCB_EVENT_MASK_STRUCTURE_NOTIFY |
                    XCB_EVENT_MASK_KEY_PRESS | XCB_EVENT_MASK_BUTTON_PRESS};
  xcb_create_window(c, 0, win, s->root, 0, 0, w, h, 0, 1, s->root_visual,
                    XCB_CW_BACK_PIXEL | XCB_CW_EVENT_MASK, attrs);
  unsigned del = atom("WM_DELETE_WINDOW"), protocols = atom("WM_PROTOCOLS");
  xcb_change_property(c, 0, win, protocols, XCB_ATOM_ATOM, 32, 1, &del);
  const xcb_setup_t *setup = xcb_get_setup(c);
  int first = setup->min_keycode, last = setup->max_keycode;
  xcb_get_keyboard_mapping_reply_t *map = xcb_get_keyboard_mapping_reply(
      c, xcb_get_keyboard_mapping(c, first, last - first + 1), NULL);
  if (!map)
    return 1;
  depth = s->root_depth;
  if (depth != 24 || setup->image_byte_order != XCB_IMAGE_ORDER_LSB_FIRST)
    return 1;
  gc = xcb_generate_id(c);
  xcb_create_gc(c, gc, win, 0, NULL);
  xcb_map_window(c, win);
  xcb_flush(c);
  int dirty = 0, direction = 1;
  for (;;) {
    xcb_generic_event_t *ev =
        dirty ? xcb_poll_for_event(c) : xcb_wait_for_event(c);
    if (!ev) {
      if (xcb_connection_has_error(c))
        return 1;
      int attempts = 0;
      while (!draw(files[i], i + 1, n)) {
        if (++attempts >= n)
          return 1;
        i = (i + n + direction) % n;
        rot = x = y = zoom = 0;
      }
      dirty = 0;
      continue;
    }
    unsigned type = ev->response_type & 127, key = 0;
    if (type == XCB_CLIENT_MESSAGE &&
        ((xcb_client_message_event_t *)ev)->data.data32[0] == del)
      break;
    if (type == XCB_EXPOSE)
      dirty = 1;
    if (type == XCB_CONFIGURE_NOTIFY) {
      xcb_configure_notify_event_t *e = (void *)ev;
      if (w != e->width || h != e->height) {
        if (e->width > LIMIT || e->height > LIMIT)
          return 1;
        w = e->width;
        h = e->height;
        dirty = 1;
      }
    }
    int code = ((xcb_key_press_event_t *)ev)->detail;
    if (type == XCB_KEY_PRESS && code >= first && code <= last)
      key = xcb_get_keyboard_mapping_keysyms(
          map)[(code - first) * map->keysyms_per_keycode];
    if (type == XCB_BUTTON_PRESS && code <= 5)
      key = " n p+-"[code];
    free(ev);
    switch (key) {
    case 'q':
    case 0xff1b:
      return 0;
    case 'n':
    case ' ':
    case 'p':
    case 0xff08:
      direction = (key == 'p' || key == 0xff08) ? -1 : 1;
      i = (i + n + direction) % n;
      rot = x = y = zoom = 0;
      break;
    case 'r':
      rot = (rot + 1) % 4;
      x = y = zoom = 0;
      break;
    case '0':
    case '1':
      zoom = key - '0';
      x = y = 0;
      break;
    case '+':
    case '=':
    case '-':
    case 0xffab:
    case 0xffad: {
      if (!longest)
        continue;
      double old = zoom ? zoom : scale;
      zoom = old * ((key == '-' || key == 0xffad) ? 0.8 : 1.25);
      if (zoom < 0.0001)
        zoom = 0.0001;
      if (zoom > 32)
        zoom = 32;
      if (zoom * longest > 32767)
        zoom = 32767. / longest;
      x *= zoom / old;
      y *= zoom / old;
      break;
    }
    case 0xff51:
      x += 64;
      break;
    case 0xff53:
      x -= 64;
      break;
    case 0xff52:
      y += 64;
      break;
    case 0xff54:
      y -= 64;
      break;
    default:
      continue;
    }
    dirty = 1;
  }
  return 0;
}
